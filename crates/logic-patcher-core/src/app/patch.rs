//! Batch patch operation: `run_patch` and the background-thread variant.

use super::AppError;
use crate::{
    CancelToken, Event, FileOutcome, FolderConfig, Pipeline, Source, StudentIdentity, Summary,
    default_workers,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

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
    /// Optional in-place confirmation handler (see
    /// `Pipeline::with_in_place_confirmation`); `None` means in-place
    /// runs without `force` are refused with a typed error.
    pub confirm_in_place: Option<Arc<dyn Fn(usize) -> std::io::Result<bool> + Send + Sync>>,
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

    if let Some(confirm) = &config.confirm_in_place {
        let confirm = Arc::clone(confirm);
        pipeline = pipeline.with_in_place_confirmation(move |total| confirm(total));
    }
    if let Some(handler) = config.on_event {
        pipeline = pipeline.with_event_handler(handler);
    }

    let outcomes = pipeline.run_with_outcomes().map_err(AppError::Pipeline)?;
    let summary = crate::outcome::OutcomeSummary::from_outcomes(&outcomes).into();

    Ok(PatchResult { summary, outcomes })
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

    let mut pipeline = Pipeline::new(source, config.output_dir.clone(), config.identity.clone())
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
        .with_cancellation(config.cancel.clone());
    if let Some(confirm) = &config.confirm_in_place {
        let confirm = Arc::clone(confirm);
        pipeline = pipeline.with_in_place_confirmation(move |total| confirm(total));
    }
    Ok(pipeline)
}

#[cfg(test)]
mod tests {
    use super::*;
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
            confirm_in_place: None,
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
            confirm_in_place: None,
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
            confirm_in_place: None,
        };

        let result = run_patch(config).unwrap();
        assert_eq!(result.summary.total, 2);
        assert_eq!(result.summary.changed, 2);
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
            confirm_in_place: None,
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
}
