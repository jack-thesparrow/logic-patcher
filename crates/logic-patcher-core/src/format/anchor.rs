//! Anchor scanning for the student identity field in `.logic` files.
//!
//! The `.logic` format embeds the student identity as a Java `TC_STRING` within
//! a serialized object graph. The string is preceded by a recognizable byte
//! sequence (the "anchor") that marks the class descriptor for the identity field.
//!
//! The anchor consists of:
//! - A 14-byte class-descriptor prefix (see [`ANCHOR_PREFIX`])
//! - **Exactly 6 bytes** of `TC_NULL` (0x70) padding (matches the simulator's output)
//! - The `TC_STRING` tag (0x74) followed by a 2-byte big-endian length and the MUTF-8 payload
//!
//! This module provides functions to locate the anchor and validate the TC_STRING structure.

use crate::format::tags::TC_STRING;
use crate::mutf8::MAX_UTF_LEN;

/// The 14-byte prefix that begins the class descriptor containing the student identity.
///
/// In Java serialization terms the prefix opens with `TC_OBJECT` (`0x73`)
/// and `TC_REFERENCE` (`0x71`) followed by its 4-byte handle
/// (`00 7E 00 1F`); the remaining eight `0xFF` bytes are recorded here
/// verbatim from simulator output. The scanner treats the prefix as an
/// opaque byte pattern — only its exact bytes matter for matching.
pub const ANCHOR_PREFIX: &[u8; 14] = b"sq\0~\0\x1f\xff\xff\xff\xff\xff\xff\xff\xff";

/// Length of the anchor prefix in bytes.
pub const PREFIX_LEN: usize = 14;

/// The **strict 20-byte anchor** matching simulator output:
/// 14-byte prefix + exactly 6 bytes of TC_NULL (0x70) padding.
pub const STRICT_ANCHOR: &[u8; 20] =
    b"sq\0~\0\x1f\xff\xff\xff\xff\xff\xff\xff\xff\x70\x70\x70\x70\x70\x70";

/// Length of the strict anchor in bytes.
pub const STRICT_ANCHOR_LEN: usize = 20;

/// Find the anchor using the **strict 20-byte anchor** (matches simulator output).
///
/// Returns the byte offset of the `TC_STRING` tag (anchor + 20), or `None` if not found.
/// Callers must still validate that the byte at that offset is `TC_STRING`
/// (see `validate_tc_string` / `read_student_identity`).
pub fn find_anchor_strict(data: &[u8]) -> Option<usize> {
    #[cfg(feature = "memchr")]
    {
        memchr::memmem::find(data, STRICT_ANCHOR).map(|anchor_off| anchor_off + STRICT_ANCHOR_LEN)
    }
    #[cfg(not(feature = "memchr"))]
    {
        // `memchr` is optional: fall back to a plain window search with
        // identical semantics (first occurrence of the strict anchor).
        data.windows(STRICT_ANCHOR_LEN)
            .position(|window| window == STRICT_ANCHOR.as_slice())
            .map(|anchor_off| anchor_off + STRICT_ANCHOR_LEN)
    }
}

/// Minimum bytes needed after tag for a valid TC_STRING: 1 tag + 2 length + 0 payload.
pub const MIN_POST_ANCHOR: usize = 3;

/// Validate that `data` has a valid TC_STRING at `tag_off`.
///
/// Returns `(tag_offset, length_bytes, payload_start)` where:
/// - `tag_offset` = `tag_off`
/// - `length_bytes` = the 2-byte big-endian length prefix
/// - `payload_start` = `tag_off + 3`
pub fn validate_tc_string(data: &[u8], tag_off: usize) -> Option<(usize, [u8; 2], usize)> {
    if tag_off + MIN_POST_ANCHOR > data.len() {
        return None;
    }
    if data[tag_off] != TC_STRING {
        return None;
    }
    let len_bytes = [data[tag_off + 1], data[tag_off + 2]];
    Some((tag_off, len_bytes, tag_off + 3))
}

/// Read the MUTF-8 payload length from the 2-byte big-endian prefix.
#[inline]
pub const fn payload_len(len_bytes: [u8; 2]) -> usize {
    u16::from_be_bytes(len_bytes) as usize
}

/// Check that the payload fits in the buffer and does not exceed `MAX_UTF_LEN`.
#[inline]
pub fn check_payload_bounds(data: &[u8], payload_start: usize, payload_len: usize) -> bool {
    payload_len <= MAX_UTF_LEN && payload_start + payload_len <= data.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::tags::{TC_NULL, TC_REFERENCE, TC_STRING};
    use crate::mutf8::encode;
    use crate::test_support::logic_bytes;

    #[test]
    fn strict_anchor_finds_tag_with_standard_padding() {
        let data = logic_bytes("Test Name");
        let anchor = find_anchor_strict(&data).unwrap();
        assert_eq!(anchor, PREFIX_LEN + 6);
        assert_eq!(data[anchor], TC_STRING);
    }

    #[test]
    fn nonstandard_padding_is_rejected_end_to_end() {
        // The strict pattern is a substring search: with >6 padding bytes it
        // still matches (landing on a padding byte), and the caller's tag
        // check rejects it. With <6 padding bytes it does not match at all.
        // Either way, only exactly-6 padding parses.
        for padding in [0usize, 5, 7, 10] {
            let payload = encode("Test");
            let mut data = Vec::new();
            data.extend_from_slice(ANCHOR_PREFIX);
            data.extend(std::iter::repeat_n(TC_NULL, padding));
            data.push(TC_STRING);
            data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
            data.extend_from_slice(&payload);
            assert!(
                crate::format::read_student_identity(&data).is_err(),
                "padding {padding} must not parse"
            );
        }
        let data = logic_bytes("Test");
        assert_eq!(
            crate::format::read_student_identity(&data).unwrap().raw,
            "Test"
        );
    }

    #[test]
    fn strict_anchor_offset_still_needs_tag_validation_by_caller() {
        // find_anchor_strict returns the offset after the 20-byte pattern
        // regardless of the following byte; callers must check TC_STRING
        // (read_student_identity does).
        let payload = encode("Test");
        let mut data = Vec::new();
        data.extend_from_slice(ANCHOR_PREFIX);
        data.extend_from_slice(&[TC_NULL; 6]);
        data.push(TC_REFERENCE); // wrong tag
        data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        data.extend_from_slice(&payload);

        let anchor = find_anchor_strict(&data).unwrap();
        assert_eq!(data[anchor], TC_REFERENCE);
        assert_ne!(data[anchor], TC_STRING);
    }

    #[test]
    fn prefix_constants() {
        assert_eq!(ANCHOR_PREFIX.len(), PREFIX_LEN);
        assert_eq!(STRICT_ANCHOR.len(), STRICT_ANCHOR_LEN);
        assert_eq!(STRICT_ANCHOR_LEN, PREFIX_LEN + 6);
    }
}
