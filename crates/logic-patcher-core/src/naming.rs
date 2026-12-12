//! Collision-free destination path generation.
//!
//! When writing patched files to an output directory, filenames may collide
//! *within a single run* (two inputs with the same file name). This module
//! provides deterministic resolution for those by appending `_1`, `_2`, etc.
//! to the stem.
//!
//! Files that already exist in the output directory from a previous run are
//! deliberately **not** treated as collisions: the output directory is
//! derived space, and re-running a patch overwrites its previous outputs
//! instead of accumulating `Name_1.logic`, `Name_2.logic`, … copies.
//! (The pipeline separately refuses destinations that equal an input
//! path outside in-place mode, so inputs are never clobbered this way.)

use crate::error::{Error, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Errors from destination naming.
#[derive(Debug)]
#[non_exhaustive]
pub enum NamingError {
    /// Source path has no file-name component to derive a destination from.
    InvalidPath(PathBuf),
}

impl std::fmt::Display for NamingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NamingError::InvalidPath(path) => {
                write!(f, "invalid source path: {}", path.display())
            }
        }
    }
}

impl std::error::Error for NamingError {}

/// Generate destination paths for a list of source files.
///
/// For each source file, the destination is `out_dir / filename`.
/// If a filename would collide with a destination already assigned in
/// this batch, `_1`, `_2`, etc. are appended to the stem until a unique
/// name is found. Files left in `out_dir` by previous runs do not force
/// suffixes; they are overwritten (see module docs).
///
/// # Arguments
/// * `sources` - Source file paths
/// * `out_dir` - Output directory
///
/// # Returns
/// A vector of `(source_path, destination_path)` pairs.
pub fn unique_destinations(sources: &[PathBuf], out_dir: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
    let mut used = HashSet::new();
    let mut result = Vec::with_capacity(sources.len());

    for src in sources {
        let fname = src
            .file_name()
            .ok_or_else(|| Error::Naming(NamingError::InvalidPath(src.clone())))?;
        let dst = out_dir.join(fname);

        if used.insert(dst.clone()) {
            result.push((src.clone(), dst));
            continue;
        }

        let fname_str = fname.to_string_lossy();
        let fname_ref = fname_str.as_ref();
        let (stem, ext) = if let Some(dot) = fname_ref.rfind('.') {
            (&fname_ref[..dot], &fname_ref[dot..])
        } else {
            (fname_ref, "")
        };

        let mut i = 1;
        loop {
            let candidate = out_dir.join(format!("{}_{}{}", stem, i, ext));
            if used.insert(candidate.clone()) {
                result.push((src.clone(), candidate));
                break;
            }
            i += 1;
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn unique_destinations_no_collision() {
        let sources = vec![PathBuf::from("/a/b.logic"), PathBuf::from("/c/d.logic")];
        let out = PathBuf::from("/out");
        let mapped = unique_destinations(&sources, &out).unwrap();
        assert_eq!(mapped.len(), 2);
        assert_eq!(mapped[0].1, PathBuf::from("/out/b.logic"));
        assert_eq!(mapped[1].1, PathBuf::from("/out/d.logic"));
    }

    #[test]
    fn unique_destinations_with_collision() {
        let sources = vec![
            PathBuf::from("/a/file.logic"),
            PathBuf::from("/b/file.logic"),
            PathBuf::from("/c/file.logic"),
        ];
        let out = PathBuf::from("/out");
        let mapped = unique_destinations(&sources, &out).unwrap();
        assert_eq!(mapped.len(), 3);
        assert_eq!(mapped[0].1, PathBuf::from("/out/file.logic"));
        assert_eq!(mapped[1].1, PathBuf::from("/out/file_1.logic"));
        assert_eq!(mapped[2].1, PathBuf::from("/out/file_2.logic"));
    }

    #[test]
    fn unique_destinations_preserves_extension() {
        let sources = vec![PathBuf::from("/a/report.final.logic")];
        let out = PathBuf::from("/out");
        let mapped = unique_destinations(&sources, &out).unwrap();
        assert_eq!(mapped[0].1, PathBuf::from("/out/report.final.logic"));
    }

    #[test]
    fn unique_destinations_overwrites_existing_outputs() {
        // Previous runs' outputs are derived space: re-running a patch
        // overwrites them instead of accumulating _1 copies. Only
        // within-batch collisions get suffixes.
        let dir = tempfile::tempdir().unwrap();
        let sources = vec![PathBuf::from("/a/file.logic")];
        std::fs::write(dir.path().join("file.logic"), b"existing").unwrap();

        let mapped = unique_destinations(&sources, dir.path()).unwrap();
        assert_eq!(mapped[0].1, dir.path().join("file.logic"));
    }
}
