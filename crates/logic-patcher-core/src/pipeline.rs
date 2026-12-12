//! Batch processing pipeline for `.logic` files.
//!
//! Orchestrates the full patch workflow: source discovery, destination naming,
//! per-file patching, atomic writes, and progress reporting.

use crate::error::{Error, Result};
use crate::event::Event;
use crate::format::{find_identity_labels, patch, patch_semantic, read_student_identity};
use crate::fsio::{atomic_write, read_binary};
use crate::identity::StudentIdentity;
use crate::naming::unique_destinations;
use crate::outcome::{FileOutcome, OutcomeSummary, SkipReason};
use crate::source::Source;
use std::fs;
use std::path::{Path, PathBuf};

/// Errors from the processing pipeline itself (as opposed to per-file
/// outcomes, which are reported as `FileOutcome::Failed`).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PipelineError {
    /// The worker thread pool could not be built.
    #[error("thread pool build failed: {0}")]
    ThreadPool(#[from] rayon::ThreadPoolBuildError),

    /// A source file is not located under the configured source root.
    #[error("source path not under root: {}", .0.display())]
    SourceNotUnderRoot(PathBuf),

    /// The user declined the in-place confirmation prompt.
    #[error("in-place modification cancelled by user")]
    CancelledByUser,
}
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::{SystemTime, UNIX_EPOCH};

/// A cooperative cancellation handle for a pipeline run.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// Request that workers stop before beginning another file.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Return whether cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Summary of a pipeline run.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Summary {
    /// Total number of `.logic` files discovered.
    pub total: usize,
    /// Number of files successfully patched.
    pub changed: usize,
    /// Number of files deliberately left unchanged.
    pub skipped: usize,
    /// Number of files that errored.
    pub errors: usize,
}

impl From<OutcomeSummary> for Summary {
    fn from(s: OutcomeSummary) -> Self {
        Self {
            total: s.total,
            changed: s.changed,
            skipped: s.skipped,
            errors: s.errors + s.cancelled,
        }
    }
}

/// Configuration for in-place modification with backup.
#[derive(Debug, Clone, Default)]
pub struct InPlaceConfig {
    /// Enable in-place modification.
    pub enabled: bool,
    /// Custom backup directory (default: alongside original files).
    pub backup_dir: Option<PathBuf>,
    /// Skip confirmation prompt.
    pub force: bool,
}

/// Batch processing pipeline for `.logic` files.
pub struct Pipeline {
    source: Source,
    out_dir: PathBuf,
    new_identity: StudentIdentity,
    on_event: Option<Box<dyn Fn(Event) + Send + Sync>>,
    parallel: bool,
    dry_run: bool,
    first_only: bool,
    preserve_structure: bool,
    source_root: Option<PathBuf>,
    workers: Option<usize>,
    cancel: CancelToken,
    in_place: InPlaceConfig,
}

/// Outcome of one file’s patch attempt, before any writing.
enum PatchAttempt {
    /// Patched bytes, top-level labels rewritten, nested labels present.
    Patched(Vec<u8>, usize, usize),
    AlreadyCurrent,
    Skip(SkipReason),
    Failed(String),
}

impl Pipeline {
    /// Create a new pipeline.
    pub fn new(source: Source, out_dir: PathBuf, new_identity: StudentIdentity) -> Self {
        Self {
            source,
            out_dir,
            new_identity,
            on_event: None,
            parallel: false,
            dry_run: false,
            first_only: false,
            preserve_structure: false,
            source_root: None,
            workers: None,
            cancel: CancelToken::default(),
            in_place: InPlaceConfig::default(),
        }
    }

    /// Enable in-place modification with backup.
    pub fn with_in_place(
        mut self,
        enabled: bool,
        backup_dir: Option<PathBuf>,
        force: bool,
    ) -> Self {
        self.in_place = InPlaceConfig {
            enabled,
            backup_dir,
            force,
        };
        self
    }

    /// Enable or disable preserving directory structure.
    pub fn with_preserve_structure(mut self, preserve: bool, source_root: Option<PathBuf>) -> Self {
        self.preserve_structure = preserve;
        self.source_root = source_root;
        self
    }

