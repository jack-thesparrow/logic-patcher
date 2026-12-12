//! Typed student identity representation.
//!
//! The raw string from the `.logic` file has the format "name roll" (space-separated).
//! This module provides a typed `StudentIdentity` struct with validation.

use crate::format::{
    ParseError, ParsedStudentIdentity as ParsedIdentity, find_identity_labels,
    read_student_identity,
};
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
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum IdentityError {
    /// The raw string must contain exactly one space separating name and roll.
    InvalidFormat(String),

    /// The name component cannot be empty.
    EmptyName,

    /// The roll component cannot be empty.
    EmptyRoll,

    /// The encoded length exceeds the 65,535-byte writeUTF limit.
    TooLong,
}

impl std::fmt::Display for IdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IdentityError::InvalidFormat(raw) => write!(
                f,
                "identity string must contain name and roll separated by space: {raw}"
            ),
            IdentityError::EmptyName => write!(f, "name cannot be empty"),
            IdentityError::EmptyRoll => write!(f, "roll cannot be empty"),
            IdentityError::TooLong => write!(f, "encoded length exceeds 65535 bytes"),
        }
    }
}

impl std::error::Error for IdentityError {}

/// Extract a `StudentIdentity` directly from file bytes.
///
/// Semantic-first: when the stream parses, the first top-level
/// `LogicLabelId` text (the simulator’s own choice) is used; otherwise
/// the anchor scan (`read_student_identity`) is the fallback.
pub fn extract_identity(data: &[u8]) -> Result<StudentIdentity, ParseError> {
    if let Ok(scan) = find_identity_labels(data)
        && let Some(raw) = scan.first_text()
    {
        let parsed = ParsedIdentity {
            raw: raw.to_string(),
            tag_offset: 0,
            payload_start: 0,
            payload_len: 0,
        };
        return StudentIdentity::from_parsed(&parsed).map_err(ParseError::Identity);
    }
    let parsed = read_student_identity(data)?;
    StudentIdentity::from_parsed(&parsed).map_err(ParseError::Identity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::logic_bytes;

    #[test]
    fn extract_identity_from_valid_file() {
        let data = logic_bytes("Kaia BT24CS010");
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
