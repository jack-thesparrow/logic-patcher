//! Extract operation: write bundled `.logic` assets out and patch them.

use super::AppError;
use super::patch::PatchOptions;
use crate::{
    CancelToken, Event, FolderConfig, Pipeline, Source, StudentIdentity, Summary, default_workers,
    is_logic_file,
};
use include_dir::{Dir, include_dir};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

static ASSETS_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../assets");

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::StudentIdentity;
    use std::fs;
    use tempfile::tempdir;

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