    /// Set an event handler for progress reporting.
    pub fn with_event_handler(mut self, f: impl Fn(Event) + Send + Sync + 'static) -> Self {
        self.on_event = Some(Box::new(f));
        self
    }

    /// Enable or disable parallel processing (requires `rayon` feature).
    pub fn with_parallel(mut self, parallel: bool) -> Self {
        self.parallel = parallel;
        self
    }

    /// Enable or disable dry-run mode (simulate without writing).
    pub fn with_dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    /// Only patch the first top-level identity label (mimicking the
    /// simulator’s Save reuse). Default behaviour patches every top-level
    /// identity label so the file is consistent whichever one is read.
    pub fn with_first_only(mut self, first_only: bool) -> Self {
        self.first_only = first_only;
        self
    }

    /// Set the number of workers used when parallel processing is enabled.
    pub fn with_workers(mut self, workers: usize) -> Self {
        self.workers = Some(workers.max(1));
        self
    }

    /// Set the cooperative cancellation handle for this run.
    pub fn with_cancellation(mut self, cancel: CancelToken) -> Self {
        self.cancel = cancel;
        self
    }

    /// Semantic-first patch attempt (phased layering): the semantic parser
    /// is authoritative when it fully parses the stream; the anchor scan
    /// is the fallback for streams it does not implement (and for the
    /// synthetic anchor-only fixtures used in tests).
    fn attempt_patch(&self, data: &[u8], new_raw: &str) -> PatchAttempt {
        match find_identity_labels(data) {
            Ok(scan) if !scan.labels.is_empty() => {
                let selected_current: Vec<bool> = if self.first_only {
                    vec![scan.first_text() == Some(new_raw)]
                } else {
                    scan.labels
                        .iter()
                        .map(|l| l.text.as_deref() == Some(new_raw))
                        .collect()
                };
                if selected_current.iter().all(|&c| c) {
                    return PatchAttempt::AlreadyCurrent;
                }
                let any_empty = if self.first_only {
                    scan.first_text().is_none()
                } else {
                    scan.labels.iter().any(|l| l.text.is_none())
                };
                if any_empty {
                    return PatchAttempt::Skip(SkipReason::Other(
                        "identity label has empty text".into(),
                    ));
                }
                match patch_semantic(data, &scan, new_raw, self.first_only) {
                    Ok(bytes) => {
                        let patched = if self.first_only {
                            1
                        } else {
                            scan.labels.len()
                        };
                        PatchAttempt::Patched(bytes, patched, scan.nested_texts.len())
                    }
                    Err(e) => PatchAttempt::Failed(e.to_string()),
                }
            }
            Ok(_) => PatchAttempt::Skip(SkipReason::Other("no identity label found".into())),
            Err(_) => match read_student_identity(data) {
                Ok(parsed) => {
                    if parsed.raw == new_raw {
                        PatchAttempt::AlreadyCurrent
                    } else {
                        match patch(data, parsed.tag_offset, &parsed.raw, new_raw) {
                            Ok(bytes) => PatchAttempt::Patched(bytes, 1, 0),
                            Err(e) => PatchAttempt::Failed(e.to_string()),
                        }
                    }
                }
                Err(error) => {
                    let reason = match &error {
                        crate::format::ParseError::AnchorNotFound => SkipReason::AnchorNotFound,
                        _ => SkipReason::Other(format!("not patched: {error}")),
                    };
                    PatchAttempt::Skip(reason)
                }
            },
        }
    }

    /// Emit an event if a handler is registered.
    fn emit(&self, event: Event) {
        if let Some(f) = &self.on_event {
            f(event);
        }
    }

    /// Execute the pipeline.
    ///
    /// Returns a summary of the run, or an error if source collection fails.
    pub fn run(&self) -> Result<Summary> {
        let outcomes = self.run_with_outcomes()?;
        Ok(OutcomeSummary::from_outcomes(&outcomes).into())
    }

