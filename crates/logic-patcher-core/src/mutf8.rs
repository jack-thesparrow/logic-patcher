//! Java Modified UTF-8 (MUTF-8) codec.
//!
//! This module implements the modified UTF-8 encoding used by Java's
//! `DataOutputStream.writeUTF` / `DataInputStream.readUTF` and the
//! `TC_STRING` type in Java Object Serialization.
//!
//! Key differences from standard UTF-8:
//! - `U+0000` (NUL) is encoded as two bytes: `0xC0 0x80` (never `0x00`)
//! - Supplementary characters (`U+10000`..`U+10FFFF`) are encoded as
//!   a UTF-16 surrogate pair (6 bytes total), not as a 4-byte UTF-8 sequence
//!
//! # Examples
//!
//! ```
//! use logic_patcher_core::mutf8::{encode, decode, byte_len};
//!
//! // ASCII is unchanged
//! assert_eq!(encode("hello"), b"hello");
//!
//! // NUL becomes two bytes
//! assert_eq!(encode("a\0b"), b"a\xC0\x80b");
//!
//! // Supplementary characters use surrogate pairs (6 bytes each)
//! let encoded = encode("😀");
//! assert_eq!(encoded.len(), 6);
//!
//! // Round-trip
//! let original = "José \0 😀";
//! let bytes = encode(original);
//! assert_eq!(decode(&bytes).unwrap(), original);
//! ```
//!
//! # Specification Compliance
//!
//! The decoder mirrors the JDK's `DataInputStream.readUTF` strictness:
//! - Rejects 4-byte UTF-8 forms (`0xF0`..`0xFF` lead bytes)
//! - Rejects truncated sequences
//! - Rejects malformed continuation bytes
//! - Rejects unpaired surrogates

/// Maximum byte length of a `writeUTF` payload (65,535).
pub const MAX_UTF_LEN: usize = u16::MAX as usize;

/// Compute the MUTF-8 byte length of a string without allocating.
///
/// Returns `None` if the encoded length would exceed [`MAX_UTF_LEN`],
/// mirroring `UTFDataFormatException` in the JDK.
#[must_use]
pub fn byte_len(s: &str) -> Option<usize> {
    let mut len = 0usize;
    for ch in s.chars() {
        len += match ch {
            '\0' => 2,
            c if c < '\u{80}' => 1,
            c if c < '\u{800}' => 2,
            c if c < '\u{10000}' => 3,
            _ => 6, // surrogate pair
        };
        if len > MAX_UTF_LEN {
            return None;
        }
    }
    Some(len)
}

/// Encode a string as MUTF-8.
///
/// # Panics
///
/// Panics if the encoded length exceeds [`MAX_UTF_LEN`]. Use [`encode_checked`]
/// for a non-panicking variant.
#[must_use]
pub fn encode(s: &str) -> Vec<u8> {
    encode_checked(s).expect("string exceeds 65_535-byte writeUTF limit")
}

/// Encode a string as MUTF-8, returning `None` if too long.
#[must_use]
pub fn encode_checked(s: &str) -> Option<Vec<u8>> {
    let len = byte_len(s)?;
    let mut out = Vec::with_capacity(len);
    for ch in s.chars() {
        let cp = ch as u32;
        match cp {
            0 => out.extend_from_slice(&[0xC0, 0x80]),
            cp if cp < 0x80 => out.push(cp as u8),
            cp if cp < 0x800 => {
                out.push(0xC0 | (cp >> 6) as u8);
                out.push(0x80 | (cp & 0x3F) as u8);
            }
            cp if cp < 0x10000 => {
                out.push(0xE0 | (cp >> 12) as u8);
                out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
                out.push(0x80 | (cp & 0x3F) as u8);
            }
            _ => {
                // Supplementary: encode as UTF-16 surrogate pair (CESU-8)
                let v = cp - 0x1_0000;
                let hi = 0xD800 + (v >> 10) as u16;
                let lo = 0xDC00 + (v & 0x3FF) as u16;
                push_three(&mut out, hi as u32);
                push_three(&mut out, lo as u32);
            }
        }
    }
    Some(out)
}

