//! Student identity extraction from `.logic` files.
//!
//! This module locates the anchor, parses the `TC_STRING` payload, and returns
//! the decoded student identity string along with the byte offsets needed for patching.

use crate::format::anchor::{check_payload_bounds, find_anchor_strict, payload_len};
use crate::format::tags::TC_STRING;
use crate::mutf8::{DecodeError, decode};

/// Result of reading the student identity field from a `.logic` file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParsedStudentIdentity {
    /// The decoded name + roll string (e.g., "Rahul Tudu BT24CS001").
    pub raw: String,
    /// Byte offset of the `TC_STRING` tag (0x74) in the original file.
    pub tag_offset: usize,
    /// Byte offset of the payload start (after the 2-byte length prefix).
    pub payload_start: usize,
    /// Length of the MUTF-8 payload in bytes.
    pub payload_len: usize,
}

/// Read the student identity from a `.logic` file's bytes.
///
/// Returns `Ok(ParsedStudentIdentity)` if the anchor and a valid TC_STRING are found
/// and the payload decodes as valid modified UTF-8.
///
/// Returns `Err(ParseError)` otherwise (anchor missing, wrong tag, truncation,
/// bad length, decode failure).
pub fn read_student_identity(data: &[u8]) -> Result<ParsedStudentIdentity, ParseError> {
    let tag_off = find_anchor_strict(data).ok_or(ParseError::AnchorNotFound)?;

    // The strict anchor ends right before the tag byte; it must be TC_STRING.
    if data.get(tag_off) != Some(&TC_STRING) || tag_off + 3 > data.len() {
        return Err(ParseError::MissingOrInvalidTag);
    }

    let len_bytes = [data[tag_off + 1], data[tag_off + 2]];
    let p_len = payload_len(len_bytes);
    let payload_start = tag_off + 3;

    if !check_payload_bounds(data, payload_start, p_len) {
        return Err(ParseError::PayloadOutOfBounds);
    }

    let payload = &data[payload_start..payload_start + p_len];
    let raw = decode(payload).map_err(ParseError::DecodeError)?;

    Ok(ParsedStudentIdentity {
        raw,
        tag_offset: tag_off,
        payload_start,
        payload_len: p_len,
    })
}

/// Errors that can occur while parsing the student identity.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParseError {
    /// The anchor sequence was not found in the file.
    AnchorNotFound,

    /// Anchor found but TC_STRING tag missing or invalid.
    MissingOrInvalidTag,

    /// Payload length exceeds file bounds or the 65,535 limit.
    PayloadOutOfBounds,

    /// Modified UTF-8 decode failed.
    DecodeError(DecodeError),

    /// The decoded string doesn't match the expected "name roll" format.
    InvalidFormat(String),

    /// The decoded string failed identity validation (see
    /// `crate::identity::IdentityError`); kept typed rather than flattened
    /// to a message.
    Identity(crate::identity::IdentityError),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::AnchorNotFound => write!(f, "anchor sequence not found in file"),
            ParseError::MissingOrInvalidTag => {
                write!(f, "anchor found but TC_STRING tag missing or invalid")
            }
            ParseError::PayloadOutOfBounds => {
                write!(f, "payload length exceeds file bounds or 65_535 limit")
            }
            ParseError::DecodeError(e) => write!(f, "modified UTF-8 decode failed: {e}"),
            ParseError::InvalidFormat(s) => write!(f, "invalid identity format: {s}"),
            ParseError::Identity(e) => write!(f, "invalid identity format: {e}"),
        }
    }
}

impl std::error::Error for ParseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ParseError::DecodeError(e) => Some(e),
            ParseError::Identity(e) => Some(e),
            _ => None,
        }
    }
}

