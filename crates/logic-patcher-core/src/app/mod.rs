//! Application layer — high-level operations for CLI and GUI frontends.
//!
//! This module provides structured, reusable operations that both the CLI
//! and GUI can call. It handles orchestration, validation, and execution
//! while keeping the core business logic in the other modules.
//!
//! Layout (one file per operation, behind this facade):
//! - `patch` — batch patching (`run_patch`, `spawn_patch_job`)
//! - `extract` — bundled-asset extraction + patching
//! - `inspect` — single-file inspect/verify
//! - this module — the shared typed error [`AppError`]
//!
//! The library does no printing and no stdin prompting: interactive
//! confirmation (in-place mode) is a caller-supplied handler on
//! [`PatchConfig`].

mod extract;
mod inspect;
mod patch;

pub use extract::{ExtractConfig, ExtractResult, run_extract, spawn_extract_job};
pub use inspect::{InspectConfig, InspectResult, VerifyConfig, inspect, verify};
pub use patch::{PatchConfig, PatchOptions, PatchResult, PatchSource, run_patch, spawn_patch_job};

use std::path::PathBuf;

/// Errors that can occur in the application layer.
///
/// Typed throughout: variants carry the underlying layer error (via
/// `source()`) and, where relevant, the path being operated on. Display
/// wording is preserved from the pre-refactor messages.
#[derive(Debug)]
pub enum AppError {
    /// Identity validation failed.
    Validation(crate::error::Error),
    /// The processing pipeline failed.
    Pipeline(crate::error::Error),
    /// An I/O operation failed.
    Io(std::io::Error),
    /// Reading the file for inspect/verify failed.
    Read {
        /// File that could not be read.
        path: PathBuf,
        /// Underlying error from the fsio layer.
        source: Box<crate::error::Error>,
    },
    /// The file could not be parsed.
    Parse(crate::format::ParseError),
    /// No bundled assets were found to extract.
    NoAssets,
    /// The identity stored in a file differs from the expected one.
    Mismatch {
        /// File whose identity mismatched.
        path: PathBuf,
        /// Identity expected by the caller.
        expected: String,
        /// Identity actually found in the file.
        actual: String,
    },
    /// The file does not match the expected `.logic` format
    /// (not a lowercase-`.logic` path).
    InvalidFormat {
        /// Offending path.
        path: PathBuf,
    },
    /// Extraction target already has contents and `force` was not requested.
    OutputNotEmpty(PathBuf),
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppError::Validation(e) => write!(f, "validation error: {e}"),
            AppError::Pipeline(e) => write!(f, "pipeline error: {e}"),
            AppError::Io(e) => write!(f, "I/O error: {e}"),
            AppError::Read { source, .. } => write!(f, "I/O error: {source}"),
            AppError::Parse(e) => write!(f, "parse error: {e}"),
            AppError::NoAssets => write!(f, "no assets found to extract"),
            AppError::Mismatch {
                path,
                expected,
                actual,
            } => write!(
                f,
                "identity mismatch in {}: expected {:?}, found {:?}",
                path.display(),
                expected,
                actual
            ),
            AppError::InvalidFormat { path } => write!(
                f,
                "invalid format: expected a file with the exact lowercase .logic extension: {}",
                path.display()
            ),
            AppError::OutputNotEmpty(path) => write!(
                f,
                "output directory is not empty (pass --force to replace it): {}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for AppError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AppError::Validation(e) | AppError::Pipeline(e) => Some(e),
            AppError::Io(e) => Some(e),
            AppError::Read { source, .. } => Some(source.as_ref()),
            AppError::Parse(e) => Some(e),
            _ => None,
        }
    }
}

/// Map a crate-level error to the pipeline variant.
///
/// This preserves the historical message shape (`pipeline error: ...`)
/// for failures that originate before the pipeline runs (e.g. identity
/// validation), which frontends and tests already match on.
impl From<crate::error::Error> for AppError {
    fn from(e: crate::error::Error) -> Self {
        AppError::Pipeline(e)
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::Io(e)
    }
}
