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
//! - **Error handling** (`error`): Unified error type with `thiserror`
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

pub use app::*;
pub use error::*;
pub use event::*;
pub use format::*;
pub use fsio::*;
pub use identity::*;
pub use mutf8::*;
pub use naming::*;
pub use outcome::*;
pub use pipeline::*;
pub use source::*;
