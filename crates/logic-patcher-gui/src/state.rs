//! Headless application state for `logic-patcher-gui`.
//!
//! Kept independent of `gpui` so all state transitions, path filtering,
//! normalization, and event handling can be unit-tested without a GPU window.

use logic_patcher_core::app::{InspectConfig, inspect as inspect_identity};
use logic_patcher_core::{
    CancelToken, Event, FolderConfig, Source, StudentIdentity, is_logic_file,
};
use std::path::{Path, PathBuf};

/// Whether the user is adding folders or individual `.logic` files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Folders,
    Files,
}

/// Visual severity of a log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    Info,
    Ok,
    Skipped,
    Error,
    Header,
}

/// A single entry in the GUI log panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub kind: LogKind,
    pub text: String,
}

/// Status of the background GitHub Releases update check.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available {
        version: String,
        release_url: String,
        asset_url: Option<String>,
    },
    Failed(String),
}

/// Pipeline options exposed in the GUI, mirroring CLI flags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchOptions {
    pub recursive: bool,
    pub follow_symlinks: bool,
    pub preserve_structure: bool,
    pub dry_run: bool,
    pub first_only: bool,
    pub in_place: bool,
    pub parallel: bool,
    pub jobs: usize,
}

impl Default for PatchOptions {
    fn default() -> Self {
        let jobs = std::thread::available_parallelism()
            .map(|n| n.get().saturating_mul(2).clamp(1, 32))
            .unwrap_or(4);
        Self {
            recursive: true,
            follow_symlinks: false,
            preserve_structure: true,
            dry_run: false,
            first_only: false,
            in_place: false,
            parallel: true,
            jobs,
        }
    }
}

/// Complete mutable state for the patcher window.
#[derive(Debug, Clone)]
pub struct PatcherState {
    pub name: String,
    pub roll: String,
    pub name_invalid: bool,
    pub roll_invalid: bool,
    pub mode: InputMode,
    pub options: PatchOptions,
    pub folder_paths: Vec<PathBuf>,
    pub file_paths: Vec<PathBuf>,
    pub selected_indices: Vec<usize>,
    pub output_dir: Option<PathBuf>,
    pub last_output_dir: Option<PathBuf>,
    pub running: bool,
    pub completed: usize,
    pub total: usize,
    pub changed: usize,
    pub logs: Vec<LogEntry>,
    pub status_text: String,
    pub status_kind: StatusKind,
    pub cancel: Option<CancelToken>,
    pub update_status: UpdateStatus,
}

/// Semantic kind behind `status_text`.
///
/// The text is for display; presenters (e.g. Pirate Mode) must match on
/// this kind, never on the wording of the text. The pair is only ever
/// mutated through `set_status`, so the two cannot drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Ready,
    Running,
    Done,
    Verified,
    Error,
    /// User input is missing or invalid (no files, empty name/roll).
    InvalidInput,
    /// The selected file is not a `.logic` file.
    InvalidFile,
    Cancelled,
    /// Informational text with no stronger meaning (update notices,
    /// "inspected …", "log copied …").
    Info,
}

impl Default for PatcherState {
    fn default() -> Self {
        Self {
            name: String::new(),
            roll: String::new(),
            name_invalid: false,
            roll_invalid: false,
            mode: InputMode::Folders,
            options: PatchOptions::default(),
            folder_paths: Vec::new(),
            file_paths: Vec::new(),
            selected_indices: Vec::new(),
            output_dir: None,
            last_output_dir: None,
            running: false,
            completed: 0,
            total: 0,
            changed: 0,
            logs: Vec::new(),
            status_text: "Ready".into(),
            status_kind: StatusKind::Ready,
            cancel: None,
            update_status: UpdateStatus::Idle,
        }
    }
}

impl PatcherState {
    /// Return the path list for the currently active `InputMode`.
    pub fn active_paths(&self) -> &[PathBuf] {
        match self.mode {
            InputMode::Folders => &self.folder_paths,
            InputMode::Files => &self.file_paths,
        }
    }

