//! Input source abstraction for `.logic` files.
//!
//! Provides a unified interface for discovering `.logic` files from either
//! a directory tree or an explicit list of file paths.

use crate::error::Error;
use std::path::{Path, PathBuf};
use std::result::Result as StdResult;
use walkdir::WalkDir;

/// A source of `.logic` files to process.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Source {
    /// Recursively (or non-recursively) scan a directory for `.logic` files.
    Folder { root: PathBuf, recursive: bool },

    /// An explicit list of file paths.
    Files(Vec<PathBuf>),
}

impl Source {
    /// Create a directory source.
    ///
    /// If `recursive` is true, subdirectories are traversed.
    /// Only files with the `.logic` extension are included.
    pub fn folder<P: AsRef<Path>>(root: P, recursive: bool) -> Self {
        Self::Folder {
            root: root.as_ref().to_path_buf(),
            recursive,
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
            Source::Folder { root, recursive } => {
                if !root.exists() {
                    return Err(Error::Source(format!(
                        "folder not found: {}",
                        root.display()
                    )));
                }
                if !root.is_dir() {
                    return Err(Error::Source(format!(
                        "not a directory: {}",
                        root.display()
                    )));
                }

                let walker = if *recursive {
                    WalkDir::new(root)
                } else {
                    WalkDir::new(root).max_depth(1)
                };

                let mut files = Vec::new();
                for entry in walker
                    .into_iter()
                    .filter_map(|e: StdResult<walkdir::DirEntry, walkdir::Error>| e.ok())
                {
                    let path = entry.path();
                    if path.is_file() && path.extension().map_or(false, |e| e == "logic") {
                        files.push(path.to_path_buf());
                    }
                }
                Ok(files)
            }
            Source::Files(paths) => {
                let mut valid = Vec::new();
                for path in paths {
                    if path.exists()
                        && path.is_file()
                        && path.extension().map_or(false, |e| e == "logic")
                    {
                        valid.push(path.clone());
                    }
                }
                Ok(valid)
            }
        }
    }
}
