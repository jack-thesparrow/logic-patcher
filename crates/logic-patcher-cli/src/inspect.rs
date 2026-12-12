//! `inspect` and `verify` subcommands: thin rendering over the core app
//! layer, which owns all format and validation logic.
//!
//! These functions are pure formatting: they call core and return the
//! exact text to print; `main.rs` owns printing and exit codes.

use crate::error::CliError;
use logic_patcher_core::app::{InspectConfig, InspectResult, VerifyConfig};
use std::path::Path;

/// Format an inspect result as human-readable text (no trailing newline;
/// the caller prints with `println!`).
pub fn format_inspect(result: &InspectResult) -> String {
    let mut text = format!(
        "File: {}\nIdentity: {}\nTC_STRING offset: {}\nPayload offset: {}\nMUTF-8 payload bytes: {}",
        result.path.display(),
        result.identity,
        result.tag_offset,
        result.payload_offset,
        result.payload_len
    );
    if result.identity_labels != 1 {
        text.push_str(&format!("\nIdentity labels: {}", result.identity_labels));
    }
    if result.nested_identity_labels > 0 {
        text.push_str(&format!(
            "\nNested identity labels (not patched): {}",
            result.nested_identity_labels
        ));
    }
    text
}

/// Inspect a `.logic` file and render the result (text or JSON).
pub fn inspect_command(path: &Path, json: bool) -> Result<String, CliError> {
    let result = logic_patcher_core::app::inspect(InspectConfig {
        file: path.to_path_buf(),
        json,
    })
    .map_err(|source| CliError::Inspect {
        path: path.to_path_buf(),
        source,
    })?;

    if json {
        serde_json::to_string_pretty(&result).map_err(CliError::Json)
    } else {
        Ok(format_inspect(&result))
    }
}

/// Verify a `.logic` file; returns the success line to print.
pub fn verify_command(path: &Path, name: String, roll: String) -> Result<String, CliError> {
    logic_patcher_core::app::verify(VerifyConfig {
        file: path.to_path_buf(),
        name,
        roll,
    })
    .map_err(CliError::Verify)?;
    Ok(format!("Verified {}", path.display()))
}
