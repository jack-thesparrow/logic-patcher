//! Background worker bridge between `logic-patcher-core::Pipeline` and `gpui`.

use crate::state::{InputMode, PatchOptions};
use include_dir::{Dir, include_dir};
use logic_patcher_core::{CancelToken, Event, FolderConfig, Pipeline, Source, StudentIdentity};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

static ASSETS_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../assets");

/// Spawn a background thread running `Pipeline` for the selected paths and options.
///
/// Returns a channel receiver of `Event`s that the UI polls on its executor.
pub fn spawn_patch_job(
    mode: InputMode,
    paths: Vec<PathBuf>,
    output_dir: PathBuf,
    identity: StudentIdentity,
    options: PatchOptions,
    cancel: CancelToken,
) -> Receiver<Event> {
    let (tx, rx) = mpsc::channel();

    std::thread::spawn(move || {
        let folder_cfg = FolderConfig {
            recursive: options.recursive,
            follow_symlinks: options.follow_symlinks,
        };

        let (source, source_root) = if mode == InputMode::Folders && paths.len() == 1 {
            let root = paths[0].clone();
            (Source::folder_with_config(&root, folder_cfg), Some(root))
        } else {
            let mut all_files = Vec::new();
            for path in &paths {
                let src = match mode {
                    InputMode::Folders => Source::folder_with_config(path, folder_cfg),
                    InputMode::Files => Source::files([path.clone()]),
                };
                match src.collect() {
                    Ok(found) => all_files.extend(found),
                    Err(err) => {
                        let _ = tx.send(Event::FileError {
                            path: path.clone(),
                            error: err.to_string(),
                        });
                    }
                }
            }
            (Source::files(all_files), None)
        };

        let pipeline = Pipeline::new(source, output_dir, identity)
            .with_parallel(options.parallel)
            .with_workers(options.jobs)
            .with_dry_run(options.dry_run)
            .with_preserve_structure(options.preserve_structure, source_root)
            .with_in_place(options.in_place, None, true)
            .with_cancellation(cancel)
            .with_event_handler({
                let tx = tx.clone();
                move |event| {
                    let _ = tx.send(event);
                }
            });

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

/// Extract bundled assets into `output_dir` and patch them in-place with `identity`.
pub fn spawn_extract_job(
    output_dir: PathBuf,
    identity: StudentIdentity,
    options: PatchOptions,
    cancel: CancelToken,
) -> Receiver<Event> {
    let (tx, rx) = mpsc::channel();

    std::thread::spawn(move || {
        if let Err(err) = extract_dir_recursive(&ASSETS_DIR, &output_dir, Path::new("")) {
            let _ = tx.send(Event::FileError {
                path: output_dir.clone(),
                error: format!("failed to extract assets: {err}"),
            });
            let _ = tx.send(Event::Finished {
                changed: 0,
                total: 0,
            });
            return;
        }

        let folder_cfg = FolderConfig {
            recursive: true,
            follow_symlinks: false,
        };
        let pipeline = Pipeline::new(
            Source::folder_with_config(&output_dir, folder_cfg),
            output_dir,
            identity,
        )
        .with_parallel(options.parallel)
        .with_workers(options.jobs)
        .with_dry_run(options.dry_run)
        .with_in_place(true, None, true)
        .with_cancellation(cancel)
        .with_event_handler({
            let tx = tx.clone();
            move |event| {
                let _ = tx.send(event);
            }
        });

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

fn dir_has_logic_files(dir: &Dir) -> bool {
    dir.files()
        .any(|f| logic_patcher_core::is_logic_file(f.path()))
        || dir.dirs().any(dir_has_logic_files)
}

fn extract_dir_recursive(dir: &Dir, target_root: &Path, rel: &Path) -> std::io::Result<()> {
    if !dir_has_logic_files(dir) {
        return Ok(());
    }
    let cur = target_root.join(rel);
    fs::create_dir_all(&cur)?;
    for sub in dir.dirs() {
        let name = sub.path().file_name().unwrap_or_default();
        extract_dir_recursive(sub, target_root, &rel.join(name))?;
    }
    for file in dir.files() {
        if logic_patcher_core::is_logic_file(file.path()) {
            let name = file.path().file_name().unwrap_or_default();
            fs::write(cur.join(name), file.contents())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_tree(root: &Path, files: &mut Vec<PathBuf>, empty_dirs: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(root) else {
            return;
        };
        let mut has_any = false;
        for entry in entries.flatten() {
            has_any = true;
            let path = entry.path();
            if path.is_dir() {
                collect_tree(&path, files, empty_dirs);
            } else {
                files.push(path);
            }
        }
        if !has_any {
            empty_dirs.push(root.to_path_buf());
        }
    }

    #[test]
    fn extract_preserves_structure_and_only_extracts_logic_files() {
        let dir = tempfile::tempdir().unwrap();
        extract_dir_recursive(&ASSETS_DIR, dir.path(), Path::new("")).unwrap();

        let mut files = Vec::new();
        let mut empty_dirs = Vec::new();
        collect_tree(dir.path(), &mut files, &mut empty_dirs);

        assert!(!files.is_empty(), "expected at least one .logic file");
        assert!(
            empty_dirs.is_empty(),
            "unexpected empty directories: {empty_dirs:?}"
        );
        for file in &files {
            assert!(
                logic_patcher_core::is_logic_file(file),
                "unexpected non-.logic file extracted: {}",
                file.display()
            );
            assert!(
                file.strip_prefix(dir.path())
                    .unwrap()
                    .parent()
                    .is_some_and(|p| !p.as_os_str().is_empty()),
                "expected folder structure to be preserved for {}",
                file.display()
            );
        }
    }
}