impl From<DecodeError> for ParseError {
    fn from(e: DecodeError) -> Self {
        ParseError::DecodeError(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::anchor::ANCHOR_PREFIX;
    use crate::format::tags::{TC_NULL, TC_STRING};
    use crate::mutf8::encode;
    use crate::test_support::logic_bytes;

    #[test]
    fn reads_valid_student_string() {
        let data = logic_bytes("Rahul Tudu BT24CS001");
        let result = read_student_identity(&data).unwrap();
        assert_eq!(result.raw, "Rahul Tudu BT24CS001");
        assert_eq!(result.tag_offset, ANCHOR_PREFIX.len() + 6);
        assert_eq!(result.payload_start, ANCHOR_PREFIX.len() + 6 + 3);
    }

    #[test]
    fn returns_error_when_anchor_missing() {
        let data = b"no anchor here";
        assert!(matches!(
            read_student_identity(data),
            Err(ParseError::AnchorNotFound)
        ));
    }

    #[test]
    fn returns_error_when_tag_wrong() {
        let mut data = Vec::new();
        data.extend_from_slice(ANCHOR_PREFIX);
        data.extend_from_slice(&[TC_NULL; 6]);
        data.push(0x75); // wrong tag
        assert!(matches!(
            read_student_identity(&data),
            Err(ParseError::MissingOrInvalidTag)
        ));
    }

    #[test]
    fn rejects_wrong_tag_even_when_buffer_is_long() {
        // Regression: the strict anchor must not accept a non-TC_STRING tag
        // just because enough bytes follow it.
        let payload = encode("Evil Name 123");
        let mut data = Vec::new();
        data.extend_from_slice(ANCHOR_PREFIX);
        data.extend_from_slice(&[TC_NULL; 6]);
        data.push(0x75); // not TC_STRING
        data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        data.extend_from_slice(&payload);
        assert!(matches!(
            read_student_identity(&data),
            Err(ParseError::MissingOrInvalidTag)
        ));
    }

    #[test]
    fn mutated_inputs_never_panic() {
        // Deterministic xorshift fuzz: random mutations of a valid file must
        // produce Ok or Err, never a panic or out-of-bounds slice.
        let base = logic_bytes("Rahul Tudu BT24CS001");
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..5_000 {
            let mut data = base.clone();
            let edits = (next() % 4) as usize + 1;
            for _ in 0..edits {
                let idx = (next() as usize) % data.len();
                data[idx] = next() as u8;
            }
            let cut = (next() as usize) % (data.len() + 1);
            data.truncate(cut);
            let _ = read_student_identity(&data);
        }
    }

    #[test]
    fn returns_error_when_truncated() {
        let mut data = Vec::new();
        data.extend_from_slice(ANCHOR_PREFIX);
        data.extend_from_slice(&[TC_NULL; 6]);
        data.push(TC_STRING);
        data.push(0x00); // only one length byte
        assert!(matches!(
            read_student_identity(&data),
            Err(ParseError::MissingOrInvalidTag)
        ));
    }

    #[test]
    fn returns_error_when_payload_too_long() {
        let mut data = Vec::new();
        data.extend_from_slice(ANCHOR_PREFIX);
        data.extend_from_slice(&[TC_NULL; 6]);
        data.push(TC_STRING);
        data.extend_from_slice(&[0xFF, 0xFF]); // length = 65535
        data.extend_from_slice(&[0x00; 10]); // only 10 bytes of payload
        assert!(matches!(
            read_student_identity(&data),
            Err(ParseError::PayloadOutOfBounds)
        ));
    }

    #[test]
    fn rejects_four_byte_utf8_in_payload() {
        let mut data = Vec::new();
        data.extend_from_slice(ANCHOR_PREFIX);
        data.extend_from_slice(&[TC_NULL; 6]);
        data.push(TC_STRING);
        // 4-byte UTF-8 for 😀 (invalid in MUTF-8)
        let bad = b"\xF0\x9F\x98\x80";
        data.extend_from_slice(&(bad.len() as u16).to_be_bytes());
        data.extend_from_slice(bad);
        assert!(matches!(
            read_student_identity(&data),
            Err(ParseError::DecodeError(_))
        ));
    }

    #[test]
    fn handles_nul_in_name() {
        let data = logic_bytes("A\0B");
        let result = read_student_identity(&data).unwrap();
        assert_eq!(result.raw, "A\0B");
    }

    #[test]
    fn handles_supplementary_chars() {
        let data = logic_bytes("A\u{1F600}B");
        let result = read_student_identity(&data).unwrap();
        assert_eq!(result.raw, "A\u{1F600}B");
    }
}
