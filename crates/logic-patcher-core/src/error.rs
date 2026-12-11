//! Unified error type for the logic-patcher-core crate.

use crate::format::{ParseError, PatchError};
use crate::fsio::FsioError;
use crate::identity::IdentityError;
use crate::naming::NamingError;
use crate::pipeline::PipelineError;
use crate::source::SourceError;
use std::io;
use thiserror::Error;

/// Top-level error type for all operations in this crate.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// I/O error from the standard library.
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    /// Error parsing a `.logic` file.
    #[error("parse error: {0}")]
    Parse(#[from] ParseError),

    /// Error patching a `.logic` file.
    #[error("patch error: {0}")]
    Patch(#[from] PatchError),

    /// Error constructing or validating a student identity.
    #[error("identity error: {0}")]
    Identity(#[from] IdentityError),

    /// Error from the source discovery layer.
    #[error("source error: {0}")]
    Source(#[from] SourceError),

    /// Error from the processing pipeline.
    #[error("pipeline error: {0}")]
    Pipeline(#[from] PipelineError),

    /// Error from the naming/collision resolution layer.
    #[error("naming error: {0}")]
    Naming(#[from] NamingError),

    /// Error from the fsio layer.
    #[error("fsio error: {0}")]
    Fsio(#[from] FsioError),

    /// UTF-8 conversion error.
    #[error("utf-8 error: {0}")]
    Utf8(#[from] std::str::Utf8Error),

    /// Walkdir error.
    #[error("walkdir error: {0}")]
    Walkdir(#[from] walkdir::Error),
}

/// Convenience result type using this crate's `Error`.
pub type Result<T> = std::result::Result<T, Error>;
