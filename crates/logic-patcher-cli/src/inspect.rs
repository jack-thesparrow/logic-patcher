use anyhow::{Context, Result};
use logic_patcher_core::{StudentIdentity, is_logic_file, read_binary, read_student_identity};
use serde::Serialize;
use std::path::Path;

#[derive(Serialize)]
struct Inspection<'a> {
    path: &'a Path,
    tag_offset: usize,
    payload_offset: usize,
    payload_len: usize,
    identity: &'a str,
}

pub fn inspect(path: &Path, json: bool) -> Result<()> {
    ensure_logic_file(path)?;
    let data = read_binary(path).with_context(|| format!("failed to read {}", path.display()))?;
    let parsed = read_student_identity(&data)
        .with_context(|| format!("failed to inspect {}", path.display()))?;

    let inspection = Inspection {
        path,
        tag_offset: parsed.tag_offset,
        payload_offset: parsed.payload_start,
        payload_len: parsed.payload_len,
        identity: &parsed.raw,
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&inspection)?);
    } else {
        println!("File: {}", path.display());
        println!("Identity: {}", inspection.identity);
        println!("TC_STRING offset: {}", inspection.tag_offset);
        println!("Payload offset: {}", inspection.payload_offset);
        println!("MUTF-8 payload bytes: {}", inspection.payload_len);
    }
    Ok(())
}

pub fn verify(path: &Path, name: String, roll: String) -> Result<()> {
    ensure_logic_file(path)?;
    let expected = StudentIdentity::new(name, roll);
    expected.validate()?;

    let data = read_binary(path).with_context(|| format!("failed to read {}", path.display()))?;
    let parsed = read_student_identity(&data)
        .with_context(|| format!("failed to verify {}", path.display()))?;
    let actual = parsed.raw;
    let expected = expected.to_string();

    anyhow::ensure!(
        actual == expected,
        "identity mismatch in {}: expected {:?}, found {:?}",
        path.display(),
        expected,
        actual
    );
    println!("Verified {}", path.display());
    Ok(())
}

fn ensure_logic_file(path: &Path) -> Result<()> {
    anyhow::ensure!(
        is_logic_file(path),
        "expected a file with the exact lowercase .logic extension: {}",
        path.display()
    );
    Ok(())
}
