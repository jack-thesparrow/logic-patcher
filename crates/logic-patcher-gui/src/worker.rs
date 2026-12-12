//! Background worker bridge between `logic-patcher-core::app` and `gpui`.

use crate::state::{InputMode, PatchOptions};
use logic_patcher_core::{
    CancelToken, Event, StudentIdentity,
    app::{
        ExtractConfig, PatchConfig, PatchOptions as AppPatchOptions, PatchSource,
        spawn_extract_job as app_spawn_extract_job, spawn_patch_job as app_spawn_patch_job,
    },
};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

/// Spawn a background thread running the patch job for the selected paths and options.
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
    let source = if mode == InputMode::Folders && paths.len() == 1 {
        PatchSource::Folder {
            path: paths[0].clone(),
            config: logic_patcher_core::FolderConfig {
                recursive: options.recursive,
                follow_symlinks: options.follow_symlinks,
            },
        }
    } else {
        PatchSource::Files(paths)
    };

    let app_options = AppPatchOptions {
        parallel: options.parallel,
        workers: Some(options.jobs),
        dry_run: options.dry_run,
        first_only: options.first_only,
        preserve_structure: options.preserve_structure,
        in_place: options.in_place,
        backup_dir: None,
        force: true,
    };

    let config = PatchConfig {
        identity,
        source,
        output_dir,
        options: app_options,
        cancel,
        confirm_in_place: None, // GUI always passes force=true for patch jobs
        on_event: None,         // Events are forwarded via the channel in spawn_patch_job
    };

    app_spawn_patch_job(config)
}

/// Extract bundled assets into `output_dir` and patch them in-place with `identity`.
pub fn spawn_extract_job(
    output_dir: PathBuf,
    identity: StudentIdentity,
    options: PatchOptions,
    cancel: CancelToken,
) -> Receiver<Event> {
    let app_options = AppPatchOptions {
        parallel: options.parallel,
        workers: Some(options.jobs),
        dry_run: options.dry_run,
        first_only: false,
        preserve_structure: true,
        in_place: false,
        backup_dir: None,
        force: false,
    };

    let config = ExtractConfig {
        output_dir,
        identity,
        options: app_options,
        cancel,
        on_event: None,
    };

    app_spawn_extract_job(config)
}
