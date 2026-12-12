//! `inspect` and `verify` subcommands: thin rendering over the core app
//! layer, which owns all format and validation logic.

use anyhow::{Context, Result};
use logic_patcher_core::app::{InspectConfig, VerifyConfig};
use std::path::Path;

pub fn inspect(path: &Path, json: bool) -> Result<()> {
    let result = logic_patcher_core::app::inspect(InspectConfig {
        file: path.to_path_buf(),
        json,
    })
    .with_context(|| format!("failed to inspect {}", path.display()))?;

    if json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        println!("File: {}", result.path.display());
        println!("Identity: {}", result.identity);
        println!("TC_STRING offset: {}", result.tag_offset);
        println!("Payload offset: {}", result.payload_offset);
        println!("MUTF-8 payload bytes: {}", result.payload_len);
        if result.identity_labels != 1 {
            println!("Identity labels: {}", result.identity_labels);
        }
        if result.nested_identity_labels > 0 {
            println!(
                "Nested identity labels (not patched): {}",
                result.nested_identity_labels
            );
        }
    }
    Ok(())
}

pub fn verify(path: &Path, name: String, roll: String) -> Result<()> {
    logic_patcher_core::app::verify(VerifyConfig {
        file: path.to_path_buf(),
        name,
        roll,
    })?;
    println!("Verified {}", path.display());
    Ok(())
}
