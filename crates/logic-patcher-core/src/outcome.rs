//! File outcome types for the processing pipeline.
//!
//! Provides a rich, typed model for the result of processing each `.logic` file.
//! This replaces the internal `FileResultKind` with a public API that can be
//! inspected by callers for detailed reporting.

use crate::identity::StudentIdentity;
use std::path::PathBuf;

/// The outcome of processing a single `.logic` file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileOutcome {
    /// File was successfully patched with the new identity.
    Patched {
        /// Source file path.
        source: PathBuf,
        /// Destination file path (may equal source for in-place).
        destination: PathBuf,
        /// The identity written to the file.
        identity: StudentIdentity,
    },

    /// File was deliberately skipped without error.
    Skipped {
        /// Source file path.
        source: PathBuf,
        /// Reason for skipping.
        reason: SkipReason,
    },

    /// File already contained the requested identity; no write performed.
    AlreadyCurrent {
        /// Source file path.
        source: PathBuf,
        /// Destination file path (may equal source for in-place).
        destination: PathBuf,
    },

    /// File processing failed with an error.
    Failed {
        /// Source file path.
        source: PathBuf,
        /// Error message.
        error: String,
    },

    /// File processing was cancelled before it began.
    Cancelled {
        /// Source file path.
        source: PathBuf,
        /// Cancellation reason.
        reason: String,
    },
}

/// Reason a file was skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SkipReason {
    /// No anchor sequence found in the file.
    AnchorNotFound,
    /// File is not a `.logic` file (wrong extension).
    NotALogicFile,
    /// File is inside a `replaced_output` directory (pruned during walk).
    OutputDirPruned,
    /// Symlink encountered and symlink following is disabled.
    SymlinkRejected,
    /// Dry-run mode: no writes performed.
    DryRun,
    /// File already has the requested identity (deprecated; use `AlreadyCurrent`).
    AlreadyCurrent,
    /// Generic skip with custom reason.
    Other(String),
}

impl FileOutcome {
    /// Returns the source path for this outcome.
    pub fn source(&self) -> &PathBuf {
        match self {
            FileOutcome::Patched { source, .. }
            | FileOutcome::Skipped { source, .. }
            | FileOutcome::AlreadyCurrent { source, .. }
            | FileOutcome::Failed { source, .. }
            | FileOutcome::Cancelled { source, .. } => source,
        }
    }

    /// Returns the destination path if available.
    pub fn destination(&self) -> Option<&PathBuf> {
        match self {
            FileOutcome::Patched { destination, .. }
            | FileOutcome::AlreadyCurrent { destination, .. } => Some(destination),
            _ => None,
        }
    }

    /// Returns true if the file was modified (patched).
    pub fn is_changed(&self) -> bool {
        matches!(self, FileOutcome::Patched { .. })
    }

    /// Returns true if the file was skipped for any reason.
    pub fn is_skipped(&self) -> bool {
        matches!(
            self,
            FileOutcome::Skipped { .. } | FileOutcome::AlreadyCurrent { .. }
        )
    }

    /// Returns true if the file errored.
    pub fn is_failed(&self) -> bool {
        matches!(self, FileOutcome::Failed { .. })
    }

    /// Returns true if the file was cancelled.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, FileOutcome::Cancelled { .. })
    }

    /// Returns a human-readable summary line.
    pub fn as_log_line(&self) -> String {
        match self {
            FileOutcome::Patched {
                source, identity, ..
            } => {
                format!(
                    "[OK] {} -> {} {}",
                    source.display(),
                    identity.name,
                    identity.roll
                )
            }
            FileOutcome::Skipped { source, reason } => {
                format!("[--] {} ({})", source.display(), reason)
            }
            FileOutcome::AlreadyCurrent { source, .. } => {
                format!("[==] {} (already current)", source.display())
            }
            FileOutcome::Failed { source, error } => {
                format!("[!!] {} ({})", source.display(), error)
            }
            FileOutcome::Cancelled { source, reason } => {
                format!("[XX] {} ({})", source.display(), reason)
            }
        }
    }
}

impl std::fmt::Display for SkipReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SkipReason::AnchorNotFound => write!(f, "anchor not found"),
            SkipReason::NotALogicFile => write!(f, "not a .logic file"),
            SkipReason::OutputDirPruned => write!(f, "output directory pruned"),
            SkipReason::SymlinkRejected => write!(f, "symlink rejected"),
            SkipReason::DryRun => write!(f, "dry run"),
            SkipReason::AlreadyCurrent => write!(f, "already current"),
            SkipReason::Other(s) => write!(f, "{}", s),
        }
    }
}

impl From<SkipReason> for String {
    fn from(reason: SkipReason) -> Self {
        reason.to_string()
    }
}

impl From<String> for SkipReason {
    fn from(s: String) -> Self {
        SkipReason::Other(s)
    }
}

impl From<&str> for SkipReason {
    fn from(s: &str) -> Self {
        SkipReason::Other(s.to_string())
    }
}

/// Summary statistics aggregated from a collection of outcomes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct OutcomeSummary {
    /// Total files processed.
    pub total: usize,
    /// Files successfully patched.
    pub changed: usize,
    /// Files skipped (including already-current).
    pub skipped: usize,
    /// Files that errored.
    pub errors: usize,
    /// Files cancelled.
    pub cancelled: usize,
}

