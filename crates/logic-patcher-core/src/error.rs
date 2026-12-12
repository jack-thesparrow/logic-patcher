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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{ParseError, PatchError, SemanticError};
    use crate::identity::IdentityError;
    use crate::mutf8::DecodeError;
    use crate::pipeline::PipelineError;
    use std::error::Error as _;
    use std::path::PathBuf;

    fn io_err() -> io::Error {
        io::Error::other("boom")
    }

    fn walkdir_err() -> walkdir::Error {
        walkdir::WalkDir::new("/nonexistent-logic-patcher-test-dir")
            .into_iter()
            .next()
            .expect("one entry")
            .unwrap_err()
    }

    /// Every error type's Display wording is part of the frontend
    /// contract; pin it here so refactors cannot drift silently.
    #[test]
    fn leaf_error_display_wording_is_pinned() {
        assert_eq!(
            DecodeError::Truncated { at: 3 }.to_string(),
            "truncated sequence at byte 3"
        );
        assert_eq!(
            DecodeError::BadContinuation { at: 1 }.to_string(),
            "bad continuation byte at 1"
        );
        assert_eq!(
            DecodeError::FourByteForm { at: 2, byte: 0xF0 }.to_string(),
            "four-byte form F0 at byte 2 (not valid in modified UTF-8)"
        );
        assert_eq!(
            DecodeError::InvalidCodePoint { at: 4 }.to_string(),
            "invalid code point at byte 4"
        );

        assert_eq!(
            IdentityError::InvalidFormat("raw".into()).to_string(),
            "identity string must contain name and roll separated by space: raw"
        );
        assert_eq!(IdentityError::EmptyName.to_string(), "name cannot be empty");
        assert_eq!(IdentityError::EmptyRoll.to_string(), "roll cannot be empty");
        assert_eq!(
            IdentityError::TooLong.to_string(),
            "encoded length exceeds 65535 bytes"
        );

        assert_eq!(
            ParseError::AnchorNotFound.to_string(),
            "anchor sequence not found in file"
        );
        assert_eq!(
            ParseError::MissingOrInvalidTag.to_string(),
            "anchor found but TC_STRING tag missing or invalid"
        );
        assert_eq!(
            ParseError::PayloadOutOfBounds.to_string(),
            "payload length exceeds file bounds or 65_535 limit"
        );
        assert_eq!(
            ParseError::DecodeError(DecodeError::Truncated { at: 0 }).to_string(),
            "modified UTF-8 decode failed: truncated sequence at byte 0"
        );
        assert_eq!(
            ParseError::InvalidFormat("bad".into()).to_string(),
            "invalid identity format: bad"
        );
        assert_eq!(
            ParseError::Identity(IdentityError::EmptyName).to_string(),
            "invalid identity format: name cannot be empty"
        );

        assert_eq!(
            PatchError::Mismatch.to_string(),
            "payload at tag offset does not match expected string"
        );
        assert_eq!(
            PatchError::TooLong.to_string(),
            "new string exceeds 65_535-byte writeUTF limit"
        );
        assert_eq!(
            PatchError::EncodeError(DecodeError::Truncated { at: 0 }).to_string(),
            "encode failed: truncated sequence at byte 0"
        );
        assert_eq!(
            PatchError::InvalidTagOffset.to_string(),
            "tag offset out of bounds or not TC_STRING"
        );
        assert_eq!(
            PatchError::NoIdentityText.to_string(),
            "identity label has no text to patch"
        );
        assert_eq!(
            PatchError::VerificationFailed.to_string(),
            "patched stream failed verification"
        );

        assert_eq!(
            SemanticError::Truncated(9).to_string(),
            "truncated stream at byte 9"
        );
        assert_eq!(
            SemanticError::Malformed("bad".into()).to_string(),
            "malformed stream: bad"
        );
        assert_eq!(
            SemanticError::UnsupportedToken(0x7B).to_string(),
            "unsupported stream token 0x7B"
        );
        assert_eq!(
            SemanticError::UnsupportedClass("Foo".into()).to_string(),
            "unsupported class in stream: Foo"
        );
        assert_eq!(
            SemanticError::BadReference(0x7E_0001).to_string(),
            "reference to unknown handle 0x007E0001"
        );
        assert_eq!(
            SemanticError::DepthExceeded.to_string(),
            "stream nesting too deep"
        );
        assert_eq!(
            SemanticError::Decode(DecodeError::Truncated { at: 0 }).to_string(),
            "modified UTF-8 decode failed: truncated sequence at byte 0"
        );

        assert_eq!(
            FsioError::AtomicReplace(io_err()).to_string(),
            "atomic replace failed: boom"
        );
        assert_eq!(
            FsioError::TooLarge {
                path: PathBuf::from("/x.log"),
                size: 7,
            }
            .to_string(),
            "file too large: 7 bytes (limit 67108864 bytes): /x.log"
        );
        assert_eq!(
            NamingError::InvalidPath(PathBuf::from("/a/..")).to_string(),
            "invalid source path: /a/.."
        );
        assert_eq!(
            SourceError::FolderNotFound(PathBuf::from("/nope")).to_string(),
            "folder not found: /nope"
        );
        assert_eq!(
            SourceError::NotADirectory(PathBuf::from("/file")).to_string(),
            "not a directory: /file"
        );
        assert_eq!(
            PipelineError::SourceNotUnderRoot(PathBuf::from("/a.logic")).to_string(),
            "source path not under root: /a.logic"
        );
        assert_eq!(
            PipelineError::CancelledByUser.to_string(),
            "in-place modification cancelled by user"
        );
    }

    #[test]
    fn error_sources_chain_to_the_inner_error() {
        assert!(
            ParseError::DecodeError(DecodeError::Truncated { at: 0 })
                .source()
                .is_some()
        );
        assert!(
            ParseError::Identity(IdentityError::EmptyName)
                .source()
                .is_some()
        );
        assert!(ParseError::AnchorNotFound.source().is_none());
        assert!(
            PatchError::EncodeError(DecodeError::Truncated { at: 0 })
                .source()
                .is_some()
        );
        assert!(PatchError::Mismatch.source().is_none());
        assert!(
            SemanticError::Decode(DecodeError::Truncated { at: 0 })
                .source()
                .is_some()
        );
        assert!(SemanticError::DepthExceeded.source().is_none());
        assert!(FsioError::AtomicReplace(io_err()).source().is_some());
        assert!(
            FsioError::TooLarge {
                path: PathBuf::from("/x"),
                size: 1,
            }
            .source()
            .is_none()
        );

        let invalid = vec![0xFF];
        let utf8 = std::str::from_utf8(&invalid).unwrap_err();
        for err in [
            Error::Io(io_err()),
            Error::Parse(ParseError::AnchorNotFound),
            Error::Patch(PatchError::Mismatch),
            Error::Identity(IdentityError::EmptyName),
            Error::Source(SourceError::FolderNotFound(PathBuf::from("/n"))),
            Error::Pipeline(PipelineError::CancelledByUser),
            Error::Naming(NamingError::InvalidPath(PathBuf::from("/n"))),
            Error::Fsio(FsioError::TooLarge {
                path: PathBuf::from("/x"),
                size: 1,
            }),
            Error::Utf8(utf8),
            Error::Walkdir(walkdir_err()),
        ] {
            assert!(err.source().is_some(), "no source for {err}");
        }
    }

    #[test]
    fn crate_error_display_prefixes_each_layer() {
        assert_eq!(Error::Io(io_err()).to_string(), "I/O error: boom");
        assert_eq!(
            Error::Parse(ParseError::AnchorNotFound).to_string(),
            "parse error: anchor sequence not found in file"
        );
        assert_eq!(
            Error::Patch(PatchError::Mismatch).to_string(),
            "patch error: payload at tag offset does not match expected string"
        );
        assert_eq!(
            Error::Identity(IdentityError::EmptyName).to_string(),
            "identity error: name cannot be empty"
        );
        assert_eq!(
            Error::Source(SourceError::FolderNotFound(PathBuf::from("/n"))).to_string(),
            "source error: folder not found: /n"
        );
        assert_eq!(
            Error::Pipeline(PipelineError::CancelledByUser).to_string(),
            "pipeline error: in-place modification cancelled by user"
        );
        assert_eq!(
            Error::Naming(NamingError::InvalidPath(PathBuf::from("/n"))).to_string(),
            "naming error: invalid source path: /n"
        );
        assert!(
            Error::Fsio(FsioError::TooLarge {
                path: PathBuf::from("/x"),
                size: 1,
            })
            .to_string()
            .starts_with("fsio error: file too large:")
        );
    }

    #[test]
    fn from_conversions_wrap_the_right_variant() {
        assert!(matches!(Error::from(io_err()), Error::Io(_)));
        assert!(matches!(
            Error::from(ParseError::AnchorNotFound),
            Error::Parse(_)
        ));
        assert!(matches!(Error::from(PatchError::Mismatch), Error::Patch(_)));
        assert!(matches!(
            Error::from(IdentityError::EmptyName),
            Error::Identity(_)
        ));
        assert!(matches!(
            Error::from(SourceError::FolderNotFound(PathBuf::new())),
            Error::Source(_)
        ));
        assert!(matches!(
            Error::from(PipelineError::CancelledByUser),
            Error::Pipeline(_)
        ));
        assert!(matches!(
            Error::from(NamingError::InvalidPath(PathBuf::new())),
            Error::Naming(_)
        ));
        assert!(matches!(
            Error::from(FsioError::AtomicReplace(io_err())),
            Error::Fsio(_)
        ));
        let invalid = vec![0xFF];
        let utf8 = std::str::from_utf8(&invalid).unwrap_err();
        assert!(matches!(Error::from(utf8), Error::Utf8(_)));
        assert!(matches!(Error::from(walkdir_err()), Error::Walkdir(_)));
        // Leaf-level From conversions used with `?` in the format layer.
        assert!(matches!(
            ParseError::from(DecodeError::Truncated { at: 0 }),
            ParseError::DecodeError(_)
        ));
        assert!(matches!(
            PatchError::from(DecodeError::Truncated { at: 0 }),
            PatchError::EncodeError(_)
        ));
        assert!(matches!(
            SemanticError::from(DecodeError::Truncated { at: 0 }),
            SemanticError::Decode(_)
        ));
    }
}