    /// Execute the pipeline and return detailed outcomes for each file.
    ///
    /// Returns a vector of `FileOutcome` for each file processed, or an error
    /// if source collection fails.
    pub fn run_with_outcomes(&self) -> Result<Vec<FileOutcome>> {
        let files = self.source.collect()?;
        let total = files.len();

        // Handle in-place confirmation before starting
        if self.in_place.enabled && !self.in_place.force && !self.dry_run && total > 0 {
            self.prompt_in_place_confirmation(total)?;
        }

        self.emit(Event::Started { total_files: total });

        // Compute destination mappings
        let mappings = if self.in_place.enabled {
            // In-place: destination is the same as source
            files.iter().map(|f| (f.clone(), f.clone())).collect()
        } else if self.preserve_structure {
            if let Some(source_root) = &self.source_root {
                self.compute_structured_mappings(&files, source_root)?
            } else {
                unique_destinations(&files, &self.out_dir)?
            }
        } else {
            unique_destinations(&files, &self.out_dir)?
        };

        let completed_count = AtomicUsize::new(0);
        let process_and_emit = |(index, (src, dst)): (usize, &(PathBuf, PathBuf))| {
            self.emit(Event::FileStarted {
                path: src.clone(),
                index: index + 1,
                total,
            });
            let outcome = self.process_one(src, dst);
            let completed = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
            self.emit_outcome_events(&outcome, completed, total);
            outcome
        };

        let outcomes = if self.parallel {
            use rayon::prelude::*;
            let workers = self.workers.unwrap_or_else(default_workers);
            rayon::ThreadPoolBuilder::new()
                .num_threads(workers)
                // The semantic parser recurses over nested circuits; give
                // workers comfortably more stack than rayon’s default.
                .stack_size(8 * 1024 * 1024)
                .build()
                .map_err(PipelineError::from)?
                .install(|| {
                    mappings
                        .par_iter()
                        .enumerate()
                        .map(process_and_emit)
                        .collect::<Vec<_>>()
                })
        } else {
            mappings.iter().enumerate().map(process_and_emit).collect()
        };

        let summary = OutcomeSummary::from_outcomes(&outcomes);

        self.emit(Event::Finished {
            changed: summary.changed,
            total,
        });

        Ok(outcomes)
    }

    /// Emit outcome and progress events for a single completed file.
    fn emit_outcome_events(&self, outcome: &FileOutcome, completed: usize, total: usize) {
        match outcome {
            FileOutcome::Patched {
                source,
                destination,
                identity,
            } => {
                self.emit(Event::FilePatched {
                    path: source.clone(),
                    destination: destination.clone(),
                    identity: identity.clone(),
                });
            }
            FileOutcome::Skipped { source, reason } => {
                self.emit(Event::FileSkipped {
                    path: source.clone(),
                    reason: reason.to_string(),
                });
            }
            FileOutcome::AlreadyCurrent { source, .. } => {
                self.emit(Event::FileSkipped {
                    path: source.clone(),
                    reason: "already has the requested identity".into(),
                });
            }
            FileOutcome::Failed { source, error } => {
                self.emit(Event::FileError {
                    path: source.clone(),
                    error: error.clone(),
                });
            }
            FileOutcome::Cancelled { source, reason } => {
                self.emit(Event::FileSkipped {
                    path: source.clone(),
                    reason: reason.clone(),
                });
            }
        }

        self.emit(Event::Progress { completed, total });
    }

    /// Copy a file unchanged to its destination (skipped/already-current
    /// mirroring, so the output folder stays a complete copy of the inputs).
    /// No-op in dry-run mode or when the destination is the source itself.
    fn copy_unchanged(&self, src: &Path, dst: &Path, data: &[u8]) -> Result<()> {
        if self.dry_run || src == dst {
            return Ok(());
        }
        atomic_write(dst, data)?;
        preserve_permissions(src, dst)?;
        Ok(())
    }