impl OutcomeSummary {
    /// Create a summary from a slice of outcomes.
    pub fn from_outcomes(outcomes: &[FileOutcome]) -> Self {
        let mut changed = 0;
        let mut skipped = 0;
        let mut errors = 0;
        let mut cancelled = 0;

        for outcome in outcomes {
            match outcome {
                FileOutcome::Patched { .. } => changed += 1,
                FileOutcome::Skipped { .. } | FileOutcome::AlreadyCurrent { .. } => skipped += 1,
                FileOutcome::Failed { .. } => errors += 1,
                FileOutcome::Cancelled { .. } => cancelled += 1,
            }
        }

        Self {
            total: outcomes.len(),
            changed,
            skipped,
            errors,
            cancelled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::StudentIdentity;
    use std::path::PathBuf;

    #[test]
    fn outcome_source_path() {
        let outcome = FileOutcome::Patched {
            source: PathBuf::from("/a/b.logic"),
            destination: PathBuf::from("/out/b.logic"),
            identity: StudentIdentity::new("Test".into(), "123".into()),
        };
        assert_eq!(outcome.source(), &PathBuf::from("/a/b.logic"));
    }

    #[test]
    fn outcome_destination() {
        let outcome = FileOutcome::Patched {
            source: PathBuf::from("/a/b.logic"),
            destination: PathBuf::from("/out/b.logic"),
            identity: StudentIdentity::new("Test".into(), "123".into()),
        };
        assert_eq!(outcome.destination(), Some(&PathBuf::from("/out/b.logic")));

        let skipped = FileOutcome::Skipped {
            source: PathBuf::from("/a/b.logic"),
            reason: SkipReason::AnchorNotFound,
        };
        assert_eq!(skipped.destination(), None);
    }

    #[test]
    fn outcome_predicates() {
        assert!(
            FileOutcome::Patched {
                source: PathBuf::new(),
                destination: PathBuf::new(),
                identity: StudentIdentity::new("a".into(), "b".into()),
            }
            .is_changed()
        );

        assert!(
            FileOutcome::Skipped {
                source: PathBuf::new(),
                reason: SkipReason::AnchorNotFound,
            }
            .is_skipped()
        );

        assert!(
            FileOutcome::AlreadyCurrent {
                source: PathBuf::new(),
                destination: PathBuf::new(),
            }
            .is_skipped()
        );

        assert!(
            FileOutcome::Failed {
                source: PathBuf::new(),
                error: "oops".into(),
            }
            .is_failed()
        );

        assert!(
            FileOutcome::Cancelled {
                source: PathBuf::new(),
                reason: "cancelled".into(),
            }
            .is_cancelled()
        );
    }

    #[test]
    fn summary_from_outcomes() {
        let outcomes = vec![
            FileOutcome::Patched {
                source: PathBuf::new(),
                destination: PathBuf::new(),
                identity: StudentIdentity::new("a".into(), "b".into()),
            },
            FileOutcome::Skipped {
                source: PathBuf::new(),
                reason: SkipReason::AnchorNotFound,
            },
            FileOutcome::AlreadyCurrent {
                source: PathBuf::new(),
                destination: PathBuf::new(),
            },
            FileOutcome::Failed {
                source: PathBuf::new(),
                error: "oops".into(),
            },
            FileOutcome::Cancelled {
                source: PathBuf::new(),
                reason: "cancelled".into(),
            },
        ];

        let summary = OutcomeSummary::from_outcomes(&outcomes);
        assert_eq!(summary.total, 5);
        assert_eq!(summary.changed, 1);
        assert_eq!(summary.skipped, 2);
        assert_eq!(summary.errors, 1);
        assert_eq!(summary.cancelled, 1);
    }

    #[test]
    fn outcome_log_lines_are_pinned_for_every_variant() {
        let source = || PathBuf::from("/a/b.logic");
        assert_eq!(
            FileOutcome::Patched {
                source: source(),
                destination: PathBuf::from("/out/b.logic"),
                identity: StudentIdentity::new("Test".into(), "123".into()),
            }
            .as_log_line(),
            "[OK] /a/b.logic -> Test 123"
        );
        assert_eq!(
            FileOutcome::Skipped {
                source: source(),
                reason: SkipReason::AnchorNotFound,
            }
            .as_log_line(),
            "[--] /a/b.logic (anchor not found)"
        );
        assert_eq!(
            FileOutcome::AlreadyCurrent {
                source: source(),
                destination: PathBuf::from("/out/b.logic"),
            }
            .as_log_line(),
            "[==] /a/b.logic (already current)"
        );
        assert_eq!(
            FileOutcome::Failed {
                source: source(),
                error: "oops".into(),
            }
            .as_log_line(),
            "[!!] /a/b.logic (oops)"
        );
        assert_eq!(
            FileOutcome::Cancelled {
                source: source(),
                reason: "cancelled".into(),
            }
            .as_log_line(),
            "[XX] /a/b.logic (cancelled)"
        );
    }

    #[test]
    fn skip_reason_display() {
        assert_eq!(SkipReason::AnchorNotFound.to_string(), "anchor not found");
        assert_eq!(SkipReason::SymlinkRejected.to_string(), "symlink rejected");
        assert_eq!(SkipReason::Other("custom".into()).to_string(), "custom");
    }
}
