//! Typed errors for the CLI binary edge.
//!
//! `main.rs` prints `error: {0}` for every variant and maps variants to
//! exit codes; the `Display` wording here reproduces the exact strings
//! the previous anyhow-based code produced via `{:#}` formatting.
//! No variant flattens a typed core error to a string: the core error
//! is carried and chained via `source()`.

use crate::args::UsageError;
use crate::config::ConfigError;
use logic_patcher_core::AppError;
use logic_patcher_core::identity::IdentityError;
use std::path::PathBuf;

/// A failure at the CLI edge (argument/config/core/interaction).
#[derive(Debug)]
pub enum CliError {
    /// Argument validation failed (exit code 2).
    Usage(UsageError),
    /// Config file could not be read or parsed (exit code 1).
    Config(ConfigError),
    /// Identity failed validation before the patch ran (exit code 1).
    Identity(IdentityError),
    /// The core patch operation failed (exit code 1).
    Patch(AppError),
    /// The core extract operation failed (exit code 1).
    Extract(AppError),
    /// Inspecting a file failed, with the file path as context.
    Inspect {
        /// File that was being inspected.
        path: PathBuf,
        /// Underlying core error.
        source: AppError,
    },
    /// Verifying a file failed (exit code 1).
    Verify(AppError),
    /// Rendering JSON output failed.
    Json(serde_json::Error),
    /// Installing the Ctrl-C interrupt handler failed.
    Interrupt(ctrlc::Error),
    /// Interactive prompt input failed.
    Prompt(PromptError),
}

/// Interactive prompt failures (extract `--interactive`).
#[derive(Debug)]
pub enum PromptError {
    /// Stdin is not a terminal.
    NotTty,
    /// The entered line was empty.
    Empty,
    /// Flushing stdout or reading stdin failed.
    Io {
        /// Operation context ("Failed to flush stdout" / "...read input").
        context: &'static str,
        /// Underlying I/O error.
        source: std::io::Error,
    },
}

impl std::fmt::Display for PromptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PromptError::NotTty => {
                write!(f, "Interactive input required but stdin is not a TTY")
            }
            PromptError::Empty => write!(f, "Input cannot be empty"),
            PromptError::Io { context, source } => write!(f, "{context}: {source}"),
        }
    }
}

impl std::error::Error for PromptError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PromptError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::Usage(e) => write!(f, "{e}"),
            CliError::Config(e) => write!(f, "{e}"),
            CliError::Identity(e) => write!(f, "{e}"),
            CliError::Patch(e) => write!(f, "{e}"),
            CliError::Extract(e) => write!(f, "Extract failed: {e}"),
            CliError::Inspect { path, source } => {
                write!(f, "failed to inspect {}: {}", path.display(), source)
            }
            CliError::Verify(e) => write!(f, "{e}"),
            CliError::Json(e) => write!(f, "{e}"),
            CliError::Interrupt(e) => {
                write!(f, "failed to install interrupt handler: {e}")
            }
            CliError::Prompt(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for CliError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CliError::Usage(e) => Some(e),
            CliError::Config(e) => Some(e),
            CliError::Identity(e) => Some(e),
            CliError::Patch(e) | CliError::Extract(e) | CliError::Verify(e) => Some(e),
            CliError::Inspect { source, .. } => Some(source),
            CliError::Json(e) => Some(e),
            CliError::Interrupt(e) => Some(e),
            CliError::Prompt(e) => Some(e),
        }
    }
}
