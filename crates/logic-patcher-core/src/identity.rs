//! Typed student identity representation.
//!
//! The raw string from the `.logic` file has the format "name roll" (space-separated).
//! This module provides a typed `StudentIdentity` struct with validation.

use crate::format::{ParseError, ParsedStudentIdentity as ParsedIdentity, read_student_identity};
use crate::mutf8::encode_checked;
use std::fmt;

/// A parsed and validated student identity.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct StudentIdentity {
    /// The student's name (e.g., "Rahul Tudu").
    pub name: String,
    /// The student's roll number (e.g., "BT24CS001").
    pub roll: String,
}

impl StudentIdentity {
    /// Create a new identity from name and roll parts.
    pub fn new(name: String, roll: String) -> Self {
        Self {
            name: name.trim().to_owned(),
            roll: roll.trim().to_owned(),
        }
    }

    /// Parse a `StudentIdentity` from a `ParsedStudentIdentity`.
    ///
    /// The raw string must contain exactly one space separating name and roll.
    pub fn from_parsed(parsed: &ParsedIdentity) -> Result<Self, IdentityError> {
        let raw = &parsed.raw;
        let Some((name, roll)) = raw.rsplit_once(' ') else {
            return Err(IdentityError::InvalidFormat(raw.clone()));
        };
        Ok(Self {
            name: name.to_string(),
            roll: roll.to_string(),
        })
    }

    /// Get the MUTF-8 encoded length of the identity string.
    ///
    /// Returns `None` if the encoded length would exceed 65,535 bytes.
    pub fn encoded_len(&self) -> Option<usize> {
        encode_checked(&self.to_string()).map(|v| v.len())
    }

    /// Validate the identity.
    ///
    /// Checks that both name and roll are non-empty and the encoded length
    /// does not exceed the writeUTF limit.
    pub fn validate(&self) -> Result<(), IdentityError> {
        if self.name.is_empty() {
            return Err(IdentityError::EmptyName);
        }
        if self.roll.is_empty() {
            return Err(IdentityError::EmptyRoll);
        }
        if self.encoded_len().is_none() {
            return Err(IdentityError::TooLong);
        }
        Ok(())
    }
}

impl fmt::Display for StudentIdentity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} {}", self.name, self.roll)
    }
}

/// Errors that can occur when working with student identities.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum IdentityError {
    /// The raw string must contain exactly one space separating name and roll.
    #[error("identity string must contain name and roll separated by space: {0}")]
    InvalidFormat(String),

    /// The name component cannot be empty.
    #[error("name cannot be empty")]
    EmptyName,

    /// The roll component cannot be empty.
    #[error("roll cannot be empty")]
    EmptyRoll,

    /// The encoded length exceeds the 65,535-byte writeUTF limit.
    #[error("encoded length exceeds 65535 bytes")]
    TooLong,
}

/// Extract a `StudentIdentity` directly from file bytes.
///
/// Convenience function that combines `read_student_identity` and `StudentIdentity::from_parsed`.
pub fn extract_identity(data: &[u8]) -> Result<StudentIdentity, ParseError> {
    let parsed = read_student_identity(data)?;
    StudentIdentity::from_parsed(&parsed).map_err(|e| ParseError::InvalidFormat(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::anchor::ANCHOR_PREFIX;
    use crate::format::tags::{TC_NULL, TC_STRING};
    use crate::mutf8::encode;

    fn make_logic(name: &str, roll: &str) -> Vec<u8> {
        let raw = format!("{} {}", name, roll);
        let payload = encode(&raw);
        let mut data = Vec::with_capacity(ANCHOR_PREFIX.len() + 6 + 3 + payload.len());
        data.extend_from_slice(ANCHOR_PREFIX);
        data.extend_from_slice(&[TC_NULL; 6]);
        data.push(TC_STRING);
        data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        data.extend_from_slice(&payload);
        data
    }

    #[test]
    fn extract_identity_from_valid_file() {
        let data = make_logic("Kaia", "BT24CS010");
        let identity = extract_identity(&data).unwrap();
        assert_eq!(identity.name, "Kaia");
        assert_eq!(identity.roll, "BT24CS010");
    }

    #[test]
    fn identity_round_trip() {
        let id = StudentIdentity::new("Rahul".into(), "BT24CS001".into());
        let s = id.to_string();
        let parsed = StudentIdentity::from_parsed(&ParsedIdentity {
            raw: s.clone(),
            tag_offset: 0,
            payload_start: 0,
            payload_len: 0,
        })
        .unwrap();
        assert_eq!(id, parsed);
    }

    #[test]
    fn preserves_internal_name_casing_and_spaces() {
        let identity =
            StudentIdentity::new("  McDonald van der Waals  ".into(), " BT24CS001 ".into());
        assert_eq!(identity.name, "McDonald van der Waals");
        assert_eq!(identity.roll, "BT24CS001");

        let parsed = StudentIdentity::from_parsed(&ParsedIdentity {
            raw: "McDonald van der Waals BT24CS001".into(),
            tag_offset: 0,
            payload_start: 0,
            payload_len: 0,
        })
        .unwrap();
        assert_eq!(parsed.name, "McDonald van der Waals");
        assert_eq!(parsed.roll, "BT24CS001");
    }

    #[test]
    fn identity_validation() {
        assert!(
            StudentIdentity::new("".into(), "BT24CS001".into())
                .validate()
                .is_err()
        );
        assert!(
            StudentIdentity::new("Name".into(), "".into())
                .validate()
                .is_err()
        );
        assert!(
            StudentIdentity::new("A".repeat(40000), "B".repeat(40000))
                .validate()
                .is_err()
        );
    }
}
