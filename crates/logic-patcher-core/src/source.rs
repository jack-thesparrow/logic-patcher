//! Input source abstraction for `.logic` files.
//!
//! Provides a unified interface for discovering `.logic` files from either
//! a directory tree or an explicit list of file paths.

use crate::error::Error;
use std::path::{Path, PathBuf};
use std::result::Result as StdResult;
use walkdir::WalkDir;

/// Errors from source discovery.
#[derive(Debug)]
#[non_exhaustive]
pub enum SourceError {
    /// The configured folder does not exist.
    FolderNotFound(PathBuf),

    /// The configured source path exists but is not a directory.
    NotADirectory(PathBuf),
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SourceError::FolderNotFound(path) => {
                write!(f, "folder not found: {}", path.display())
            }
            SourceError::NotADirectory(path) => {
                write!(f, "not a directory: {}", path.display())
            }
        }
    }
}

impl std::error::Error for SourceError {}

/// Return whether `path` has the only supported extension: lowercase `.logic`.
pub fn is_logic_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "logic")
}

fn is_output_dir(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name == "replaced_output")
}

/// Configuration for directory traversal.
#[derive(Debug, Clone, Copy, Default)]
pub struct FolderConfig {
    /// Recursively scan subdirectories.
    pub recursive: bool,
    /// Follow symbolic links. When false (default), symlinks are rejected
    /// with a SkipReason::SymlinkRejected outcome.
    pub follow_symlinks: bool,
}

/// A source of `.logic` files to process.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Source {
    /// Recursively (or non-recursively) scan a directory for `.logic` files.
    Folder {
        /// Root directory to scan.
        root: PathBuf,
        /// Scan configuration.
        config: FolderConfig,
    },

    /// An explicit list of file paths.
    Files(Vec<PathBuf>),
}

impl Source {
    /// Create a directory source with default configuration (non-recursive, no symlink following).
    pub fn folder<P: AsRef<Path>>(root: P) -> Self {
        Self::Folder {
            root: root.as_ref().to_path_buf(),
            config: FolderConfig::default(),
        }
    }

    /// Create a directory source with custom configuration.
    pub fn folder_with_config<P: AsRef<Path>>(root: P, config: FolderConfig) -> Self {
        Self::Folder {
            root: root.as_ref().to_path_buf(),
            config,
        }
    }

    /// Create a source from an explicit list of file paths.
    ///
    /// Non-existent files, directories, and files without the `.logic` extension
    /// are silently ignored during collection.
    pub fn files<P: AsRef<Path>>(paths: impl IntoIterator<Item = P>) -> Self {
        Self::Files(
            paths
                .into_iter()
                .map(|p| p.as_ref().to_path_buf())
                .collect(),
        )
    }

    /// Collect all `.logic` files from this source.
    ///
    /// Returns a vector of absolute paths to `.logic` files.
    pub fn collect(&self) -> StdResult<Vec<PathBuf>, Error> {
        match self {
            Source::Folder { root, config } => {
                if !root.exists() {
                    return Err(Error::Source(SourceError::FolderNotFound(root.clone())));
                }
                if !root.is_dir() {
                    return Err(Error::Source(SourceError::NotADirectory(root.clone())));
                }

                let walker = if config.recursive {
                    WalkDir::new(root)
                } else {
                    WalkDir::new(root).max_depth(1)
                };

                let follow_symlinks = config.follow_symlinks;

                let mut files = Vec::new();
                for entry in walker
                    .into_iter()
                    .filter_entry(|entry| {
                        // Prune output directories
                        if entry.file_type().is_dir() && is_output_dir(entry.path()) {
                            return false;
                        }
                        // Reject symlinks unless follow_symlinks is true
                        if !follow_symlinks && entry.file_type().is_symlink() {
                            return false;
                        }
                        true
                    })
                    .filter_map(|e: StdResult<walkdir::DirEntry, walkdir::Error>| e.ok())
                {
                    let path = entry.path();
                    if path.is_file() && is_logic_file(path) {
                        files.push(path.to_path_buf());
                    }
                }
                files.sort();
                Ok(files)
            }
            Source::Files(paths) => {
                let mut valid = Vec::new();
                for path in paths {
                    if path.exists() && path.is_file() && is_logic_file(path) {
                        valid.push(path.clone());
                    }
                }
                valid.sort();
                Ok(valid)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn accepts_only_lowercase_logic_extension() {
        assert!(is_logic_file(Path::new("exam.logic")));
        assert!(!is_logic_file(Path::new("exam.LOGIC")));
        assert!(!is_logic_file(Path::new("exam.Logic")));
    }

    #[test]
    fn recursive_collection_prunes_output_directories() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("exam.logic"), b"input").unwrap();
        let stale = dir.path().join("nested").join("replaced_output");
        fs::create_dir_all(&stale).unwrap();
        fs::write(stale.join("old.logic"), b"output").unwrap();

        let files = Source::folder(dir.path()).collect().unwrap();
        assert_eq!(files, vec![dir.path().join("exam.logic")]);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_by_default() {
        use std::os::unix::fs::symlink;
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("real.logic"), b"real").unwrap();
        // Create a symlink to a .logic file outside the directory
        let target = tempdir().unwrap();
        fs::write(target.path().join("target.logic"), b"target").unwrap();
        symlink(
            target.path().join("target.logic"),
            dir.path().join("link.logic"),
        )
        .unwrap();

        let files = Source::folder(dir.path()).collect().unwrap();
        // Should only find real.logic, not the symlink
        assert_eq!(files.len(), 1);
        assert!(files[0].ends_with("real.logic"));
    }

    #[cfg(unix)]
    #[test]
    fn follows_symlinks_when_enabled() {
        use std::os::unix::fs::symlink;
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("real.logic"), b"real").unwrap();
        let target = tempdir().unwrap();
        fs::write(target.path().join("target.logic"), b"target").unwrap();
        symlink(
            target.path().join("target.logic"),
            dir.path().join("link.logic"),
        )
        .unwrap();

        let config = FolderConfig {
            recursive: true,
            follow_symlinks: true,
        };
        let files = Source::folder_with_config(dir.path(), config)
            .collect()
            .unwrap();
        // Should find both real.logic and the symlink
        assert_eq!(files.len(), 2);
    }
}
