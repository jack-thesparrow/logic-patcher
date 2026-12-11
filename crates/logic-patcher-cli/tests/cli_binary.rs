//! End-to-end tests for the `logic-patcher` binary contract: exit codes,
//! `--json` output shape, dry-run purity, and extract `--force` safety.
//! Library-level behaviour is covered in logic-patcher-core's own suites;
//! these tests pin only what a user (or script) observes from outside.

use logic_patcher_core::{STRICT_ANCHOR, TC_STRING, encode, read_binary, read_student_identity};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::tempdir;

const BIN: &str = env!("CARGO_BIN_EXE_logic-patcher");

/// Build a minimal `.logic`-shaped buffer: stream header junk, then the
/// strict anchor, then the TC_STRING tag, length, and MUTF-8 payload.
fn logic_bytes(raw_identity: &str) -> Vec<u8> {
    let payload = encode(raw_identity);
    let mut data = vec![0xAC, 0xED, 0x00, 0x05];
    data.extend_from_slice(STRICT_ANCHOR);
    data.push(TC_STRING);
    data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    data.extend_from_slice(&payload);
    data.extend_from_slice(&[0x70, 0x70]);
    data
}

fn write_logic(dir: &Path, name: &str, raw_identity: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, logic_bytes(raw_identity)).expect("write fixture");
    path
}

/// Run the binary with an empty XDG config home so a developer's real
/// `logic-patcher.toml` can never leak into a test.
fn run(hermetic_home: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .env("XDG_CONFIG_HOME", hermetic_home)
        .output()
        .expect("run logic-patcher binary")
}

fn identity_of(path: &Path) -> String {
    let data = read_binary(path).expect("read patched file");
    read_student_identity(&data)
        .expect("patched file parses")
        .raw
}

#[test]
fn inspect_json_reports_identity_and_offset() {
    let dir = tempdir().expect("tempdir");
    let file = write_logic(dir.path(), "a.logic", "Old Name OLD001");

    let out = run(dir.path(), &["inspect", file.to_str().unwrap(), "--json"]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let json: serde_json::Value =
        serde_json::from_slice(&out.stdout).expect("inspect --json emits JSON");
    assert_eq!(json["identity"], "Old Name OLD001");
    assert_eq!(json["payload_len"], 15);
    assert!(json["tag_offset"].as_u64().is_some());
}

#[test]
fn patch_writes_new_identity_and_leaves_input_untouched() {
    let dir = tempdir().expect("tempdir");
    let input = write_logic(dir.path(), "a.logic", "Old Name OLD001");
    let original = std::fs::read(&input).expect("read fixture");
    let out_dir = dir.path().join("out");

    let out = run(
        dir.path(),
        &[
            "--name",
            "New Name",
            "--roll",
            "NEW001",
            "-f",
            input.to_str().unwrap(),
            "--output",
            out_dir.to_str().unwrap(),
        ],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    assert_eq!(identity_of(&out_dir.join("a.logic")), "New Name NEW001");
    assert_eq!(std::fs::read(&input).expect("reread input"), original);
}

#[test]
fn idempotent_rerun_exits_zero() {
    let dir = tempdir().expect("tempdir");
    let input = write_logic(dir.path(), "a.logic", "New Name NEW001");

    let out = run(
        dir.path(),
        &[
            "--name",
            "New Name",
            "--roll",
            "NEW001",
            "-f",
            input.to_str().unwrap(),
            "--output",
            dir.path().join("out").to_str().unwrap(),
        ],
    );
    assert!(
        out.status.success(),
        "already-current run must exit 0, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn dry_run_writes_no_output_file() {
    let dir = tempdir().expect("tempdir");
    let input = write_logic(dir.path(), "a.logic", "Old Name OLD001");
    let out_dir = dir.path().join("out");

    let out = run(
        dir.path(),
        &[
            "--name",
            "New Name",
            "--roll",
            "NEW001",
            "-f",
            input.to_str().unwrap(),
            "--output",
            out_dir.to_str().unwrap(),
            "--dry-run",
        ],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !out_dir.join("a.logic").exists(),
        "dry-run must not write the output file"
    );
}

#[test]
fn extract_refuses_nonempty_dir_without_force() {
    let dir = tempdir().expect("tempdir");
    let target = dir.path().join("assets");
    std::fs::create_dir_all(&target).expect("create target");
    let keep = target.join("keep.txt");
    std::fs::write(&keep, b"precious").expect("write sentinel");

    let out = run(
        dir.path(),
        &[
            "extract",
            "--output",
            target.to_str().unwrap(),
            "--name",
            "New Name",
            "--roll",
            "NEW001",
        ],
    );
    assert!(
        !out.status.success(),
        "extract into non-empty dir must fail"
    );
    assert_eq!(
        std::fs::read(&keep).expect("sentinel survives"),
        b"precious"
    );

    let out = run(
        dir.path(),
        &[
            "extract",
            "--output",
            target.to_str().unwrap(),
            "--name",
            "New Name",
            "--roll",
            "NEW001",
            "--force",
        ],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!keep.exists(), "--force replaces the directory contents");
}

#[test]
fn verify_subcommand_accepts_match_and_rejects_mismatch() {
    let dir = tempdir().expect("tempdir");
    let file = write_logic(dir.path(), "a.logic", "New Name NEW001");

    let ok = run(
        dir.path(),
        &[
            "verify",
            file.to_str().unwrap(),
            "-n",
            "New Name",
            "-r",
            "NEW001",
        ],
    );
    assert!(
        ok.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&ok.stderr)
    );

    let bad = run(
        dir.path(),
        &[
            "verify",
            file.to_str().unwrap(),
            "-n",
            "New Name",
            "-r",
            "WRONG1",
        ],
    );
    assert!(
        !bad.status.success(),
        "mismatched roll must fail verification"
    );
}