    /// Return a mutable reference to the path list for the currently active `InputMode`.
    pub fn active_paths_mut(&mut self) -> &mut Vec<PathBuf> {
        match self.mode {
            InputMode::Folders => &mut self.folder_paths,
            InputMode::Files => &mut self.file_paths,
        }
    }

    /// Validate inputs before starting a pipeline run, preserving exact casing.
    pub fn validate_inputs(&mut self) -> Result<StudentIdentity, &'static str> {
        self.name_invalid = self.name.trim().is_empty();
        self.roll_invalid = self.roll.trim().is_empty();

        if self.name_invalid || self.roll_invalid {
            return Err("Full Name and Roll Number are required.");
        }
        if self.active_paths().is_empty() {
            return Err(match self.mode {
                InputMode::Folders => "Add at least one folder.",
                InputMode::Files => "Add at least one .logic file.",
            });
        }
        let identity = StudentIdentity::new(self.name.trim().into(), self.roll.trim().into());
        if identity.validate().is_err() {
            self.name_invalid = true;
            self.roll_invalid = true;
            return Err("Name and roll number exceed the .logic format length limit.");
        }
        Ok(identity)
    }

    /// Switch input mode while preserving each mode's uploaded paths.
    pub fn set_mode(&mut self, mode: InputMode) {
        if self.mode != mode {
            self.mode = mode;
            self.selected_indices.clear();
        }
    }

    /// Add dropped or picked paths, deduplicating and filtering by `InputMode`.
    ///
    /// In `Files` mode, dropped directories are walked for `.logic` files,
    /// matching the Python GUI behavior.
    pub fn add_paths(&mut self, incoming: impl IntoIterator<Item = PathBuf>) -> usize {
        let mode = self.mode;
        let target = self.active_paths_mut();
        let mut added = 0;
        for path in incoming {
            match mode {
                InputMode::Folders => {
                    if path.is_dir() && !target.contains(&path) {
                        target.push(path);
                        added += 1;
                    }
                }
                InputMode::Files => {
                    if path.is_file() {
                        if path.extension().is_some_and(|ext| ext == "logic")
                            && !target.contains(&path)
                        {
                            target.push(path);
                            added += 1;
                        }
                    } else if path.is_dir()
                        && let Ok(found) = Source::folder_with_config(
                            &path,
                            FolderConfig {
                                recursive: true,
                                follow_symlinks: false,
                            },
                        )
                        .collect()
                    {
                        for file in found {
                            if !target.contains(&file) {
                                target.push(file);
                                added += 1;
                            }
                        }
                    }
                }
            }
        }
        added
    }

    /// Toggle selection of a path row.
    pub fn toggle_selected(&mut self, index: usize) {
        if index >= self.active_paths().len() {
            return;
        }
        if let Some(pos) = self.selected_indices.iter().position(|&i| i == index) {
            self.selected_indices.remove(pos);
        } else {
            self.selected_indices.push(index);
        }
    }

    /// Remove all selected path rows.
    pub fn remove_selected(&mut self) {
        if self.selected_indices.is_empty() {
            return;
        }
        let mut to_remove = self.selected_indices.clone();
        to_remove.sort_unstable();
        to_remove.dedup();
        let target = self.active_paths_mut();
        for idx in to_remove.into_iter().rev() {
            if idx < target.len() {
                target.remove(idx);
            }
        }
        self.selected_indices.clear();
    }

    /// Clear all queued paths for the active mode.
    pub fn clear_paths(&mut self) {
        self.active_paths_mut().clear();
        self.selected_indices.clear();
    }

    /// Replace a path at the given index with one or more new paths.
    pub fn replace_path(&mut self, index: usize, new_path: PathBuf) {
        let target = self.active_paths_mut();
        if index < target.len() {
            target[index] = new_path;
        }
    }

    /// Mark the state as starting a new run.
    pub fn begin_run(&mut self, cancel: CancelToken, out_dir: PathBuf) {
        self.running = true;
        self.completed = 0;
        self.total = 0;
        self.changed = 0;
        self.logs.clear();
        self.last_output_dir = Some(out_dir);
        self.set_status(StatusKind::Running, "Processing…");
        self.cancel = Some(cancel);
    }

    /// Set the status text and its kind together (the only mutation path).
    pub fn set_status(&mut self, kind: StatusKind, text: impl Into<String>) {
        self.status_kind = kind;
        self.status_text = text.into();
    }

    /// Request cancellation of the active run, if any.
    pub fn request_cancel(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
            self.set_status(StatusKind::Cancelled, "Cancelled by user");
        }
    }

    /// Apply a core pipeline `Event` to the GUI state.
    pub fn apply_event(&mut self, event: &Event) {
        match event {
            Event::Started { total_files } => {
                self.total = *total_files;
                self.completed = 0;
                self.logs.push(LogEntry {
                    kind: LogKind::Header,
                    text: format!("── Processing {total_files} file(s)"),
                });
            }
            Event::FilePatched { .. } => {
                self.logs.push(LogEntry {
                    kind: LogKind::Ok,
                    text: event.as_log_line(),
                });
            }
            Event::FileSkipped { .. } => {
                self.logs.push(LogEntry {
                    kind: LogKind::Skipped,
                    text: event.as_log_line(),
                });
            }
            Event::IdentityLabels { .. } => {
                self.logs.push(LogEntry {
                    kind: LogKind::Skipped,
                    text: event.as_log_line(),
                });
            }
            Event::FileError { .. } => {
                self.logs.push(LogEntry {
                    kind: LogKind::Error,
                    text: event.as_log_line(),
                });
            }
            Event::Progress { completed, total } => {
                self.completed = *completed;
                self.total = *total;
            }
            Event::Finished { changed, total } => {
                self.running = false;
                self.cancel = None;
                self.changed = *changed;
                self.total = *total;
                self.logs.push(LogEntry {
                    kind: LogKind::Header,
                    text: "==========================================".into(),
                });
                self.logs.push(LogEntry {
                    kind: LogKind::Info,
                    text: format!("Files changed : {changed} / {total}"),
                });
                if let Some(out) = &self.last_output_dir {
                    self.logs.push(LogEntry {
                        kind: LogKind::Info,
                        text: format!("Output        : {}", out.display()),
                    });
                    self.set_status(
                        StatusKind::Done,
                        format!(
                            "Done — {changed} file(s) patched  ·  Output: {}",
                            out.display()
                        ),
                    );
                } else {
                    self.set_status(
                        StatusKind::Done,
                        format!("Done — {changed} file(s) patched"),
                    );
                }
            }
            Event::FileStarted { .. } | Event::BytesProgress { .. } | _ => {}
        }
    }

    /// Inspect a `.logic` file without modifying it and append details to the log.
    pub fn inspect_file(&mut self, path: &Path) {
        self.logs.push(LogEntry {
            kind: LogKind::Header,
            text: format!("── Inspect: {}", path.display()),
        });
        if !is_logic_file(path) {
            self.logs.push(LogEntry {
                kind: LogKind::Error,
                text: "ERROR: expected a file with the exact lowercase .logic extension".into(),
            });
            self.set_status(StatusKind::InvalidFile, "Inspect failed: not a .logic file");
            return;
        }
        match inspect_identity(InspectConfig {
            file: path.to_path_buf(),
            json: false,
        }) {
            Ok(result) => {
                self.logs.push(LogEntry {
                    kind: LogKind::Ok,
                    text: format!("[OK] Identity       : {}", result.identity),
                });
                self.logs.push(LogEntry {
                    kind: LogKind::Info,
                    text: format!("     TC_STRING off  : {}", result.tag_offset),
                });
                self.logs.push(LogEntry {
                    kind: LogKind::Info,
                    text: format!("     Payload offset : {}", result.payload_offset),
                });
                self.logs.push(LogEntry {
                    kind: LogKind::Info,
                    text: format!("     MUTF-8 bytes   : {}", result.payload_len),
                });
                if result.identity_labels != 1 {
                    self.logs.push(LogEntry {
                        kind: LogKind::Info,
                        text: format!("     Identity labels: {}", result.identity_labels),
                    });
                }
                if result.nested_identity_labels > 0 {
                    self.logs.push(LogEntry {
                        kind: LogKind::Info,
                        text: format!(
                            "     Nested labels  : {} (not patched)",
                            result.nested_identity_labels
                        ),
                    });
                }
                self.set_status(StatusKind::Info, format!("Inspected: {}", result.identity));
            }
            Err(err) => {
                self.logs.push(LogEntry {
                    kind: LogKind::Error,
                    text: format!("ERROR: {err}"),
                });
                self.set_status(StatusKind::Error, format!("Inspect failed: {err}"));
            }
        }
    }

    /// Verify a `.logic` file against the current `name` and `roll` inputs.
    pub fn verify_file(&mut self, path: &Path) {
        self.name_invalid = self.name.trim().is_empty();
        self.roll_invalid = self.roll.trim().is_empty();
        if self.name_invalid || self.roll_invalid {
            self.logs.push(LogEntry {
                kind: LogKind::Error,
                text: "ERROR: enter Full Name and Roll Number before verifying.".into(),
            });
            self.set_status(
                StatusKind::InvalidInput,
                "Verify requires Full Name and Roll Number.",
            );
            return;
        }
        if !is_logic_file(path) {
            self.logs.push(LogEntry {
                kind: LogKind::Error,
                text: "ERROR: expected a file with the exact lowercase .logic extension".into(),
            });
            self.set_status(StatusKind::InvalidFile, "Verify failed: not a .logic file");
            return;
        }

        let expected = StudentIdentity::new(self.name.trim().into(), self.roll.trim().into());
        if let Err(err) = expected.validate() {
            self.logs.push(LogEntry {
                kind: LogKind::Error,
                text: format!("ERROR: {err}"),
            });
            self.set_status(StatusKind::Error, format!("Verify failed: {err}"));
            return;
        }

        self.logs.push(LogEntry {
            kind: LogKind::Header,
            text: format!("── Verify: {}", path.display()),
        });
        match inspect_identity(InspectConfig {
            file: path.to_path_buf(),
            json: false,
        }) {
            Ok(result) => {
                let expected_raw = expected.to_string();
                if result.identity == expected_raw {
                    self.logs.push(LogEntry {
                        kind: LogKind::Ok,
                        text: format!("[OK] Verified: {}", result.identity),
                    });
                    self.set_status(
                        StatusKind::Verified,
                        format!("Verified: {}", path.display()),
                    );
                } else {
                    self.logs.push(LogEntry {
                        kind: LogKind::Error,
                        text: format!(
                            "ERROR: mismatch — expected {:?}, found {:?}",
                            expected_raw, result.identity
                        ),
                    });
                    self.set_status(StatusKind::Error, "Verify failed: identity mismatch");
                }
            }
            Err(err) => {
                self.logs.push(LogEntry {
                    kind: LogKind::Error,
                    text: format!("ERROR: {err}"),
                });
                self.set_status(StatusKind::Error, format!("Verify failed: {err}"));
            }
        }
    }

    /// Return all log lines joined with newlines for clipboard copy.
    pub fn logs_plain_text(&self) -> String {
        self.logs
            .iter()
            .map(|entry| entry.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Return progress fraction in `0.0..=1.0`.
    pub fn progress_fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.completed as f32 / self.total as f32).clamp(0.0, 1.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn validate_inputs_preserves_exact_name_and_roll() {
        let mut state = PatcherState::default();
        assert!(state.validate_inputs().is_err());
        assert!(state.name_invalid);
        assert!(state.roll_invalid);

        state.name = "  rahul TUDU ".into();
        state.roll = " bt24cs001 ".into();
        assert!(state.validate_inputs().is_err());

        state.folder_paths.push(PathBuf::from("/tmp"));
        let id = state.validate_inputs().unwrap();
        assert_eq!(id.name, "rahul TUDU");
        assert_eq!(id.roll, "bt24cs001");
    }

    #[test]
    fn add_paths_filters_by_mode_and_persists_across_modes() {
        let dir = tempdir().unwrap();
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).unwrap();
        let logic_file = sub.join("a.logic");
        let txt_file = dir.path().join("b.txt");
        fs::write(&logic_file, b"x").unwrap();
        fs::write(&txt_file, b"y").unwrap();

        let mut state = PatcherState::default();
        assert_eq!(state.mode, InputMode::Folders);
        assert_eq!(
            state.add_paths([sub.clone(), sub.clone(), logic_file.clone()]),
            1
        );
        assert_eq!(state.active_paths(), std::slice::from_ref(&sub));

        state.set_mode(InputMode::Files);
        assert!(state.active_paths().is_empty());
        // Dropping a directory in Files mode collects .logic files inside it
        assert_eq!(state.add_paths([txt_file, dir.path().to_path_buf()]), 1);
        assert_eq!(state.active_paths(), std::slice::from_ref(&logic_file));

        // Switching back preserves both modes' uploaded paths
        state.set_mode(InputMode::Folders);
        assert_eq!(state.active_paths(), &[sub]);
        state.set_mode(InputMode::Files);
        assert_eq!(state.active_paths(), &[logic_file]);
    }

    #[test]
    fn selection_and_remove_selected_work() {
        let mut state = PatcherState {
            folder_paths: vec![PathBuf::from("a"), PathBuf::from("b"), PathBuf::from("c")],
            ..Default::default()
        };
        state.toggle_selected(0);
        state.toggle_selected(2);
        state.remove_selected();
        assert_eq!(state.active_paths(), &[PathBuf::from("b")]);
        assert!(state.selected_indices.is_empty());
    }

    #[test]
    fn apply_event_updates_progress_and_logs() {
        let mut state = PatcherState::default();
        state.begin_run(
            CancelToken::default(),
            PathBuf::from("/tmp/replaced_output"),
        );
        assert!(state.running);

        state.apply_event(&Event::Started { total_files: 2 });
        assert_eq!(state.total, 2);

        state.apply_event(&Event::FilePatched {
            path: PathBuf::from("a.logic"),
            destination: PathBuf::from("/tmp/replaced_output/a.logic"),
            identity: StudentIdentity::new("A".into(), "1".into()),
        });
        state.apply_event(&Event::Progress {
            completed: 1,
            total: 2,
        });
        assert!((state.progress_fraction() - 0.5).abs() < f32::EPSILON);

        state.apply_event(&Event::Finished {
            changed: 1,
            total: 2,
        });
        assert!(!state.running);
        assert_eq!(state.logs[1].kind, LogKind::Ok);
        assert!(state.status_text.contains("Done"));
        assert_eq!(state.status_kind, StatusKind::Done);
    }

    #[test]
    fn inspect_and_verify_reject_non_logic_files() {
        let dir = tempdir().unwrap();
        let txt = dir.path().join("notes.txt");
        fs::write(&txt, b"hello").unwrap();

        let mut state = PatcherState::default();
        state.inspect_file(&txt);
        assert!(state.status_text.contains("not a .logic file"));
        assert_eq!(state.status_kind, StatusKind::InvalidFile);

        state.name = "Rahul".into();
        state.roll = "BT24CS001".into();
        state.verify_file(&txt);
        assert!(state.status_text.contains("not a .logic file"));
    }
}
