//! File system I/O utilities with atomic writes.

// The only unsafe code in this crate: the Windows MoveFileExW call in
// `atomic_write`, with a SAFETY comment at the block. Scoped to this
// module; the rest of the crate inherits the workspace `deny`.
#![allow(unsafe_code)]

use crate::error::{Error, Result};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

/// Errors from the fsio layer that are not plain `io::Error`s.
#[derive(Debug)]
#[non_exhaustive]
pub enum FsioError {
    /// Atomic replacement of the destination failed.
    AtomicReplace(std::io::Error),

    /// Input file exceeds the maximum supported size.
    TooLarge {
        /// Path of the oversized file.
        path: PathBuf,
        /// Actual size in bytes.
        size: u64,
    },
}

impl std::fmt::Display for FsioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FsioError::AtomicReplace(e) => write!(f, "atomic replace failed: {e}"),
            FsioError::TooLarge { path, size } => write!(
                f,
                "file too large: {size} bytes (limit {} bytes): {}",
                MAX_INPUT_BYTES,
                path.display()
            ),
        }
    }
}

impl std::error::Error for FsioError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            FsioError::AtomicReplace(e) => Some(e),
            FsioError::TooLarge { .. } => None,
        }
    }
}

/// Ensure a directory exists, creating parents as needed.
pub fn ensure_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.exists()
    {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

/// Atomically write bytes to a file.
///
/// Writes to a unique temporary file in the destination directory, flushes it,
/// and replaces the destination only after the complete contents are durable.
///
/// On Windows, uses `MoveFileEx` with `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`
/// for true atomic replacement. On Unix, uses `rename` (via `tempfile::persist`).
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    ensure_dir(path)?;

    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let permissions = fs::metadata(path)
        .ok()
        .map(|metadata| metadata.permissions());

    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;

    // On Windows, persist() uses MoveFileEx but without REPLACE_EXISTING.
    // We need to handle the case where the destination already exists.
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;

        let dst_path = path
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<u16>>();
        let tmp_path = tmp
            .path()
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<u16>>();

        // MOVEFILE_REPLACE_EXISTING = 0x1
        // MOVEFILE_WRITE_THROUGH = 0x8
        const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
        const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

        // SAFETY: both wide strings are freshly built, NUL-terminated
        // interior buffers that outlive this call; MoveFileExW only reads
        // them synchronously and does not retain the pointers.
        let result = unsafe {
            windows_sys::Win32::Storage::FileSystem::MoveFileExW(
                tmp_path.as_ptr(),
                dst_path.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };

        if result == 0 {
            let error = std::io::Error::last_os_error();
            return Err(Error::Fsio(FsioError::AtomicReplace(error)));
        }

        // Temp file was moved, prevent tempfile from trying to clean it up
        tmp.disable_cleanup(true);
    }

    #[cfg(not(windows))]
    {
        tmp.persist(path).map_err(|error| error.error)?;
    }

    if let Some(permissions) = permissions {
        fs::set_permissions(path, permissions)?;
    }

    Ok(())
}

/// Maximum input file size read into memory (64 MiB).
///
/// `.logic` files are a few kilobytes in practice; this bound keeps a
/// pathological or mistakenly-selected multi-gigabyte file from being
/// loaded wholesale into memory.
pub const MAX_INPUT_BYTES: u64 = 64 * 1024 * 1024;

/// Read a file as bytes, refusing files larger than [`MAX_INPUT_BYTES`].
///
/// The size is checked against metadata before reading. (A file that
/// grows between the check and the read is still read whole; the cap is
/// a guard against pathological inputs, not a hard streaming limit.)
pub fn read_binary(path: &Path) -> Result<Vec<u8>> {
    let len = fs::metadata(path)?.len();
    if len > MAX_INPUT_BYTES {
        return Err(Error::Fsio(FsioError::TooLarge {
            path: path.to_path_buf(),
            size: len,
        }));
    }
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
    fn atomic_write_overwrites_existing() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("test.logic");
        fs::write(&file, b"old").unwrap();
        atomic_write(&file, b"new").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"new");
    }

    #[test]
    fn read_binary_works() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("test.logic");
        fs::write(&file, b"content").unwrap();
        assert_eq!(read_binary(&file).unwrap(), b"content");
    }

    #[test]
    fn read_binary_refuses_oversized_file() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("huge.logic");
        // Sparse file: metadata reports the full logical size without
        // writing that many bytes.
        let f = fs::File::create(&file).unwrap();
        f.set_len(MAX_INPUT_BYTES + 1).unwrap();
        drop(f);
        let err = read_binary(&file).unwrap_err();
        assert!(
            err.to_string().contains("too large"),
            "unexpected error: {err}"
        );
    }
}
