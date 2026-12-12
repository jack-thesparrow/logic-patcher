//! In-place patching of the student identity TC_STRING payload.
//!
//! This module provides the core splice operation: given a `.logic` file's bytes,
//! the tag offset of the TC_STRING, the expected old string, and a new string,
//! it produces a new byte vector with the payload replaced and the length prefix updated.

use crate::format::tags::TC_STRING;
use crate::mutf8::{DecodeError, decode, encode_checked};

/// Errors that can occur during patching.
#[derive(Debug)]
#[non_exhaustive]
pub enum PatchError {
    /// The payload at the tag offset does not match the expected old string.
    Mismatch,

    /// The new string exceeds the 65,535-byte writeUTF limit.
    TooLong,

    /// Encoding the new string failed (should not happen if `encode_checked` is used).
    EncodeError(DecodeError),

    /// The tag offset is out of bounds or does not point to a TC_STRING.
    InvalidTagOffset,

    /// Semantic patching only: a selected identity label has no string
    /// payload to rewrite (its `text` field is null).
    NoIdentityText,

    /// Semantic patching only: the patched stream failed re-parse
    /// verification, so it was not returned.
    VerificationFailed,
}

impl std::fmt::Display for PatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PatchError::Mismatch => {
                write!(f, "payload at tag offset does not match expected string")
            }
            PatchError::TooLong => {
                write!(f, "new string exceeds 65_535-byte writeUTF limit")
            }
            PatchError::EncodeError(e) => write!(f, "encode failed: {e}"),
            PatchError::InvalidTagOffset => {
                write!(f, "tag offset out of bounds or not TC_STRING")
            }
            PatchError::NoIdentityText => write!(f, "identity label has no text to patch"),
            PatchError::VerificationFailed => {
                write!(f, "patched stream failed verification")
            }
        }
    }
}

impl std::error::Error for PatchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PatchError::EncodeError(e) => Some(e),
            _ => None,
        }
    }
}

impl From<DecodeError> for PatchError {
    fn from(e: DecodeError) -> Self {
        PatchError::EncodeError(e)
    }
}

/// Patch a `.logic` file's student identity string in place.
///
/// # Arguments
/// * `data` - The original file bytes
/// * `tag_offset` - Byte offset of the TC_STRING tag (from `ParsedStudentIdentity::tag_offset`)
/// * `old_raw` - The expected current string (must match exactly)
/// * `new_raw` - The replacement string
///
/// # Returns
/// A new `Vec<u8>` with the payload replaced and length prefix updated.
///
/// # Errors
/// Returns `PatchError::Mismatch` if `old_raw` doesn't match the current payload.
/// Returns `PatchError::TooLong` if `new_raw` encodes to more than 65,535 bytes.
/// Returns `PatchError::InvalidTagOffset` if the tag offset is invalid.
pub fn patch(
    data: &[u8],
    tag_offset: usize,
    old_raw: &str,
    new_raw: &str,
) -> Result<Vec<u8>, PatchError> {
    if tag_offset + 3 > data.len() || data[tag_offset] != TC_STRING {
        return Err(PatchError::InvalidTagOffset);
    }

    let old_len = u16::from_be_bytes([data[tag_offset + 1], data[tag_offset + 2]]) as usize;
    let payload_start = tag_offset + 3;
    if payload_start + old_len > data.len() {
        return Err(PatchError::InvalidTagOffset);
    }

    let old_payload = &data[payload_start..payload_start + old_len];
    let decoded_old = decode(old_payload).map_err(PatchError::EncodeError)?;
    if decoded_old != old_raw {
        return Err(PatchError::Mismatch);
    }

    let new_payload = encode_checked(new_raw).ok_or(PatchError::TooLong)?;
    let new_len = new_payload.len();
    if new_len > u16::MAX as usize {
        return Err(PatchError::TooLong);
    }

    let mut out = Vec::from(data);
    out[tag_offset + 1] = (new_len >> 8) as u8;
    out[tag_offset + 2] = new_len as u8;
    out.splice(payload_start..payload_start + old_len, new_payload);

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::anchor::ANCHOR_PREFIX;
    use crate::format::tags::{TC_NULL, TC_STRING};
    use crate::mutf8::encode;

    fn make_test_logic(name: &str) -> (Vec<u8>, usize) {
        let payload = encode(name);
        let mut data = Vec::with_capacity(ANCHOR_PREFIX.len() + 6 + 3 + payload.len());
        data.extend_from_slice(ANCHOR_PREFIX);
        data.extend_from_slice(&[TC_NULL; 6]);
        data.push(TC_STRING);
        data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        data.extend_from_slice(&payload);
        let tag_offset = ANCHOR_PREFIX.len() + 6;
        (data, tag_offset)
    }

    #[test]
    fn patch_same_length() {
        let (data, tag_off) = make_test_logic("Old Name");
        let patched = patch(&data, tag_off, "Old Name", "New Name").unwrap();
        let decoded = crate::format::parse::read_student_identity(&patched).unwrap();
        assert_eq!(decoded.raw, "New Name");
    }

    #[test]
    fn patch_longer() {
        let (data, tag_off) = make_test_logic("Jo");
        let patched = patch(&data, tag_off, "Jo", "Bartholomew").unwrap();
        let decoded = crate::format::parse::read_student_identity(&patched).unwrap();
        assert_eq!(decoded.raw, "Bartholomew");
    }

    #[test]
    fn patch_shorter() {
        let (data, tag_off) = make_test_logic("Bartholomew");
        let patched = patch(&data, tag_off, "Bartholomew", "Jo").unwrap();
        let decoded = crate::format::parse::read_student_identity(&patched).unwrap();
        assert_eq!(decoded.raw, "Jo");
    }

    #[test]
    fn patch_mismatch() {
        let (data, tag_off) = make_test_logic("Correct");
        let err = patch(&data, tag_off, "Wrong", "New").unwrap_err();
        assert!(matches!(err, PatchError::Mismatch));
    }

    #[test]
    fn patch_too_long() {
        let (data, tag_off) = make_test_logic("short");
        let long = "a".repeat(70000);
        let err = patch(&data, tag_off, "short", &long).unwrap_err();
        assert!(matches!(err, PatchError::TooLong));
    }

    #[test]
    fn patch_nul() {
        let (data, tag_off) = make_test_logic("A\0B");
        let patched = patch(&data, tag_off, "A\0B", "X\0Y").unwrap();
        let decoded = crate::format::parse::read_student_identity(&patched).unwrap();
        assert_eq!(decoded.raw, "X\0Y");
    }

    #[test]
    fn patch_supplementary() {
        let (data, tag_off) = make_test_logic("A\u{1F600}B");
        let patched = patch(&data, tag_off, "A\u{1F600}B", "C\u{1F601}D").unwrap();
        let decoded = crate::format::parse::read_student_identity(&patched).unwrap();
        assert_eq!(decoded.raw, "C\u{1F601}D");
    }
}