    fn process_one(&self, src: &Path, dst: &Path) -> FileOutcome {
        if self.cancel.is_cancelled() {
            return FileOutcome::Cancelled {
                source: src.to_path_buf(),
                reason: "cancelled before processing".into(),
            };
        }

        let file_size = fs::metadata(src).map(|m| m.len()).unwrap_or(0);

        // Emit byte progress: starting (0 bytes)
        self.emit(Event::BytesProgress {
            path: src.to_path_buf(),
            bytes_read: 0,
            bytes_total: file_size,
        });

        let data = match read_binary(src) {
            Ok(data) => data,
            Err(error) => {
                return FileOutcome::Failed {
                    source: src.to_path_buf(),
                    error: error.to_string(),
                };
            }
        };

        // Emit byte progress: after reading (full file size)
        self.emit(Event::BytesProgress {
            path: src.to_path_buf(),
            bytes_read: file_size,
            bytes_total: file_size,
        });

        let new_raw = self.new_identity.to_string();
        let (patched, patched_labels, nested_labels) = match self.attempt_patch(&data, &new_raw) {
            PatchAttempt::Patched(bytes, patched_labels, nested_labels) => {
                (bytes, patched_labels, nested_labels)
            }
            PatchAttempt::AlreadyCurrent => {
                // Mirror unchanged like the skipped path below, so a fresh
                // output directory still receives a complete copy.
                if let Err(copy_error) = self.copy_unchanged(src, dst, &data) {
                    return FileOutcome::Failed {
                        source: src.to_path_buf(),
                        error: copy_error.to_string(),
                    };
                }
                return FileOutcome::AlreadyCurrent {
                    source: src.to_path_buf(),
                    destination: dst.to_path_buf(),
                };
            }
            PatchAttempt::Skip(reason) => {
                // Mirror the file unchanged into the output so the output
                // folder stays a complete copy of the inputs; the source
                // itself is never touched.
                if let Err(copy_error) = self.copy_unchanged(src, dst, &data) {
                    return FileOutcome::Failed {
                        source: src.to_path_buf(),
                        error: copy_error.to_string(),
                    };
                }
                return FileOutcome::Skipped {
                    source: src.to_path_buf(),
                    reason,
                };
            }
            PatchAttempt::Failed(error) => {
                return FileOutcome::Failed {
                    source: src.to_path_buf(),
                    error,
                };
            }
        };

        if self.cancel.is_cancelled() {
            return FileOutcome::Cancelled {
                source: src.to_path_buf(),
                reason: "cancelled before writing".into(),
            };
        }

        if !self.dry_run {
            // In-place mode: create backup before writing
            if self.in_place.enabled && src == dst {
                if let Err(error) = self.create_backup(src) {
                    return FileOutcome::Failed {
                        source: src.to_path_buf(),
                        error: error.to_string(),
                    };
                }
                // The original is untouched if this fails (atomic_write only
                // replaces the destination after a complete temp write), and
                // the backup is kept for safety, so no restore step is needed.
                if let Err(error) = atomic_write(dst, &patched) {
                    return FileOutcome::Failed {
                        source: src.to_path_buf(),
                        error: error.to_string(),
                    };
                }
            } else {
                // Writing to the input path without in-place mode would
                // overwrite the original with no backup. Refuse instead.
                if src == dst {
                    return FileOutcome::Failed {
                        source: src.to_path_buf(),
                        error: "output path is the input file; use --in-place to modify it".into(),
                    };
                }
                if let Err(error) = atomic_write(dst, &patched) {
                    return FileOutcome::Failed {
                        source: src.to_path_buf(),
                        error: error.to_string(),
                    };
                }
                if src != dst
                    && let Err(error) = preserve_permissions(src, dst)
                {
                    return FileOutcome::Failed {
                        source: src.to_path_buf(),
                        error: error.to_string(),
                    };
                }
            }

            // Emit byte progress: after writing (full file size)
            self.emit(Event::BytesProgress {
                path: src.to_path_buf(),
                bytes_read: file_size,
                bytes_total: file_size,
            });
        }

        if patched_labels != 1 || nested_labels > 0 {
            self.emit(Event::IdentityLabels {
                path: src.to_path_buf(),
                patched_labels,
                nested_labels,
            });
        }

        FileOutcome::Patched {
            source: src.to_path_buf(),
            destination: dst.to_path_buf(),
            identity: self.new_identity.clone(),
        }
    }

