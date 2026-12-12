//! Background job lifecycle for `logic-patcher-gui`.
//!
//! Owns the spawn/cancel/poll lifecycle that used to be spread across
//! `worker.rs` (spawn) and `PatcherView::poll_worker_events` (poll):
//! a [`JobHandle`] wraps the core event channel plus the cooperative
//! [`CancelToken`]. Polling is a pure drain of the channel — the GPUI
//! executor loop in the view only supplies the 16 ms timer and applies
//! the returned events to state.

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

/// One polling step's worth of drained events.
#[derive(Debug, Default)]
pub struct PollStep {
    /// Events received since the last poll, in arrival order.
    pub events: Vec<Event>,
    /// True once an `Event::Finished` has been drained (job over).
    pub finished: bool,
}

/// Handle to a running background patch/extract job.
pub struct JobHandle {
    cancel: CancelToken,
    rx: Receiver<Event>,
}

impl JobHandle {
    /// Wrap an existing event channel (test seam; also how the spawn
    /// constructors below build handles).
    pub fn from_receiver(rx: Receiver<Event>, cancel: CancelToken) -> Self {
        Self { cancel, rx }
    }

    /// Spawn a patch job for the selected paths and options.
    pub fn spawn_patch(
        mode: InputMode,
        paths: Vec<PathBuf>,
        output_dir: PathBuf,
        identity: StudentIdentity,
        options: PatchOptions,
        cancel: CancelToken,
    ) -> Self {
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
            cancel: cancel.clone(),
            confirm_in_place: None, // GUI always passes force=true for patch jobs
            on_event: None,         // Events are forwarded via the channel
        };

        Self::from_receiver(app_spawn_patch_job(config), cancel)
    }

    /// Spawn an extract job (extract assets, then patch them in place).
    pub fn spawn_extract(
        output_dir: PathBuf,
        identity: StudentIdentity,
        options: PatchOptions,
        cancel: CancelToken,
    ) -> Self {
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
            cancel: cancel.clone(),
            on_event: None,
        };

        Self::from_receiver(app_spawn_extract_job(config), cancel)
    }

    /// The cooperative cancellation token for this job (cloneable;
    /// cancelling either copy stops the worker between files).
    pub fn cancel_token(&self) -> CancelToken {
        self.cancel.clone()
    }

    /// Request cancellation of the worker.
    ///
    /// Part of the lifecycle API (exercised by tests); the view's
    /// cancel button currently routes through `PatcherState`'s copy
    /// of the same token.
    #[allow(dead_code)]
    pub fn request_cancel(&self) {
        self.cancel.cancel();
    }

    /// Whether cancellation has been requested.
    #[allow(dead_code)]
    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// Drain all currently-queued events without blocking.
    pub fn poll(&mut self) -> PollStep {
        let mut step = PollStep::default();
        while let Ok(event) = self.rx.try_recv() {
            step.finished |= matches!(event, Event::Finished { .. });
            step.events.push(event);
        }
        step
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn poll_drains_events_in_order_and_flags_finished() {
        let (tx, rx) = mpsc::channel();
        let mut job = JobHandle::from_receiver(rx, CancelToken::default());

        assert!(!job.poll().finished);

        tx.send(Event::Started { total_files: 1 }).unwrap();
        tx.send(Event::Finished {
            changed: 1,
            total: 1,
        })
        .unwrap();

        let step = job.poll();
        assert!(step.finished);
        assert_eq!(step.events.len(), 2);
        assert!(matches!(step.events[0], Event::Started { total_files: 1 }));

        // A drained channel stays drained (and unfinshed on later polls).
        let again = job.poll();
        assert!(again.events.is_empty() && !again.finished);
    }

    #[test]
    fn cancel_token_is_shared_with_the_handle() {
        let (_tx, rx) = mpsc::channel();
        let cancel = CancelToken::default();
        let job = JobHandle::from_receiver(rx, cancel.clone());

        assert!(!job.is_cancelled());
        job.cancel_token().cancel();
        assert!(job.is_cancelled());
        assert!(cancel.is_cancelled());

        job.request_cancel();
        assert!(job.is_cancelled());
    }

    #[test]
    fn spawn_patch_job_streams_events_to_finished() {
        use logic_patcher_core::{STRICT_ANCHOR, TC_STRING, encode};
        let dir = tempfile::tempdir().unwrap();
        let payload = encode("Old Name OLD001");
        let mut data = vec![0xAC, 0xED, 0x00, 0x05];
        data.extend_from_slice(STRICT_ANCHOR);
        data.push(TC_STRING);
        data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        data.extend_from_slice(&payload);
        let input = dir.path().join("a.logic");
        std::fs::write(&input, &data).unwrap();

        let mut job = JobHandle::spawn_patch(
            InputMode::Files,
            vec![input],
            dir.path().join("out"),
            StudentIdentity::new("New Name".into(), "NEW001".into()),
            PatchOptions::default(),
            CancelToken::default(),
        );

        // Bounded poll loop: the job must finish promptly, never hang.
        let mut saw_patched = false;
        let mut finished = false;
        for _ in 0..500 {
            let step = job.poll();
            for event in &step.events {
                saw_patched |= matches!(event, Event::FilePatched { .. });
            }
            if step.finished {
                finished = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(finished, "job never emitted Finished");
        assert!(saw_patched, "job never emitted FilePatched");
    }
}
