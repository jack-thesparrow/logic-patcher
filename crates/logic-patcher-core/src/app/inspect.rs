//! Inspect and verify operations for a single `.logic` file.

use super::AppError;
use crate::{
    StudentIdentity, find_identity_labels, is_logic_file, read_binary, read_student_identity,
};
use std::path::{Path, PathBuf};

/// Configuration for inspect operation.
#[derive(Debug, Clone)]
pub struct InspectConfig {
    /// File to inspect.
    pub file: PathBuf,
    /// Emit machine-readable JSON.
    pub json: bool,
}

/// Result of an inspect operation.
#[derive(Debug, Clone, serde::Serialize)]
pub struct InspectResult {
    /// File that was inspected.
    pub path: PathBuf,
    /// Byte offset of the TC_STRING tag byte.
    pub tag_offset: usize,
    /// Byte offset of the length-prefixed payload.
    pub payload_offset: usize,
    /// Length of the payload in bytes.
    pub payload_len: usize,
    /// Raw decoded identity string (name and roll concatenated).
    pub identity: String,
    /// Number of top-level identity labels in the file.
    pub identity_labels: usize,
    /// Number of nested (non-identity) `LogicLabelId`s in the file.
    pub nested_identity_labels: usize,
}

/// Configuration for verify operation.
#[derive(Debug, Clone)]
pub struct VerifyConfig {
    /// File to verify.
    pub file: PathBuf,
    /// Expected student name.
    pub name: String,
    /// Expected roll number.
    pub roll: String,
}

/// Primary identity reading shared by inspect/verify: semantic
/// (first top-level `LogicLabelId`, matching the simulator’s Save scan)
/// with the anchor scan as fallback. Returns
/// `(raw, tag_offset, payload_offset, payload_len, top_level_labels, nested_labels)`.
fn primary_identity(data: &[u8]) -> Result<(String, usize, usize, usize, usize, usize), AppError> {
    if let Ok(scan) = find_identity_labels(data)
        && let Some(label) = scan.labels.first()
    {
        let nested = scan.nested_texts.len();
        return Ok(match label.span {
            Some((start, end)) => {
                let header = if label.long_form { 9 } else { 3 };
                (
                    label.text.clone().unwrap_or_default(),
                    start,
                    start + header,
                    end - (start + header),
                    scan.labels.len(),
                    nested,
                )
            }
            None => (String::new(), 0, 0, 0, scan.labels.len(), nested),
        });
    }
    let parsed = read_student_identity(data).map_err(AppError::Parse)?;
    Ok((
        parsed.raw,
        parsed.tag_offset,
        parsed.payload_start,
        parsed.payload_len,
        1,
        0,
    ))
}

/// Inspect a .logic file and return its student identity.
pub fn inspect(config: InspectConfig) -> Result<InspectResult, AppError> {
    ensure_logic_file(&config.file)?;

    let data = read_binary(&config.file).map_err(|e| AppError::Read {
        path: config.file.clone(),
        source: Box::new(e),
    })?;
    let (raw, tag_offset, payload_offset, payload_len, top, nested) = primary_identity(&data)?;

    let result = InspectResult {
        path: config.file,
        tag_offset,
        payload_offset,
        payload_len,
        identity: raw,
        identity_labels: top,
        nested_identity_labels: nested,
    };

    // The library returns data and never prints; frontends render the result.
    Ok(result)
}

/// Verify a .logic file contains the expected identity.
pub fn verify(config: VerifyConfig) -> Result<(), AppError> {
    ensure_logic_file(&config.file)?;

    let expected = StudentIdentity::new(config.name, config.roll);
    expected.validate().map_err(crate::Error::from)?;

    let data = read_binary(&config.file).map_err(|e| AppError::Read {
        path: config.file.clone(),
        source: Box::new(e),
    })?;
    let (raw, _, _, _, _, _) = primary_identity(&data)?;

    if raw == expected.to_string() {
        Ok(())
    } else {
        Err(AppError::Mismatch {
            expected: expected.to_string(),
            actual: raw,
            path: config.file,
        })
    }
}

fn ensure_logic_file(path: &Path) -> Result<(), AppError> {
    if !is_logic_file(path) {
        Err(AppError::InvalidFormat {
            path: path.to_path_buf(),
        })
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::logic_file;
    use tempfile::tempdir;

    #[test]
    fn inspect_returns_identity() {
        let dir = tempdir().unwrap();
        let file = logic_file(dir.path(), "Test", "BT24CS001");

        let config = InspectConfig { file, json: false };

        let result = inspect(config).unwrap();
        assert_eq!(result.identity, "Test BT24CS001");
    }

    #[test]
    fn verify_succeeds_on_match() {
        let dir = tempdir().unwrap();
        let file = logic_file(dir.path(), "Test", "BT24CS001");

        let config = VerifyConfig {
            file,
            name: "Test".into(),
            roll: "BT24CS001".into(),
        };

        assert!(verify(config).is_ok());
    }

    #[test]
    fn inspect_and_verify_missing_file_are_read_errors() {
        let missing = PathBuf::from("/nonexistent/definitely-missing.logic");
        assert!(matches!(
            inspect(InspectConfig {
                file: missing.clone(),
                json: false,
            }),
            Err(AppError::Read { path, .. }) if path == missing
        ));
        assert!(matches!(
            verify(VerifyConfig {
                file: missing.clone(),
                name: "Test".into(),
                roll: "R1".into(),
            }),
            Err(AppError::Read { path, .. }) if path == missing
        ));
        // Non-.logic paths are format errors, not read errors.
        assert!(matches!(
            inspect(InspectConfig {
                file: PathBuf::from("/tmp/notes.txt"),
                json: false,
            }),
            Err(AppError::InvalidFormat { .. })
        ));
    }

    #[test]
    fn verify_fails_on_mismatch() {
        let dir = tempdir().unwrap();
        let file = logic_file(dir.path(), "Test", "BT24CS001");

        let config = VerifyConfig {
            file,
            name: "Wrong".into(),
            roll: "BT24CS001".into(),
        };

        assert!(verify(config).is_err());
    }
}
