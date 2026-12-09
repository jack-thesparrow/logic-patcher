//! Collision-free destination path generation.
//!
//! When writing patched files to an output directory, filenames may collide.
//! This module provides deterministic collision resolution by appending
//! `_1`, `_2`, etc. to the stem.

use crate::error::{Error, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Generate unique destination paths for a list of source files.
///
/// For each source file, the destination is `out_dir / filename`.
/// If a filename would collide with a previous destination, `_1`, `_2`, etc.
/// are appended to the stem until a unique name is found.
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
            .ok_or_else(|| Error::Naming(format!("invalid source path: {}", src.display())))?;
        let dst = out_dir.join(fname);

        if !dst.exists() && used.insert(dst.clone()) {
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
            if !candidate.exists() && used.insert(candidate.clone()) {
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
    fn unique_destinations_do_not_overwrite_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let sources = vec![PathBuf::from("/a/file.logic")];
        std::fs::write(dir.path().join("file.logic"), b"existing").unwrap();

        let mapped = unique_destinations(&sources, dir.path()).unwrap();
        assert_eq!(mapped[0].1, dir.path().join("file_1.logic"));
    }
}
