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
    Started { total_files: usize },

    /// Started processing a specific file.
    FileStarted {
        path: PathBuf,
        index: usize,
        total: usize,
    },

    /// Successfully patched a file.
    FilePatched {
        path: PathBuf,
        identity: StudentIdentity,
    },

    /// Skipped a file (with reason).
    FileSkipped { path: PathBuf, reason: String },

    /// Error processing a file.
    FileError { path: PathBuf, error: String },

    /// Progress update.
    Progress { completed: usize, total: usize },

    /// Byte-level progress update for a file.
    BytesProgress {
        path: PathBuf,
        bytes_read: u64,
        bytes_total: u64,
    },

    /// Pipeline finished.
    Finished { changed: usize, total: usize },
}

impl Event {
    /// Convert the event to a human-readable log line.
    pub fn as_log_line(&self) -> String {
        match self {
            Event::Started { total_files } => format!("[..] Processing {} file(s)", total_files),
            Event::FileStarted { path, index, total } => {
                format!("[..] ({}/{}) {}", index, total, path.display())
            }
            Event::FilePatched { path, identity } => {
                format!(
                    "[OK] {} -> {} {}",
                    path.display(),
                    identity.name,
                    identity.roll
                )
            }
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
