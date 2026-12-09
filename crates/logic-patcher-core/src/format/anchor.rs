//! Anchor scanning for the student identity field in `.logic` files.
//!
//! The `.logic` format embeds the student identity as a Java `TC_STRING` within
//! a serialized object graph. The string is preceded by a recognizable byte
//! sequence (the "anchor") that marks the class descriptor for the identity field.
//!
//! The anchor consists of:
//! - A 14-byte prefix: class descriptor header + serialVersionUID (8 bytes of 0xFF) + field count (0x001F)
//! - **Exactly 6 bytes** of `TC_NULL` (0x70) padding (matches Python reference implementation)
//! - The `TC_STRING` tag (0x74) followed by a 2-byte big-endian length and the MUTF-8 payload
//!
//! This module provides functions to locate the anchor and validate the TC_STRING structure.

use crate::format::tags::{TC_NULL, TC_STRING};
use crate::mutf8::MAX_UTF_LEN;

/// The 14-byte prefix that begins the class descriptor containing the student identity.
///
/// Byte breakdown:
/// ```text
/// 73 71 00 7E 00 1F FF FF FF FF FF FF FF FF
/// |  |  |  |  |  |  |  |  |  |  |  |  |  |
/// |  |  |  |  |  |  +-- 8 bytes of 0xFF (serialVersionUID = -1)
/// |  |  |  |  +-------- field count (0x001F = 31)
/// |  |  |  +----------- classDesc info (TC_ENUM = 0x7E)
/// |  |  +-------------- TC_CLASSDESC (0x72) ... actually 0x73 0x71 = TC_OBJECT + TC_REFERENCE
/// ```
pub const ANCHOR_PREFIX: &[u8; 14] = b"sq\0~\0\x1f\xff\xff\xff\xff\xff\xff\xff\xff";

/// Length of the anchor prefix in bytes.
pub const PREFIX_LEN: usize = 14;

/// The **strict 20-byte anchor** matching Python's reference implementation:
/// 14-byte prefix + exactly 6 bytes of TC_NULL (0x70) padding.
pub const STRICT_ANCHOR: &[u8; 20] =
    b"sq\0~\0\x1f\xff\xff\xff\xff\xff\xff\xff\xff\x70\x70\x70\x70\x70\x70";

/// Length of the strict anchor in bytes.
pub const STRICT_ANCHOR_LEN: usize = 20;

/// Maximum padding bytes (0x70) to scan before giving up (flexible scanner).
const MAX_PADDING_SCAN: usize = 64;

/// Find the anchor prefix using SIMD-accelerated `memchr`.
///
/// Returns the byte offset of the prefix, or `None` if not found.
pub fn find_prefix(data: &[u8]) -> Option<usize> {
    memchr::memmem::find(data, ANCHOR_PREFIX)
}

/// Find the anchor using the **strict 20-byte anchor** (matches Python behavior).
///
/// Returns the byte offset of the `TC_STRING` tag (anchor + 20), or `None` if not found.
pub fn find_anchor_strict(data: &[u8]) -> Option<usize> {
    memchr::memmem::find(data, STRICT_ANCHOR).map(|anchor_off| anchor_off + STRICT_ANCHOR_LEN)
}

/// Find the anchor position (prefix + padding) that is immediately followed by `TC_STRING`.
///
/// Scans for the prefix, then skips `TC_NULL` (0x70) padding bytes to find the tag.
/// Returns the byte offset of the `TC_STRING` tag, or `None` if no valid anchor is found.
///
/// This is the **flexible** scanner that accepts variable padding (0-64 bytes).
/// Use `find_anchor_strict` for Python-compatible behavior.
pub fn find_anchor(data: &[u8]) -> Option<usize> {
    let mut search_start = 0;
    while let Some(prefix_off) = find_prefix(&data[search_start..]) {
        let absolute_prefix = search_start + prefix_off;
        let mut pos = absolute_prefix + PREFIX_LEN;

        // Skip 0x70 padding bytes
        while pos < data.len()
            && data[pos] == TC_NULL
            && pos < absolute_prefix + PREFIX_LEN + MAX_PADDING_SCAN
        {
            pos += 1;
        }

        // Check if next byte is TC_STRING
        if pos + MIN_POST_ANCHOR <= data.len() && data[pos] == TC_STRING {
            return Some(pos);
        }

        search_start = absolute_prefix + 1;
    }
    None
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

    fn make_logic(name: &str) -> Vec<u8> {
        let payload = encode(name);
        let mut data = Vec::with_capacity(PREFIX_LEN + 6 + 3 + payload.len());
        data.extend_from_slice(ANCHOR_PREFIX);
        data.extend_from_slice(&[TC_NULL; 6]);
        data.push(TC_STRING);
        data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        data.extend_from_slice(&payload);
        data
    }

    #[test]
    fn find_anchor_with_standard_padding() {
        let data = make_logic("Test Name");
        let anchor = find_anchor(&data).unwrap();
        assert_eq!(data[anchor], TC_STRING);
    }

    #[test]
    fn find_anchor_with_variable_padding() {
        let payload = encode("Test");
        let mut data = Vec::new();
        data.extend_from_slice(ANCHOR_PREFIX);
        data.extend_from_slice(&[TC_NULL; 10]);
        data.push(TC_STRING);
        data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        data.extend_from_slice(&payload);

        let anchor = find_anchor(&data).unwrap();
        assert_eq!(data[anchor], TC_STRING);
    }

    #[test]
    fn find_anchor_no_padding() {
        let payload = encode("Test");
        let mut data = Vec::new();
        data.extend_from_slice(ANCHOR_PREFIX);
        data.push(TC_STRING);
        data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        data.extend_from_slice(&payload);

        let anchor = find_anchor(&data).unwrap();
        assert_eq!(data[anchor], TC_STRING);
    }

    #[test]
    fn find_anchor_rejects_wrong_tag() {
        let payload = encode("Test");
        let mut data = Vec::new();
        data.extend_from_slice(ANCHOR_PREFIX);
        data.extend_from_slice(&[TC_NULL; 6]);
        data.push(TC_REFERENCE); // wrong tag
        data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        data.extend_from_slice(&payload);

        assert!(find_anchor(&data).is_none());
    }

    #[test]
    fn prefix_constants() {
        assert_eq!(ANCHOR_PREFIX.len(), PREFIX_LEN);
    }
}