    /// Compute destination mappings preserving directory structure.
    fn compute_structured_mappings(
        &self,
        files: &[PathBuf],
        source_root: &Path,
    ) -> Result<Vec<(PathBuf, PathBuf)>> {
        use crate::error::Error;
        let mut mappings = Vec::with_capacity(files.len());

        for src in files {
            // Compute relative path from source root
            let rel = src.strip_prefix(source_root).map_err(|_| {
                Error::Pipeline(PipelineError::SourceNotUnderRoot(src.to_path_buf()))
            })?;

            let dst = self.out_dir.join(rel);
            mappings.push((src.clone(), dst));
        }
        Ok(mappings)
    }

    /// Prompt user for confirmation before in-place modification.
    fn prompt_in_place_confirmation(&self, total: usize) -> Result<()> {
        use std::io::{self, Write};
        eprintln!(
            "WARNING: About to modify {} file(s) in-place with automatic backup.",
            total
        );
        eprint!("Continue? [y/N] ");
        io::stderr().flush()?;
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        if !input.trim().eq_ignore_ascii_case("y") {
            return Err(Error::Pipeline(PipelineError::CancelledByUser));
        }
        Ok(())
    }
}

/// Default worker count for parallel processing: four times the
/// available parallelism, clamped to `1..=32`. Shared by the pipeline,
/// the app layer, and the CLI's `--jobs` default.
#[must_use]
pub fn default_workers() -> usize {
    (std::thread::available_parallelism()
        .map_or(1, usize::from)
        .saturating_mul(4))
    .clamp(1, 32)
}

fn preserve_permissions(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::set_permissions(dst, fs::metadata(src)?.permissions())
}

