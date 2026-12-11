//! Shared fixtures for unit tests: building synthetic `.logic` files.

use crate::format::anchor::ANCHOR_PREFIX;
use crate::format::tags::{TC_NULL, TC_STRING};
use crate::mutf8::encode;
use std::fs;
use std::path::{Path, PathBuf};

/// Build a minimal valid `.logic` file's bytes with `raw` as the identity
/// string (already in `"name roll"` form).
pub(crate) fn logic_bytes(raw: &str) -> Vec<u8> {
    let payload = encode(raw);
    let mut data = Vec::with_capacity(ANCHOR_PREFIX.len() + 6 + 3 + payload.len());
    data.extend_from_slice(ANCHOR_PREFIX);
    data.extend_from_slice(&[TC_NULL; 6]);
    data.push(TC_STRING);
    data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    data.extend_from_slice(&payload);
    data
}

/// Write a synthetic `.logic` file with identity `"{name} {roll}"` into
/// `dir`, returning its path.
pub(crate) fn logic_file(dir: &Path, name: &str, roll: &str) -> PathBuf {
    let raw = format!("{name} {roll}");
    let file = dir.join(format!("{}_{}.logic", name, roll));
    fs::write(&file, logic_bytes(&raw)).unwrap();
    file
}
