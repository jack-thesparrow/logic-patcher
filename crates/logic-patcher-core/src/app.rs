//! Application layer — high-level operations for CLI and GUI frontends.
//!
//! This module provides structured, reusable operations that both the CLI
//! and GUI can call. It handles orchestration, validation, and execution
//! while keeping the core business logic in the other modules.

use crate::{
    CancelToken, Event, FileOutcome, FolderConfig, Pipeline, Source, StudentIdentity, Summary,
    default_workers, find_identity_labels, is_logic_file, read_binary, read_student_identity,
};
use include_dir::{Dir, include_dir};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

static ASSETS_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../assets");

/// Configuration for a patch operation.
pub struct PatchConfig {
    /// Student identity to write into the files.
    pub identity: StudentIdentity,
    /// Input source: either a folder to scan or explicit files.
    pub source: PatchSource,
    /// Output directory for patched files (ignored for in-place).
    pub output_dir: PathBuf,
    /// Processing options.
    pub options: PatchOptions,
    /// Optional cancellation token.
    pub cancel: CancelToken,
    /// Optional event handler for progress reporting.
    pub on_event: Option<Box<dyn Fn(Event) + Send + Sync>>,
}

/// Input source for patch operations.
#[derive(Debug, Clone)]
pub enum PatchSource {
    /// Scan a folder for .logic files.
    Folder {
        /// Root directory to scan.
        path: PathBuf,
        /// Scan configuration.
        config: FolderConfig,
    },
    /// Explicit list of .logic files.
    Files(Vec<PathBuf>),
}

/// Processing options for patch operations.
#[derive(Debug, Clone, Default)]
pub struct PatchOptions {
    /// Process files in parallel (requires rayon feature).
    pub parallel: bool,
    /// Number of worker threads (when parallel is enabled).
    pub workers: Option<usize>,
    /// Simulate without writing output files.
    pub dry_run: bool,
    /// Only patch the first top-level identity label (simulator semantics).
    /// Default: patch every top-level identity label for consistency.
    pub first_only: bool,
    /// Preserve directory structure when using folder source.
    pub preserve_structure: bool,
    /// Modify files in-place with backups.
    pub in_place: bool,
    /// Custom backup directory (requires in_place).
    pub backup_dir: Option<PathBuf>,
    /// Skip confirmation prompt for in-place (requires in_place).
    pub force: bool,
}

/// Result of a patch operation.
#[derive(Debug, Clone)]
pub struct PatchResult {
    /// Summary of the run.
    pub summary: Summary,
    /// Detailed outcomes for each file.
    pub outcomes: Vec<FileOutcome>,
}

/// Configuration for extract operation.
pub struct ExtractConfig {
    /// Output directory for extracted and patched assets.
    pub output_dir: PathBuf,
    /// Student identity to patch into extracted files.
    pub identity: StudentIdentity,
    /// Processing options (parallel, workers, dry_run).
    pub options: PatchOptions,
    /// Optional cancellation token.
    pub cancel: CancelToken,
    /// Optional event handler for progress reporting.
    pub on_event: Option<Box<dyn Fn(Event) + Send + Sync>>,
}

/// Result of an extract operation.
#[derive(Debug, Clone)]
pub struct ExtractResult {
    /// Number of asset files extracted.
    pub extracted: usize,
    /// Number of files patched.
    pub patched: usize,
    /// Number of errors.
    pub errors: usize,
    /// Elapsed time in milliseconds.
    pub elapsed_ms: u64,
}

/// Configuration for inspect operation.
#[derive(Debug, Clone)]
pub struct InspectConfig {
    /// File to inspect.
    pub file: PathBuf,
    /// Emit machine-readable JSON.
    pub json: bool,
}

/// Result of an inspect operation.
#[derive(Debug, Clone, serde::Serialize)]
pub struct InspectResult {
    /// File that was inspected.
    pub path: PathBuf,
    /// Byte offset of the TC_STRING tag byte.
    pub tag_offset: usize,
    /// Byte offset of the length-prefixed payload.
    pub payload_offset: usize,
    /// Length of the payload in bytes.
    pub payload_len: usize,
    /// Raw decoded identity string (name and roll concatenated).
    pub identity: String,
    /// Number of top-level identity labels in the file.
    pub identity_labels: usize,
    /// Number of nested (non-identity) `LogicLabelId`s in the file.
    pub nested_identity_labels: usize,
}

