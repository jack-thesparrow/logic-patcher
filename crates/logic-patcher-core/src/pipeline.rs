//! Batch processing pipeline for `.logic` files.
//!
//! Orchestrates the full patch workflow: source discovery, destination naming,
//! per-file patching, atomic writes, and progress reporting.

use crate::error::{Error, Result};
use crate::event::Event;
use crate::format::{patch, read_student_identity};
use crate::fsio::{atomic_write, read_binary};
use crate::identity::{StudentIdentity, extract_identity};
use crate::naming::unique_destinations;
use crate::source::Source;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Summary of a pipeline run.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Summary {
    /// Total number of `.logic` files discovered.
    pub total: usize,
    /// Number of files successfully patched.
    pub changed: usize,
    /// Number of files skipped (not applicable in current implementation).
    pub skipped: usize,
    /// Number of files that errored.
    pub errors: usize,
}

/// Batch processing pipeline for `.logic` files.
pub struct Pipeline {
    source: Source,
    out_dir: PathBuf,
    new_identity: StudentIdentity,
    on_event: Option<Box<dyn Fn(Event) + Send + Sync>>,
    parallel: bool,
    dry_run: bool,
    preserve_structure: bool,
    source_root: Option<PathBuf>,
}

impl Pipeline {
    /// Create a new pipeline.
    pub fn new(source: Source, out_dir: PathBuf, new_identity: StudentIdentity) -> Self {
        Self {
            source,
            out_dir,
            new_identity,
            on_event: None,
            parallel: false,
            dry_run: false,
            preserve_structure: false,
            source_root: None,
        }
    }

    /// Enable or disable preserving directory structure.
    pub fn with_preserve_structure(mut self, preserve: bool, source_root: Option<PathBuf>) -> Self {
        self.preserve_structure = preserve;
        self.source_root = source_root;
        self
    }

    /// Set an event handler for progress reporting.
    pub fn with_event_handler(mut self, f: impl Fn(Event) + Send + Sync + 'static) -> Self {
        self.on_event = Some(Box::new(f));
        self
    }

    /// Enable or disable parallel processing (requires `rayon` feature).
    pub fn with_parallel(mut self, parallel: bool) -> Self {
        self.parallel = parallel;
        self
    }

    /// Enable or disable dry-run mode (simulate without writing).
    pub fn with_dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    /// Emit an event if a handler is registered.
    fn emit(&self, event: Event) {
        if let Some(f) = &self.on_event {
            f(event);
        }
    }

    /// Execute the pipeline.
    ///
    /// Returns a summary of the run, or an error if source collection fails.
    pub fn run(&self) -> Result<Summary> {
        let files = self.source.collect()?;
        let total = files.len();

        self.emit(Event::Started { total_files: total });

        // Compute destination mappings
        let mappings = if self.preserve_structure {
            if let Some(source_root) = &self.source_root {
                self.compute_structured_mappings(&files, source_root)?
            } else {
                unique_destinations(&files, &self.out_dir)?
            }
        } else {
            unique_destinations(&files, &self.out_dir)?
        };

        let summary = Arc::new(Mutex::new(Summary {
            total,
            ..Default::default()
        }));

        let process_one = |(src, dst): (PathBuf, PathBuf)| -> Result<()> {
            let data = read_binary(&src)?;
            let parsed =
                read_student_identity(&data).map_err(|e| Error::Pipeline(e.to_string()))?;
            let old_raw = parsed.raw.clone();

            let new_raw = self.new_identity.to_string();
            let patched = patch(&data, parsed.tag_offset, &old_raw, &new_raw)
                .map_err(|e| Error::Pipeline(e.to_string()))?;

            if !self.dry_run {
                atomic_write(&dst, &patched).map_err(|e| Error::Pipeline(e.to_string()))?;
            }

            let identity = if self.dry_run {
                read_student_identity(&patched).map_err(|e| Error::Pipeline(e.to_string()))?;
                extract_identity(&patched).map_err(|e| Error::Pipeline(e.to_string()))?
            } else {
                extract_identity(&patched).map_err(|e| Error::Pipeline(e.to_string()))?
            };

            self.emit(Event::FilePatched {
                path: src,
                identity,
            });

            let mut s = summary.lock().unwrap();
            s.changed += 1;
            s.skipped = total - s.changed - s.errors;

            Ok(())
        };

        if self.parallel {
            use rayon::prelude::*;
            mappings.into_par_iter().for_each(|m| {
                let src_path = m.0.clone();
                self.emit(Event::FileStarted {
                    path: src_path.clone(),
                    index: 0,
                    total,
                });
                if let Err(e) = process_one(m) {
                    self.emit(Event::FileError {
                        path: src_path,
                        error: e.to_string(),
                    });
                    summary.lock().unwrap().errors += 1;
                }
            });
        } else {
            for (idx, m) in mappings.into_iter().enumerate() {
                let src_path = m.0.clone();
                self.emit(Event::FileStarted {
                    path: src_path.clone(),
                    index: idx + 1,
                    total,
                });
                if let Err(e) = process_one(m) {
                    self.emit(Event::FileError {
                        path: src_path,
                        error: e.to_string(),
                    });
                    summary.lock().unwrap().errors += 1;
                }
            }
        }

        let final_summary = summary.lock().unwrap().clone();
        self.emit(Event::Finished {
            changed: final_summary.changed,
            total: final_summary.total,
        });

        Ok(final_summary)
    }