/// Encode a string as MUTF-8 without the 65,535-byte `writeUTF` limit.
///
/// This is for `TC_LONGSTRING` tokens, whose 8-byte length prefix has no
/// such cap. Callers that emit `TC_STRING` must check [`byte_len`] first
/// (see `encode_checked`).
#[must_use]
pub fn encode_unbounded(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for ch in s.chars() {
        let cp = ch as u32;
        match cp {
            0 => out.extend_from_slice(&[0xC0, 0x80]),
            cp if cp < 0x80 => out.push(cp as u8),
            cp if cp < 0x800 => {
                out.push(0xC0 | (cp >> 6) as u8);
                out.push(0x80 | (cp & 0x3F) as u8);
            }
            cp if cp < 0x10000 => {
                out.push(0xE0 | (cp >> 12) as u8);
                out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
                out.push(0x80 | (cp & 0x3F) as u8);
            }
            _ => {
                let v = cp - 0x1_0000;
                let hi = 0xD800 + (v >> 10) as u16;
                let lo = 0xDC00 + (v & 0x3FF) as u16;
                push_three(&mut out, hi as u32);
                push_three(&mut out, lo as u32);
            }
        }
    }
    out
}

fn push_three(out: &mut Vec<u8>, cp: u32) {
    out.push(0xE0 | (cp >> 12) as u8);
    out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
    out.push(0x80 | (cp & 0x3F) as u8);
}

/// Decode a MUTF-8 byte sequence to a Rust `String`.
///
/// This mirrors the JDK's `DataInputStream.readUTF` behavior:
/// - Accepts standard 1/2/3-byte UTF-8 sequences
/// - Accepts `0xC0 0x80` for NUL
/// - Accepts surrogate pairs (CESU-8) for supplementary characters
/// - Rejects 4-byte forms (`0xF0`..`0xFF`)
/// - Rejects truncated/malformed sequences
/// - Rejects unpaired surrogates
pub fn decode(bytes: &[u8]) -> Result<String, DecodeError> {
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;

    while i < bytes.len() {
        let b0 = bytes[i];
        match b0 >> 4 {
            // 1-byte (ASCII)
            0..=7 => {
                out.push(b0 as char);
                i += 1;
            }
            // 2-byte
            12 | 13 => {
                if i + 1 >= bytes.len() {
                    return Err(DecodeError::Truncated { at: i });
                }
                let b1 = bytes[i + 1];
                if b1 & 0xC0 != 0x80 {
                    return Err(DecodeError::BadContinuation { at: i });
                }
                let cp = ((b0 as u32 & 0x1F) << 6) | (b1 as u32 & 0x3F);
                out.push(char::from_u32(cp).ok_or(DecodeError::InvalidCodePoint { at: i })?);
                i += 2;
            }
            // 3-byte (or surrogate pair)
            14 => {
                if i + 2 >= bytes.len() {
                    return Err(DecodeError::Truncated { at: i });
                }
                let b1 = bytes[i + 1];
                let b2 = bytes[i + 2];
                if b1 & 0xC0 != 0x80 || b2 & 0xC0 != 0x80 {
                    return Err(DecodeError::BadContinuation { at: i });
                }
                let cp =
                    ((b0 as u32 & 0x0F) << 12) | ((b1 as u32 & 0x3F) << 6) | (b2 as u32 & 0x3F);

                // High surrogate - check for low surrogate following
                if (0xD800..=0xDBFF).contains(&cp) {
                    if i + 5 < bytes.len() && bytes[i + 3] == 0xED && bytes[i + 4] & 0xF0 == 0xB0 {
                        let b3 = bytes[i + 4];
                        let b4 = bytes[i + 5];
                        if b4 & 0xC0 == 0x80 {
                            let lo = ((b3 as u32 & 0x0F) << 6) | (b4 as u32 & 0x3F);
                            let combined = 0x1_0000 + ((cp - 0xD800) << 10) + lo;
                            out.push(
                                char::from_u32(combined)
                                    .ok_or(DecodeError::InvalidCodePoint { at: i })?,
                            );
                            i += 6;
                            continue;
                        }
                    }
                    return Err(DecodeError::InvalidCodePoint { at: i });
                }

                // Lone low surrogate
                if (0xDC00..=0xDFFF).contains(&cp) {
                    return Err(DecodeError::InvalidCodePoint { at: i });
                }

                out.push(char::from_u32(cp).ok_or(DecodeError::InvalidCodePoint { at: i })?);
                i += 3;
            }
            // 4-byte forms don't exist in MUTF-8
            _ => return Err(DecodeError::FourByteForm { at: i, byte: b0 }),
        }
    }
    Ok(out)
}