/// Configuration for verify operation.
#[derive(Debug, Clone)]
pub struct VerifyConfig {
    /// File to verify.
    pub file: PathBuf,
    /// Expected student name.
    pub name: String,
    /// Expected roll number.
    pub roll: String,
}

/// Run a patch operation with the given configuration.
///
/// This is the main entry point for batch patching .logic files.
/// It returns a channel receiver for progress events that the caller
/// can poll, or blocks until complete if no event handler is provided.
pub fn run_patch(config: PatchConfig) -> Result<PatchResult, AppError> {
    config.identity.validate().map_err(crate::Error::from)?;

    let (source, source_root) = match config.source {
        PatchSource::Folder {
            path,
            config: folder_config,
        } => (Source::folder_with_config(&path, folder_config), Some(path)),
        PatchSource::Files(files) => (Source::files(files), None),
    };

    let mut pipeline = Pipeline::new(source, config.output_dir, config.identity)
        .with_parallel(config.options.parallel)
        .with_workers(config.options.workers.unwrap_or_else(default_workers))
        .with_dry_run(config.options.dry_run)
        .with_first_only(config.options.first_only)
        .with_preserve_structure(config.options.preserve_structure, source_root)
        .with_in_place(
            config.options.in_place,
            config.options.backup_dir,
            config.options.force,
        )
        .with_cancellation(config.cancel);

    if let Some(handler) = config.on_event {
        pipeline = pipeline.with_event_handler(handler);
    }

    let outcomes = pipeline.run_with_outcomes().map_err(AppError::Pipeline)?;
    let summary = crate::outcome::OutcomeSummary::from_outcomes(&outcomes).into();

    Ok(PatchResult { summary, outcomes })
}