    /// Compute destination mappings preserving directory structure.
    fn compute_structured_mappings(
        &self,
        files: &[PathBuf],
        source_root: &Path,
    ) -> Result<Vec<(PathBuf, PathBuf)>> {
        use crate::error::Error;
        let mut mappings = Vec::with_capacity(files.len());

        for src in files {
            // Compute relative path from source root
            let rel = src
                .strip_prefix(source_root)
                .map_err(|_| Error::Pipeline(format!("source path not under root: {}", src.display())))?;

            let dst = self.out_dir.join(rel);
            mappings.push((src.clone(), dst));
        }
        Ok(mappings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::StudentIdentity;
    use crate::source::Source;
    use std::fs;
    use tempfile::tempdir;

    fn make_logic_file(dir: &PathBuf, name: &str, roll: &str) -> PathBuf {
        use crate::format::anchor::ANCHOR_PREFIX;
        use crate::format::tags::{TC_NULL, TC_STRING};
        use crate::mutf8::encode;
        let raw = format!("{} {}", name, roll);
        let payload = encode(&raw);
        let mut data = Vec::with_capacity(ANCHOR_PREFIX.len() + 6 + 3 + payload.len());
        data.extend_from_slice(ANCHOR_PREFIX);
        data.extend_from_slice(&[TC_NULL; 6]);
        data.push(TC_STRING);
        data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        data.extend_from_slice(&payload);
        let file = dir.join(format!("{}_{}.logic", name, roll));
        fs::write(&file, &data).unwrap();
        file
    }

    #[test]
    fn pipeline_processes_single_file() {
        let dir = tempdir().unwrap();
        make_logic_file(&dir.path().to_path_buf(), "Old", "BT24CS001");
        let out = tempdir().unwrap();

        let source = Source::folder(dir.path(), false);
        let identity = StudentIdentity::new("New".into(), "BT24CS999".into());

        let pipeline = Pipeline::new(source, out.path().to_path_buf(), identity);
        let summary = pipeline.run().unwrap();

        assert_eq!(summary.total, 1);
        assert_eq!(summary.changed, 1);
    }

    #[test]
    fn pipeline_skips_non_logic_files() {
        let dir = tempdir().unwrap();
        make_logic_file(&dir.path().to_path_buf(), "Old", "BT24CS001");
        fs::write(dir.path().join("readme.txt"), b"ignore").unwrap();
        let out = tempdir().unwrap();

        let source = Source::folder(dir.path(), false);
        let identity = StudentIdentity::new("New".into(), "BT24CS999".into());

        let pipeline = Pipeline::new(source, out.path().to_path_buf(), identity);
        let summary = pipeline.run().unwrap();

        assert_eq!(summary.total, 1);
    }
}
