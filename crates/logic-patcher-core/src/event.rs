//! Progress and log events for the processing pipeline.
//!
//! Events are emitted during pipeline execution and can be used for
//! progress reporting, logging, or GUI updates.

use crate::identity::StudentIdentity;
use std::path::PathBuf;

/// An event emitted during pipeline execution.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// Pipeline started with `total_files` files to process.
    Started {
        /// Total number of files queued for processing.
        total_files: usize,
    },

    /// Started processing a specific file.
    FileStarted {
        /// File being processed.
        path: PathBuf,
        /// 1-based index of this file within the run.
        index: usize,
        /// Total number of files in the run.
        total: usize,
    },

    /// Successfully patched a file.
    FilePatched {
        /// File that was patched.
        path: PathBuf,
        /// Destination the patched file was written to.
        destination: PathBuf,
        /// Identity written into the file.
        identity: StudentIdentity,
    },

    /// A patched file whose identity-label structure is worth reporting:
    /// more than one (or, under `--first-only`, fewer than all) top-level
    /// identity labels were rewritten, and/or nested `LogicLabelId`s were
    /// left unchanged. Only emitted in those cases.
    IdentityLabels {
        /// File that was patched.
        path: PathBuf,
        /// Top-level identity labels rewritten.
        patched_labels: usize,
        /// Nested identity labels left unchanged.
        nested_labels: usize,
    },

    /// Skipped a file (with reason).
    FileSkipped {
        /// File that was skipped.
        path: PathBuf,
        /// Why the file was skipped.
        reason: String,
    },

    /// Error processing a file.
    FileError {
        /// File that failed to process.
        path: PathBuf,
        /// Human-readable error description.
        error: String,
    },

    /// Progress update.
    Progress {
        /// Files completed so far.
        completed: usize,
        /// Total files in the run.
        total: usize,
    },

    /// Byte-level progress update for a file.
    BytesProgress {
        /// File being read or written.
        path: PathBuf,
        /// Bytes processed so far.
        bytes_read: u64,
        /// Total bytes in the file.
        bytes_total: u64,
    },

    /// Pipeline finished.
    Finished {
        /// Files actually changed.
        changed: usize,
        /// Total files processed.
        total: usize,
    },
}

impl Event {
    /// Convert the event to a human-readable log line.
    pub fn as_log_line(&self) -> String {
        match self {
            Event::Started { total_files } => format!("[..] Processing {} file(s)", total_files),
            Event::FileStarted { path, index, total } => {
                format!("[..] ({}/{}) {}", index, total, path.display())
            }
            Event::FilePatched { path, identity, .. } => {
                format!(
                    "[OK] {} -> {} {}",
                    path.display(),
                    identity.name,
                    identity.roll
                )
            }
            Event::IdentityLabels {
                path,
                patched_labels,
                nested_labels,
            } => format!(
                "[!] {} ({} identity label(s) patched, {} nested left unchanged)",
                path.display(),
                patched_labels,
                nested_labels
            ),
            Event::FileSkipped { path, reason } => format!("[--] {} ({})", path.display(), reason),
            Event::FileError { path, error } => format!("[!!] {} ({})", path.display(), error),
            Event::Progress { completed, total } => {
                format!("[..] Progress: {}/{}", completed, total)
            }
            Event::BytesProgress {
                path,
                bytes_read,
                bytes_total,
            } => {
                if *bytes_total > 0 {
                    let pct = (*bytes_read as f64 / *bytes_total as f64 * 100.0) as u64;
                    format!(
                        "[..] {} {:.1}% ({}/{} bytes)",
                        path.display(),
                        pct,
                        bytes_read,
                        bytes_total
                    )
                } else {
                    format!(
                        "[..] {} ({}/{} bytes)",
                        path.display(),
                        bytes_read,
                        bytes_total
                    )
                }
            }
            Event::Finished { changed, total } => {
                format!("[..] Done. Changed: {}/{}", changed, total)
            }
        }
    }
}