/// Errors that can occur during MUTF-8 decoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DecodeError {
    /// The byte sequence ended in the middle of a multi-byte character.
    Truncated {
        /// Byte offset where the sequence was cut short.
        at: usize,
    },

    /// A continuation byte was missing or had the wrong format.
    BadContinuation {
        /// Byte offset of the malformed continuation byte.
        at: usize,
    },

    /// A 4-byte UTF-8 lead byte (0xF0–0xFF) was encountered.
    /// These are not valid in modified UTF-8.
    FourByteForm {
        /// Byte offset of the invalid lead byte.
        at: usize,
        /// The offending lead byte.
        byte: u8,
    },

    /// The decoded code point is not a valid Unicode scalar value
    /// (e.g., an unpaired surrogate).
    InvalidCodePoint {
        /// Byte offset where decoding failed.
        at: usize,
    },
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Truncated { at } => write!(f, "truncated sequence at byte {at}"),
            DecodeError::BadContinuation { at } => write!(f, "bad continuation byte at {at}"),
            DecodeError::FourByteForm { at, byte } => write!(
                f,
                "four-byte form {byte:02X} at byte {at} (not valid in modified UTF-8)"
            ),
            DecodeError::InvalidCodePoint { at } => {
                write!(f, "invalid code point at byte {at}")
            }
        }
    }
}

impl std::error::Error for DecodeError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_roundtrip() {
        assert_eq!(encode("Rahul Tudu BT24CS001"), b"Rahul Tudu BT24CS001");
        assert_eq!(decode(b"hello").unwrap(), "hello");
    }

    #[test]
    fn nul_encoding() {
        assert_eq!(encode("A\0B"), b"A\xC0\x80B");
        assert_eq!(byte_len("A\0B"), Some(4));
    }

    #[test]
    fn supplementary_encoding() {
        let encoded = encode("A\u{1F600}B");
        assert_eq!(encoded.len(), 8); // 1 + 6 + 1
        assert_eq!(decode(&encoded).unwrap(), "A\u{1F600}B");
    }

    #[test]
    fn decoder_rejects_four_byte_forms() {
        // 😀 in standard UTF-8 (4 bytes) - invalid in MUTF-8
        assert!(matches!(
            decode(b"\xF0\x9F\x98\x80"),
            Err(DecodeError::FourByteForm { .. })
        ));
    }

    #[test]
    fn round_trip() {
        for s in [
            "",
            "ascii",
            "José",
            "李雷",
            "A\0B",
            "A\u{1F600}B",
            "hello\u{0}world\u{1F600}",
        ] {
            let bytes = encode(s);
            assert_eq!(decode(&bytes).unwrap(), s, "round-trip failed for: {:?}", s);
        }
    }

    #[test]
    fn byte_len_matches_encode() {
        for s in ["", "a", "hello", "José", "A\0B", "😀", "a\u{1F600}b"] {
            assert_eq!(byte_len(s), encode_checked(s).map(|v| v.len()));
        }
    }
}