/// Run an extract operation with the given configuration.
///
/// Extracts bundled .logic assets to a directory and patches them
/// with the provided student identity.
pub fn run_extract(config: ExtractConfig) -> Result<ExtractResult, AppError> {
    use std::time::Instant;

    config.identity.validate().map_err(crate::Error::from)?;

    let start = Instant::now();

    prepare_extract_dir(&config.output_dir, config.options.force)?;

    // Extract all assets
    let mut extracted_count = 0;
    extract_dir_recursive(
        &ASSETS_DIR,
        &config.output_dir,
        Path::new(""),
        &mut extracted_count,
    )
    .map_err(AppError::Io)?;

    if extracted_count == 0 {
        return Err(AppError::NoAssets);
    }

    if config.options.dry_run {
        return Ok(ExtractResult {
            extracted: extracted_count,
            patched: 0,
            errors: 0,
            elapsed_ms: start.elapsed().as_millis() as u64,
        });
    }

    // Run pipeline on extracted files
    let mut pipeline = extract_pipeline(&config);

    if let Some(handler) = config.on_event {
        pipeline = pipeline.with_event_handler(handler);
    }

    let outcomes = pipeline.run_with_outcomes().map_err(AppError::Pipeline)?;
    let summary: Summary = crate::outcome::OutcomeSummary::from_outcomes(&outcomes).into();

    Ok(ExtractResult {
        extracted: extracted_count,
        patched: summary.changed,
        errors: summary.errors,
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}

/// Primary identity reading shared by inspect/verify: semantic
/// (first top-level `LogicLabelId`, matching the simulator’s Save scan)
/// with the anchor scan as fallback. Returns
/// `(raw, tag_offset, payload_offset, payload_len, top_level_labels, nested_labels)`.
fn primary_identity(data: &[u8]) -> Result<(String, usize, usize, usize, usize, usize), AppError> {
    if let Ok(scan) = find_identity_labels(data)
        && let Some(label) = scan.labels.first()
    {
        let nested = scan.nested_texts.len();
        return Ok(match label.span {
            Some((start, end)) => {
                let header = if label.long_form { 9 } else { 3 };
                (
                    label.text.clone().unwrap_or_default(),
                    start,
                    start + header,
                    end - (start + header),
                    scan.labels.len(),
                    nested,
                )
            }
            None => (String::new(), 0, 0, 0, scan.labels.len(), nested),
        });
    }
    let parsed = read_student_identity(data).map_err(|e| AppError::Parse(e.to_string()))?;
    Ok((
        parsed.raw,
        parsed.tag_offset,
        parsed.payload_start,
        parsed.payload_len,
        1,
        0,
    ))
}

/// Inspect a .logic file and return its student identity.
pub fn inspect(config: InspectConfig) -> Result<InspectResult, AppError> {
    ensure_logic_file(&config.file)?;

    let data = read_binary(&config.file).map_err(|e| AppError::Io(std::io::Error::other(e)))?;
    let (raw, tag_offset, payload_offset, payload_len, top, nested) = primary_identity(&data)?;

    let result = InspectResult {
        path: config.file,
        tag_offset,
        payload_offset,
        payload_len,
        identity: raw,
        identity_labels: top,
        nested_identity_labels: nested,
    };

    // The library returns data and never prints; frontends render the result.
    Ok(result)
}

/// Verify a .logic file contains the expected identity.
pub fn verify(config: VerifyConfig) -> Result<(), AppError> {
    ensure_logic_file(&config.file)?;

    let expected = StudentIdentity::new(config.name, config.roll);
    expected.validate().map_err(crate::Error::from)?;

    let data = read_binary(&config.file).map_err(|e| AppError::Io(std::io::Error::other(e)))?;
    let (raw, _, _, _, _, _) = primary_identity(&data)?;

    if raw == expected.to_string() {
        Ok(())
    } else {
        Err(AppError::Mismatch {
            expected: expected.to_string(),
            actual: raw,
            path: config.file,
        })
    }
}

/// Spawn a patch job in a background thread.
///
/// Returns a receiver for progress events. The job runs independently
/// and sends events through the channel.
pub fn spawn_patch_job(config: PatchConfig) -> Receiver<Event> {
    let (tx, rx) = mpsc::channel();

    std::thread::spawn(move || {
        let mut pipeline = match build_pipeline(&config) {
            Ok(p) => p,
            Err(e) => {
                let _ = tx.send(Event::FileError {
                    path: PathBuf::new(),
                    error: e.to_string(),
                });
                let _ = tx.send(Event::Finished {
                    changed: 0,
                    total: 0,
                });
                return;
            }
        };

        // Compose handlers: forward every event to the channel and also
        // invoke the caller's handler. (Registering a second handler with
        // with_event_handler would replace, not compose.)
        let user_handler = config.on_event;
        pipeline = pipeline.with_event_handler({
            let tx = tx.clone();
            move |event| {
                if let Some(handler) = &user_handler {
                    handler(event.clone());
                }
                let _ = tx.send(event);
            }
        });

        // The pipeline emits its own Finished (with real counts) on success.
        // Only synthesize one when the run failed before reaching it.
        if let Err(err) = pipeline.run_with_outcomes() {
            let _ = tx.send(Event::FileError {
                path: PathBuf::new(),
                error: err.to_string(),
            });
            let _ = tx.send(Event::Finished {
                changed: 0,
                total: 0,
            });
        }
    });

    rx
}

/// Spawn an extract job in a background thread.
pub fn spawn_extract_job(config: ExtractConfig) -> Receiver<Event> {
    let (tx, rx) = mpsc::channel();

    std::thread::spawn(move || {
        // Extract and validate before the pipeline runs. The pipeline patches
        // everything under the output dir in place, so that dir must hold only
        // what we just wrote.
        if let Err(err) = extract_into(&config) {
            let _ = tx.send(Event::FileError {
                path: config.output_dir.clone(),
                error: format!("failed to extract assets: {err}"),
            });
            let _ = tx.send(Event::Finished {
                changed: 0,
                total: 0,
            });
            return;
        }

        let mut pipeline = extract_pipeline(&config);

        // Compose handlers: forward every event to the channel and also
        // invoke the caller's handler (see spawn_patch_job).
        let user_handler = config.on_event;
        pipeline = pipeline.with_event_handler({
            let tx = tx.clone();
            move |event| {
                if let Some(handler) = &user_handler {
                    handler(event.clone());
                }
                let _ = tx.send(event);
            }
        });

        // The pipeline emits its own Finished (with real counts) on success.
        // Only synthesize one when the run failed before reaching it.
        if let Err(err) = pipeline.run_with_outcomes() {
            let _ = tx.send(Event::FileError {
                path: PathBuf::new(),
                error: err.to_string(),
            });
            let _ = tx.send(Event::Finished {
                changed: 0,
                total: 0,
            });
        }
    });

    rx
}

// Private helper functions

fn build_pipeline(config: &PatchConfig) -> Result<Pipeline, AppError> {
    // Same invariant run_patch enforces: nothing is touched with an invalid identity.
    config.identity.validate().map_err(crate::Error::from)?;

    let (source, source_root) = match &config.source {
        PatchSource::Folder {
            path,
            config: folder_config,
        } => (
            Source::folder_with_config(path, *folder_config),
            Some(path.clone()),
        ),
        PatchSource::Files(files) => (Source::files(files.clone()), None),
    };

    Ok(
        Pipeline::new(source, config.output_dir.clone(), config.identity.clone())
            .with_parallel(config.options.parallel)
            .with_workers(config.options.workers.unwrap_or_else(default_workers))
            .with_dry_run(config.options.dry_run)
            .with_first_only(config.options.first_only)
            .with_preserve_structure(config.options.preserve_structure, source_root)
            .with_in_place(
                config.options.in_place,
                config.options.backup_dir.clone(),
                config.options.force,
            )
            .with_cancellation(config.cancel.clone()),
    )
}

/// Build the pipeline that patches freshly-extracted assets in place.
/// Shared by `run_extract` and `spawn_extract_job` so the two cannot drift;
/// callers attach their own event handler afterwards.
fn extract_pipeline(config: &ExtractConfig) -> Pipeline {
    let folder_cfg = FolderConfig {
        recursive: true,
        follow_symlinks: false,
    };
    Pipeline::new(
        Source::folder_with_config(&config.output_dir, folder_cfg),
        config.output_dir.clone(),
        config.identity.clone(),
    )
    .with_parallel(config.options.parallel)
    .with_workers(config.options.workers.unwrap_or_else(default_workers))
    .with_dry_run(config.options.dry_run)
    .with_in_place(true, None, true)
    .with_cancellation(config.cancel.clone())
}

/// Validate the identity, prepare the output directory and write the bundled
/// assets into it. Returns how many files were written.
fn extract_into(config: &ExtractConfig) -> Result<usize, AppError> {
    config.identity.validate().map_err(crate::Error::from)?;
    prepare_extract_dir(&config.output_dir, config.options.force)?;

    let mut count = 0;
    extract_dir_recursive(&ASSETS_DIR, &config.output_dir, Path::new(""), &mut count)?;
    Ok(count)
}

/// Make `dir` ready for extraction without silently destroying existing work.
/// A missing or empty directory is used as-is. A non-empty one is refused
/// unless `force` is set, in which case its contents are replaced.
fn prepare_extract_dir(dir: &Path, force: bool) -> Result<(), AppError> {
    if dir.exists() && fs::read_dir(dir)?.next().is_some() {
        if !force {
            return Err(AppError::OutputNotEmpty(dir.to_path_buf()));
        }
        fs::remove_dir_all(dir)?;
    }
    fs::create_dir_all(dir)?;
    Ok(())
}

fn extract_dir_recursive(
    dir: &include_dir::Dir,
    target_root: &Path,
    rel: &Path,
    count: &mut usize,
) -> std::io::Result<()> {
    if !dir_has_logic_files(dir) {
        return Ok(());
    }
    let cur = target_root.join(rel);
    fs::create_dir_all(&cur)?;
    for sub in dir.dirs() {
        let name = sub.path().file_name().unwrap_or_default();
        extract_dir_recursive(sub, target_root, &rel.join(name), count)?;
    }
    for file in dir.files() {
        if is_logic_file(file.path()) {
            let name = file.path().file_name().unwrap_or_default();
            fs::write(cur.join(name), file.contents())?;
            *count += 1;
        }
    }
    Ok(())
}

fn dir_has_logic_files(dir: &include_dir::Dir) -> bool {
    dir.files().any(|f| is_logic_file(f.path())) || dir.dirs().any(dir_has_logic_files)
}

fn ensure_logic_file(path: &Path) -> Result<(), AppError> {
    if !is_logic_file(path) {
        Err(AppError::InvalidFormat(format!(
            "expected a file with the exact lowercase .logic extension: {}",
            path.display()
        )))
    } else {
        Ok(())
    }
}

/// Errors that can occur in the application layer.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// Identity validation failed.
    #[error("validation error: {0}")]
    Validation(crate::error::Error),
    /// The processing pipeline failed.
    #[error("pipeline error: {0}")]
    Pipeline(crate::error::Error),
    /// An I/O operation failed.
    #[error("I/O error: {0}")]
    Io(std::io::Error),
    /// The file could not be parsed.
    #[error("parse error: {0}")]
    Parse(String),
    /// No bundled assets were found to extract.
    #[error("no assets found to extract")]
    NoAssets,
    /// The identity stored in a file differs from the expected one.
    #[error("identity mismatch in {}: expected {:?}, found {:?}", path.display(), expected, actual)]
    Mismatch {
        /// File whose identity mismatched.
        path: PathBuf,
        /// Identity expected by the caller.
        expected: String,
        /// Identity actually found in the file.
        actual: String,
    },
    /// The file does not match the expected .logic format.
    #[error("invalid format: {0}")]
    InvalidFormat(String),
    /// Extraction target already has contents and `force` was not requested.
    #[error("output directory is not empty (pass --force to replace it): {}", .0.display())]
    OutputNotEmpty(PathBuf),
}

impl From<crate::error::Error> for AppError {
    fn from(e: crate::error::Error) -> Self {
        AppError::Pipeline(e)
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::Io(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::StudentIdentity;
    use crate::test_support::logic_file;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn run_patch_processes_single_file() {
        let dir = tempdir().unwrap();
        logic_file(dir.path(), "Old", "BT24CS001");
        let out = tempdir().unwrap();

        let identity = StudentIdentity::new("New".into(), "BT24CS999".into());
        let config = PatchConfig {
            identity,
            source: PatchSource::Folder {
                path: dir.path().to_path_buf(),
                config: FolderConfig {
                    recursive: true,
                    follow_symlinks: false,
                },
            },
            output_dir: out.path().to_path_buf(),
            options: PatchOptions::default(),
            cancel: CancelToken::default(),
            on_event: None,
        };

        let result = run_patch(config).unwrap();
        assert_eq!(result.summary.total, 1);
        assert_eq!(result.summary.changed, 1);
    }

    #[test]
    fn run_patch_skips_non_logic_files() {
        let dir = tempdir().unwrap();
        logic_file(dir.path(), "Old", "BT24CS001");
        fs::write(dir.path().join("readme.txt"), b"ignore").unwrap();
        let out = tempdir().unwrap();

        let identity = StudentIdentity::new("New".into(), "BT24CS999".into());
        let config = PatchConfig {
            identity,
            source: PatchSource::Folder {
                path: dir.path().to_path_buf(),
                config: FolderConfig {
                    recursive: true,
                    follow_symlinks: false,
                },
            },
            output_dir: out.path().to_path_buf(),
            options: PatchOptions::default(),
            cancel: CancelToken::default(),
            on_event: None,
        };

        let result = run_patch(config).unwrap();
        assert_eq!(result.summary.total, 1);
    }

    #[test]
    fn run_patch_with_files_source() {
        let dir = tempdir().unwrap();
        let file1 = logic_file(dir.path(), "Old1", "BT24CS001");
        let file2 = logic_file(dir.path(), "Old2", "BT24CS002");
        let out = tempdir().unwrap();

        let identity = StudentIdentity::new("New".into(), "BT24CS999".into());
        let config = PatchConfig {
            identity,
            source: PatchSource::Files(vec![file1, file2]),
            output_dir: out.path().to_path_buf(),
            options: PatchOptions::default(),
            cancel: CancelToken::default(),
            on_event: None,
        };

        let result = run_patch(config).unwrap();
        assert_eq!(result.summary.total, 2);
        assert_eq!(result.summary.changed, 2);
    }

    #[test]
    fn inspect_returns_identity() {
        let dir = tempdir().unwrap();
        let file = logic_file(dir.path(), "Test", "BT24CS001");

        let config = InspectConfig { file, json: false };

        let result = inspect(config).unwrap();
        assert_eq!(result.identity, "Test BT24CS001");
    }

    #[test]
    fn verify_succeeds_on_match() {
        let dir = tempdir().unwrap();
        let file = logic_file(dir.path(), "Test", "BT24CS001");

        let config = VerifyConfig {
            file,
            name: "Test".into(),
            roll: "BT24CS001".into(),
        };

        assert!(verify(config).is_ok());
    }

    #[test]
    fn verify_fails_on_mismatch() {
        let dir = tempdir().unwrap();
        let file = logic_file(dir.path(), "Test", "BT24CS001");

        let config = VerifyConfig {
            file,
            name: "Wrong".into(),
            roll: "BT24CS001".into(),
        };

        assert!(verify(config).is_err());
    }

    #[test]
    fn extract_refuses_non_empty_output_without_force() {
        let dir = tempdir().unwrap();
        let out = dir.path().join("assets");
        fs::create_dir_all(&out).unwrap();
        let precious = out.join("my_work.txt");
        fs::write(&precious, b"do not delete").unwrap();

        let config = ExtractConfig {
            output_dir: out.clone(),
            identity: StudentIdentity::new("Test".into(), "BT24CS001".into()),
            options: PatchOptions {
                dry_run: true,
                ..Default::default()
            },
            cancel: CancelToken::default(),
            on_event: None,
        };

        assert!(matches!(
            run_extract(config),
            Err(AppError::OutputNotEmpty(_))
        ));
        assert_eq!(fs::read(&precious).unwrap(), b"do not delete");
    }

    #[test]
    fn extract_into_empty_dir_writes_assets() {
        let dir = tempdir().unwrap();
        let out = dir.path().join("assets");
        let config = ExtractConfig {
            output_dir: out.clone(),
            identity: StudentIdentity::new("Test".into(), "BT24CS001".into()),
            options: PatchOptions::default(),
            cancel: CancelToken::default(),
            on_event: None,
        };
        let count = extract_into(&config).unwrap();
        assert!(count > 0);
        assert!(out.exists());
    }

    #[test]
    fn spawn_patch_job_emits_exactly_one_finished_with_real_counts() {
        let dir = tempdir().unwrap();
        logic_file(dir.path(), "Old", "BT24CS001");
        let out = tempdir().unwrap();

        let seen_by_user_handler = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen_clone = seen_by_user_handler.clone();

        let config = PatchConfig {
            identity: StudentIdentity::new("New".into(), "BT24CS999".into()),
            source: PatchSource::Folder {
                path: dir.path().to_path_buf(),
                config: FolderConfig {
                    recursive: true,
                    follow_symlinks: false,
                },
            },
            output_dir: out.path().to_path_buf(),
            options: PatchOptions::default(),
            cancel: CancelToken::default(),
            on_event: Some(Box::new(move |_event| {
                seen_clone.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            })),
        };

        let rx = spawn_patch_job(config);
        let mut finished: Vec<(usize, usize)> = Vec::new();
        for event in rx {
            if let Event::Finished { changed, total } = event {
                finished.push((changed, total));
            }
        }

        // Regression: the spawn wrapper used to send a second synthetic
        // Finished{0,0} after the pipeline's own, double-printing summaries.
        assert_eq!(finished, vec![(1, 1)]);
        // The caller's handler must be composed, not replaced.
        assert!(seen_by_user_handler.load(std::sync::atomic::Ordering::Relaxed) > 0);
    }

    #[test]
    fn extract_with_force_replaces_non_empty_output() {
        let dir = tempdir().unwrap();
        let out = dir.path().join("assets");
        fs::create_dir_all(&out).unwrap();
        let precious = out.join("my_work.txt");
        fs::write(&precious, b"do not delete").unwrap();

        let config = ExtractConfig {
            output_dir: out.clone(),
            identity: StudentIdentity::new("Test".into(), "BT24CS001".into()),
            options: PatchOptions {
                force: true,
                ..Default::default()
            },
            cancel: CancelToken::default(),
            on_event: None,
        };

        let result = run_extract(config).unwrap();
        assert!(result.extracted > 0);
        assert!(!precious.exists(), "force must replace prior contents");
        assert!(out.join("exp 1").is_dir());
    }
}