impl Pipeline {
    /// Create a timestamped backup of a file.
    fn create_backup(&self, src: &Path) -> Result<PathBuf> {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("backup");

        let backup_dir = self
            .in_place
            .backup_dir
            .clone()
            .unwrap_or_else(|| src.parent().unwrap_or_else(|| Path::new(".")).to_path_buf());

        // Ensure backup directory exists
        fs::create_dir_all(&backup_dir)?;

        // Claim a fresh name with create_new so that two inputs sharing a stem
        // (in different folders) or running within the same second never
        // overwrite each other's backups.
        let mut attempt: u32 = 0;
        let backup_path = loop {
            let name = if attempt == 0 {
                format!("{stem}.{timestamp}.bak")
            } else {
                format!("{stem}.{timestamp}-{attempt}.bak")
            };
            let candidate = backup_dir.join(name);
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(_) => break candidate,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    attempt += 1;
                }
                Err(error) => return Err(error.into()),
            }
        };

        // Copy the original over the reserved placeholder.
        fs::copy(src, &backup_path)?;

        Ok(backup_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::StudentIdentity;
    use crate::source::{FolderConfig, Source};
    use crate::test_support::logic_file;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn pipeline_processes_single_file() {
        let dir = tempdir().unwrap();
        logic_file(dir.path(), "Old", "BT24CS001");
        let out = tempdir().unwrap();

        let source = Source::folder(dir.path());
        let identity = StudentIdentity::new("New".into(), "BT24CS999".into());

        let pipeline = Pipeline::new(source, out.path().to_path_buf(), identity);
        let summary = pipeline.run().unwrap();

        assert_eq!(summary.total, 1);
        assert_eq!(summary.changed, 1);
    }

    #[test]
    fn pipeline_skips_non_logic_files() {
        let dir = tempdir().unwrap();
        logic_file(dir.path(), "Old", "BT24CS001");
        fs::write(dir.path().join("readme.txt"), b"ignore").unwrap();
        let out = tempdir().unwrap();

        let source = Source::folder(dir.path());
        let identity = StudentIdentity::new("New".into(), "BT24CS999".into());

        let pipeline = Pipeline::new(source, out.path().to_path_buf(), identity);
        let summary = pipeline.run().unwrap();

        assert_eq!(summary.total, 1);
    }

    #[test]
    fn pipeline_skips_files_that_already_have_the_requested_identity() {
        let input = tempdir().unwrap();
        let output = tempdir().unwrap();
        logic_file(input.path(), "New", "BT24CS999");

        let pipeline = Pipeline::new(
            Source::folder(input.path()),
            output.path().to_path_buf(),
            StudentIdentity::new("New".into(), "BT24CS999".into()),
        );
        let summary = pipeline.run().unwrap();

        assert_eq!(summary.changed, 0);
        assert_eq!(summary.skipped, 1);
        assert_eq!(summary.errors, 0);
    }

    #[test]
    fn pipeline_honors_preexisting_cancellation() {
        let input = tempdir().unwrap();
        let output = tempdir().unwrap();
        logic_file(input.path(), "Old", "BT24CS001");

        let cancel = CancelToken::default();
        cancel.cancel();
        let pipeline = Pipeline::new(
            Source::folder(input.path()),
            output.path().to_path_buf(),
            StudentIdentity::new("New".into(), "BT24CS999".into()),
        )
        .with_cancellation(cancel);
        let outcomes = pipeline.run_with_outcomes().unwrap();

        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].is_cancelled());
        // Summary rolls cancelled into errors for backward compat
        let summary = pipeline.run().unwrap();
        assert_eq!(summary.changed, 0);
        assert_eq!(summary.skipped, 0);
        assert_eq!(summary.errors, 1);
    }

    #[test]
    fn run_with_outcomes_returns_detailed_results() {
        let input = tempdir().unwrap();
        let output = tempdir().unwrap();
        // Files are sorted lexicographically: "New_*" comes before "Old_*"
        logic_file(input.path(), "Old", "BT24CS001");
        logic_file(input.path(), "New", "BT24CS999");

        let pipeline = Pipeline::new(
            Source::folder(input.path()),
            output.path().to_path_buf(),
            StudentIdentity::new("New".into(), "BT24CS999".into()),
        );
        let outcomes = pipeline.run_with_outcomes().unwrap();

        assert_eq!(outcomes.len(), 2);
        // First file (New_*) is AlreadyCurrent, second (Old_*) is Patched
        assert!(outcomes[0].is_skipped()); // New -> New (AlreadyCurrent)
        assert!(outcomes[1].is_changed()); // Old -> New
    }

    #[test]
    fn pipeline_emits_live_progress_events() {
        use std::sync::Mutex;

        let input = tempdir().unwrap();
        let output = tempdir().unwrap();
        logic_file(input.path(), "One", "BT24CS001");
        logic_file(input.path(), "Two", "BT24CS002");
        logic_file(input.path(), "Three", "BT24CS003");

        let progress_steps = Arc::new(Mutex::new(Vec::new()));
        let progress_clone = Arc::clone(&progress_steps);

        let pipeline = Pipeline::new(
            Source::folder(input.path()),
            output.path().to_path_buf(),
            StudentIdentity::new("Updated".into(), "BT24CS999".into()),
        )
        .with_parallel(true)
        .with_workers(2)
        .with_event_handler(move |event| {
            if let Event::Progress { completed, total } = event {
                progress_clone.lock().unwrap().push((completed, total));
            }
        });

        let summary = pipeline.run().unwrap();
        assert_eq!(summary.total, 3);
        assert_eq!(summary.changed, 3);

        let mut steps = progress_steps.lock().unwrap().clone();
        steps.sort_unstable();
        assert_eq!(steps, vec![(1, 3), (2, 3), (3, 3)]);
    }

    #[test]
    fn already_current_file_is_copied_to_output_unchanged() {
        let input = tempdir().unwrap();
        let output = tempdir().unwrap();
        let src = logic_file(input.path(), "Same", "BT24CS001");

        let pipeline = Pipeline::new(
            Source::folder(input.path()),
            output.path().to_path_buf(),
            StudentIdentity::new("Same".into(), "BT24CS001".into()),
        );
        let outcomes = pipeline.run_with_outcomes().unwrap();

        assert_eq!(outcomes.len(), 1);
        assert!(matches!(outcomes[0], FileOutcome::AlreadyCurrent { .. },));
        let dst = output.path().join(src.file_name().unwrap());
        assert_eq!(std::fs::read(&dst).unwrap(), std::fs::read(&src).unwrap());
    }

    #[test]
    fn anchor_missing_file_is_copied_unchanged_and_skipped() {
        let input = tempdir().unwrap();
        let output = tempdir().unwrap();
        let src = input.path().join("mystery.logic");
        std::fs::write(&src, b"not a real logic file").unwrap();

        let pipeline = Pipeline::new(
            Source::folder(input.path()),
            output.path().to_path_buf(),
            StudentIdentity::new("New".into(), "BT24CS999".into()),
        );
        let outcomes = pipeline.run_with_outcomes().unwrap();

        assert_eq!(outcomes.len(), 1);
        assert!(matches!(
            &outcomes[0],
            FileOutcome::Skipped {
                reason: SkipReason::AnchorNotFound,
                ..
            }
        ));
        let dst = output.path().join("mystery.logic");
        assert_eq!(
            std::fs::read(&dst).unwrap(),
            b"not a real logic file".to_vec()
        );
    }

    #[test]
    fn backups_for_same_named_files_do_not_clobber_each_other() {
        let input = tempdir().unwrap();
        let backups = tempdir().unwrap();
        // Two inputs with identical file names in different folders: their
        // backup names share stem+timestamp second, forcing the collision
        // path that must claim distinct names.
        let a_dir = input.path().join("a");
        let b_dir = input.path().join("b");
        fs::create_dir_all(&a_dir).unwrap();
        fs::create_dir_all(&b_dir).unwrap();
        let a = logic_file(&a_dir, "Report", "R1");
        let b = logic_file(&b_dir, "Report", "R1");
        let a_bytes = fs::read(&a).unwrap();
        let b_bytes = fs::read(&b).unwrap();

        let pipeline = Pipeline::new(
            Source::folder_with_config(
                input.path(),
                FolderConfig {
                    recursive: true,
                    follow_symlinks: false,
                },
            ),
            input.path().to_path_buf(),
            StudentIdentity::new("New".into(), "BT24CS999".into()),
        )
        .with_in_place(true, Some(backups.path().to_path_buf()), true);
        let outcomes = pipeline.run_with_outcomes().unwrap();
        assert_eq!(outcomes.len(), 2);
        assert!(
            outcomes
                .iter()
                .all(|o| matches!(o, FileOutcome::Patched { .. }))
        );

        let mut backup_contents: Vec<Vec<u8>> = backups
            .path()
            .read_dir()
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| fs::read(e.path()).unwrap())
            .collect();
        backup_contents.sort();
        let mut expected = vec![a_bytes, b_bytes];
        expected.sort();
        assert_eq!(backup_contents, expected);
    }

    #[test]
    fn output_equal_to_input_without_in_place_is_refused() {
        let dir = tempdir().unwrap();
        let src = logic_file(dir.path(), "Old", "BT24CS001");
        let original = fs::read(&src).unwrap();

        // Output directory is the input directory itself and the file maps
        // onto itself: without in-place mode this must fail, not overwrite.
        let pipeline = Pipeline::new(
            Source::folder(dir.path()),
            dir.path().to_path_buf(),
            StudentIdentity::new("New".into(), "BT24CS999".into()),
        );
        let outcomes = pipeline.run_with_outcomes().unwrap();

        assert_eq!(outcomes.len(), 1);
        match &outcomes[0] {
            FileOutcome::Failed { error, .. } => {
                assert!(
                    error.contains("--in-place"),
                    "unexpected failure message: {error}"
                );
            }
            other => panic!("expected Failed outcome, got {other:?}"),
        }
        assert_eq!(fs::read(&src).unwrap(), original);
    }
}
