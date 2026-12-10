//! File system I/O utilities with atomic writes.

use crate::error::Result;
use std::fs;
use std::io::Write;
use std::path::Path;
use tempfile::NamedTempFile;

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
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr;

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
            return Err(crate::error::Error::Fsio(format!(
                "atomic replace failed: {}",
                error
            )));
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
}
