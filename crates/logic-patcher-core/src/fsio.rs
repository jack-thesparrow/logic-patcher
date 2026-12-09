//! File system I/O utilities with atomic writes.

use crate::error::Result;
use std::fs;
use std::path::Path;

/// Ensure a directory exists, creating parents as needed.
pub fn ensure_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)?;
        }
    }
    Ok(())
}

/// Atomically write bytes to a file.
///
/// Writes to a temporary file in the same directory, then renames over the target.
/// This ensures the target file is never partially written.
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    ensure_dir(path)?;
    let tmp_path = path.with_extension(format!(
        "{}.tmp",
        path.extension().unwrap_or_default().to_string_lossy()
    ));
    fs::write(&tmp_path, data)?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}

/// Read a file as bytes.
pub fn read_binary(path: &Path) -> Result<Vec<u8>> {
    Ok(fs::read(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn atomic_write_works() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("test.logic");
        atomic_write(&file, b"hello").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"hello");
    }

    #[test]
    fn atomic_write_creates_parent_dirs() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("sub").join("dir").join("test.logic");
        atomic_write(&file, b"data").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"data");
    }

    #[test]
    fn read_binary_works() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("test.logic");
        fs::write(&file, b"content").unwrap();
        assert_eq!(read_binary(&file).unwrap(), b"content");
    }
}
