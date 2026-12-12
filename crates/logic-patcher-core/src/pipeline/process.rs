//! Per-file processing for the pipeline: patch attempt, writes, backups.
//!
//! Split from `pipeline::mod` (orchestration) so each file has one job;
//! these are `impl Pipeline` blocks in a child module, reached only via
//! `pub(super)` methods.

use super::*;
use crate::format::{
    PatchError, find_identity_labels, patch, patch_semantic, read_student_identity,
};
use crate::fsio::{atomic_write, read_binary};
use crate::outcome::SkipReason;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

/// Outcome of one file’s patch attempt, before any writing.
enum PatchAttempt {
    /// Patched bytes, top-level labels rewritten, nested labels present.
    Patched(Vec<u8>, usize, usize),
    AlreadyCurrent,
    Skip(SkipReason),
    Failed(PatchError),
}

impl Pipeline {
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
                    Err(e) => PatchAttempt::Failed(e),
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
                            Err(e) => PatchAttempt::Failed(e),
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
    pub(super) fn emit(&self, event: Event) {
        if let Some(f) = &self.on_event {
            f(event);
        }
    }

    /// Emit outcome and progress events for a single completed file.
    pub(super) fn emit_outcome_events(
        &self,
        outcome: &FileOutcome,
        completed: usize,
        total: usize,
    ) {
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
    pub(super) fn copy_unchanged(&self, src: &Path, dst: &Path, data: &[u8]) -> Result<()> {
        if self.dry_run || src == dst {
            return Ok(());
        }
        atomic_write(dst, data)?;
        preserve_permissions(src, dst)?;
        Ok(())
    }

    pub(super) fn process_one(&self, src: &Path, dst: &Path) -> FileOutcome {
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
                    error: error.to_string(),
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
}

fn preserve_permissions(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::set_permissions(dst, fs::metadata(src)?.permissions())
}

impl Pipeline {
    /// Create a timestamped backup of a file.
    pub(super) fn create_backup(&self, src: &Path) -> Result<PathBuf> {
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
