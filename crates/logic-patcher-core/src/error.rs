//! Unified error type for the logic-patcher-core crate.
//!
//! Hand-written `Display`/`std::error::Error` implementations (no derive
//! macro): wording is part of the frontend-visible contract, and
//! `source()` chains each wrapper to the error that caused it.

use crate::format::{ParseError, PatchError};
use crate::fsio::FsioError;
use crate::identity::IdentityError;
use crate::naming::NamingError;
use crate::pipeline::PipelineError;
use crate::source::SourceError;
use std::io;

/// Top-level error type for all operations in this crate.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// I/O error from the standard library.
    Io(io::Error),

    /// Error parsing a `.logic` file.
    Parse(ParseError),

    /// Error patching a `.logic` file.
    Patch(PatchError),

    /// Error constructing or validating a student identity.
    Identity(IdentityError),

    /// Error from the source discovery layer.
    Source(SourceError),

    /// Error from the processing pipeline.
    Pipeline(PipelineError),

    /// Error from the naming/collision resolution layer.
    Naming(NamingError),

    /// Error from the fsio layer.
    Fsio(FsioError),

    /// UTF-8 conversion error.
    Utf8(std::str::Utf8Error),

    /// Walkdir error.
    Walkdir(walkdir::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::Parse(e) => write!(f, "parse error: {e}"),
            Error::Patch(e) => write!(f, "patch error: {e}"),
            Error::Identity(e) => write!(f, "identity error: {e}"),
            Error::Source(e) => write!(f, "source error: {e}"),
            Error::Pipeline(e) => write!(f, "pipeline error: {e}"),
            Error::Naming(e) => write!(f, "naming error: {e}"),
            Error::Fsio(e) => write!(f, "fsio error: {e}"),
            Error::Utf8(e) => write!(f, "utf-8 error: {e}"),
            Error::Walkdir(e) => write!(f, "walkdir error: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            Error::Parse(e) => Some(e),
            Error::Patch(e) => Some(e),
            Error::Identity(e) => Some(e),
            Error::Source(e) => Some(e),
            Error::Pipeline(e) => Some(e),
            Error::Naming(e) => Some(e),
            Error::Fsio(e) => Some(e),
            Error::Utf8(e) => Some(e),
            Error::Walkdir(e) => Some(e),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<ParseError> for Error {
    fn from(e: ParseError) -> Self {
        Error::Parse(e)
    }
}

impl From<PatchError> for Error {
    fn from(e: PatchError) -> Self {
        Error::Patch(e)
    }
}

impl From<IdentityError> for Error {
    fn from(e: IdentityError) -> Self {
        Error::Identity(e)
    }
}

impl From<SourceError> for Error {
    fn from(e: SourceError) -> Self {
        Error::Source(e)
    }
}

impl From<PipelineError> for Error {
    fn from(e: PipelineError) -> Self {
        Error::Pipeline(e)
    }
}

impl From<NamingError> for Error {
    fn from(e: NamingError) -> Self {
        Error::Naming(e)
    }
}

impl From<FsioError> for Error {
    fn from(e: FsioError) -> Self {
        Error::Fsio(e)
    }
}

impl From<std::str::Utf8Error> for Error {
    fn from(e: std::str::Utf8Error) -> Self {
        Error::Utf8(e)
    }
}

impl From<walkdir::Error> for Error {
    fn from(e: walkdir::Error) -> Self {
        Error::Walkdir(e)
    }
}

/// Convenience result type using this crate's `Error`.
pub type Result<T> = std::result::Result<T, Error>;
