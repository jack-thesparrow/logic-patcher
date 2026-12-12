//! logic-patcher-core — Core library for patching `.logic` files.
//!
//! This crate provides the fundamental building blocks for reading, parsing,
//! and patching student identity fields in Java-serialized `.logic` files.
//!
//! # Features
//!
//! - **MUTF-8 codec** (`mutf8`): Encoding/decoding Java's modified UTF-8
//! - **Format parsing** (`format`): Anchor scanning, TC_STRING extraction, patching
//! - **Typed identity** (`identity`): `StudentIdentity` with validation
//! - **Source abstraction** (`source`): Folder scanning or explicit file lists
//! - **Pipeline** (`pipeline`): Batch processing with progress events
//! - **Atomic I/O** (`fsio`): Safe file reads/writes
//! - **Error handling** (`error`): Unified manually-implemented error types (`Display` + `std::error::Error`)
//!
//! # Example
//!
//! ```no_run
//! use logic_patcher_core::{
//!     FolderConfig, Pipeline, Source, StudentIdentity, extract_identity, read_binary,
//! };
//! use std::path::PathBuf;
//!
//! // Read a .logic file and extract the identity
//! let data = read_binary(&PathBuf::from("student.logic")).unwrap();
//! let identity = extract_identity(&data).unwrap();
//! println!("Found: {} {}", identity.name, identity.roll);
//!
//! // Patch a batch of files
//! let new_identity = StudentIdentity::new("New Name".into(), "NEW123".into());
//! let config = FolderConfig { recursive: true, follow_symlinks: false };
//! let pipeline = Pipeline::new(
//!     Source::folder_with_config("input_dir", config),
//!     PathBuf::from("output_dir"),
//!     new_identity,
//! ).with_event_handler(|e| println!("{}", e.as_log_line()));
//! let summary = pipeline.run().unwrap();
//! println!("Patched {}/{} files", summary.changed, summary.total);
//! ```

pub mod app;
pub mod error;
pub mod event;
pub mod format;
pub mod fsio;
pub mod identity;
pub mod mutf8;
pub mod naming;
pub mod outcome;
pub mod pipeline;
pub mod source;

#[cfg(test)]
mod test_support;

pub use app::{
    AppError, ExtractConfig, ExtractResult, InspectConfig, InspectResult, PatchConfig,
    PatchOptions, PatchResult, PatchSource, VerifyConfig, inspect, run_extract, run_patch,
    spawn_extract_job, spawn_patch_job, verify,
};
pub use error::{Error, Result};
pub use event::Event;
pub use format::{
    ANCHOR_PREFIX, IdentityLabelInfo, MIN_POST_ANCHOR, PREFIX_LEN, ParseError,
    ParsedStudentIdentity, PatchError, STRICT_ANCHOR, STRICT_ANCHOR_LEN, SemanticError,
    SemanticScan, TC_ARRAY, TC_CLASS, TC_CLASSDESC, TC_ENDBLOCKDATA, TC_ENUM, TC_LONGSTRING,
    TC_NULL, TC_OBJECT, TC_PROXYCLASSDESC, TC_REFERENCE, TC_STRING, check_payload_bounds,
    find_anchor_strict, find_identity_labels, patch, patch_semantic, payload_len,
    read_student_identity, validate_tc_string,
};
pub use fsio::{FsioError, MAX_INPUT_BYTES, atomic_write, ensure_dir, read_binary};
pub use identity::{IdentityError, StudentIdentity, extract_identity};
pub use mutf8::{
    DecodeError, MAX_UTF_LEN, byte_len, decode, encode, encode_checked, encode_unbounded,
};
pub use naming::{NamingError, unique_destinations};
pub use outcome::{FileOutcome, OutcomeSummary, SkipReason};
pub use pipeline::{CancelToken, InPlaceConfig, Pipeline, PipelineError, Summary, default_workers};
pub use source::{FolderConfig, Source, SourceError, is_logic_file};
