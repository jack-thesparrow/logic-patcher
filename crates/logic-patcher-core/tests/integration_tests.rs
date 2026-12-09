//! Integration tests for logic-patcher.
//!
//! These tests use real `.logic` files from the assets directory and verify
//! the complete pipeline behavior against golden outputs.

use logic_patcher_core::{
    FolderConfig, Pipeline, Source, StudentIdentity, read_binary, read_student_identity,
};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn assets_dir() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let assets = manifest_dir.join("..").join("..").join("assets");
    // Canonicalize to resolve symlinks and relative paths
    assets.canonicalize().unwrap_or(assets)
}

/// Copy a fixture file to a temp directory and return its path.
/// Only the filename is used (directory structure is not preserved).
fn copy_fixture(name: &str, dest_dir: impl AsRef<Path>) -> PathBuf {
    let src = assets_dir().join(name);
    let filename = Path::new(name).file_name().unwrap();
    let dst = dest_dir.as_ref().join(filename);
    fs::copy(&src, &dst).unwrap();
    dst
}

/// Copy a fixture file to a specific destination path.
fn copy_fixture_to(name: &str, dest_path: impl AsRef<Path>) -> PathBuf {
    let src = assets_dir().join(name);
    let dest = dest_path.as_ref();
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::copy(&src, dest).unwrap();
    dest.to_path_buf()
}

#[test]
fn integration_patches_real_logic_file() {
    let input = tempdir().unwrap();
    let output = tempdir().unwrap();

    // Copy a real .logic file from assets
    let copied = copy_fixture("exp 1/carry_look_ahead_adder.logic", input.path());
    eprintln!("Copied to: {}", copied.display());
    eprintln!(
        "Input dir contents: {:?}",
        std::fs::read_dir(input.path()).unwrap().collect::<Vec<_>>()
    );

    let source = Source::folder_with_config(
        input.path(),
        FolderConfig {
            recursive: false,
            follow_symlinks: false,
        },
    );
    let files = source.collect().unwrap();
    eprintln!("Files collected: {:?}", files);

    let pipeline = Pipeline::new(
        source,
        output.path().to_path_buf(),
        StudentIdentity::new("Rahul Tudu".into(), "BT24CS001".into()),
    );
    let outcomes = pipeline.run_with_outcomes().unwrap();

    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].is_changed());

    // Verify the output file has the new identity
    let out_file = output.path().join("carry_look_ahead_adder.logic");
    let data = read_binary(&out_file).unwrap();
    let parsed = read_student_identity(&data).unwrap();
    assert_eq!(parsed.raw, "Rahul Tudu BT24CS001");
}

#[test]
fn integration_preserves_other_bytes() {
    let input = tempdir().unwrap();
    let output = tempdir().unwrap();

    copy_fixture("exp 1/carry_look_ahead_adder.logic", input.path());

    // Read original file
    let orig_file = input.path().join("carry_look_ahead_adder.logic");
    let orig_data = read_binary(&orig_file).unwrap();

    let pipeline = Pipeline::new(
        Source::folder_with_config(
            input.path(),
            FolderConfig {
                recursive: false,
                follow_symlinks: false,
            },
        ),
        output.path().to_path_buf(),
        StudentIdentity::new("Test Name".into(), "BT24CS999".into()),
    );
    pipeline.run().unwrap();

    // Read patched file
    let out_file = output.path().join("carry_look_ahead_adder.logic");
    let patched_data = read_binary(&out_file).unwrap();

    // Find the anchor in both files
    let anchor = logic_patcher_core::format::anchor::STRICT_ANCHOR;
    let orig_anchor_pos = orig_data.windows(anchor.len()).position(|w| w == anchor);
    let patched_anchor_pos = patched_data.windows(anchor.len()).position(|w| w == anchor);

    assert!(orig_anchor_pos.is_some());
    assert!(patched_anchor_pos.is_some());

    // The anchor position should be the same
    assert_eq!(orig_anchor_pos, patched_anchor_pos);

    // Bytes before anchor should be identical
    let anchor_pos = orig_anchor_pos.unwrap();
    assert_eq!(&orig_data[..anchor_pos], &patched_data[..anchor_pos]);

    // Bytes after the patched string should be identical
    let orig_parsed = read_student_identity(&orig_data).unwrap();
    let patched_parsed = read_student_identity(&patched_data).unwrap();

    let orig_payload_end = orig_parsed.payload_start + orig_parsed.payload_len;
    let patched_payload_end = patched_parsed.payload_start + patched_parsed.payload_len;

    assert_eq!(
        &orig_data[orig_payload_end..],
        &patched_data[patched_payload_end..]
    );
}

#[test]
fn integration_idempotent_patching() {
    let input = tempdir().unwrap();
    let output = tempdir().unwrap();

    copy_fixture("exp 1/carry_look_ahead_adder.logic", input.path());

    // First patch
    let pipeline1 = Pipeline::new(
        Source::folder_with_config(
            input.path(),
            FolderConfig {
                recursive: false,
                follow_symlinks: false,
            },
        ),
        output.path().to_path_buf(),
        StudentIdentity::new("Test Name".into(), "BT24CS999".into()),
    );
    let outcomes1 = pipeline1.run_with_outcomes().unwrap();
    assert!(outcomes1[0].is_changed());

    // Second patch with same identity (should be idempotent)
    let pipeline2 = Pipeline::new(
        Source::folder_with_config(
            output.path(),
            FolderConfig {
                recursive: false,
                follow_symlinks: false,
            },
        ),
        output.path().join("out2"),
        StudentIdentity::new("Test Name".into(), "BT24CS999".into()),
    );
    let outcomes2 = pipeline2.run_with_outcomes().unwrap();
    assert!(outcomes2[0].is_skipped()); // AlreadyCurrent
}

#[test]
fn integration_collision_resolution() {
    let input = tempdir().unwrap();
    let output = tempdir().unwrap();

    // Create two files with same name in different subdirs
    let subdir1 = input.path().join("sub1");
    let subdir2 = input.path().join("sub2");
    fs::create_dir_all(&subdir1).unwrap();
    fs::create_dir_all(&subdir2).unwrap();

    copy_fixture_to(
        "exp 1/carry_look_ahead_adder.logic",
        subdir1.join("same.logic"),
    );
    copy_fixture_to("exp 2/ripple_carry_adder.logic", subdir2.join("same.logic"));

    // Process with flat output (no preserve_structure)
    let pipeline = Pipeline::new(
        Source::folder_with_config(
            input.path(),
            FolderConfig {
                recursive: true,
                follow_symlinks: false,
            },
        ),
        output.path().to_path_buf(),
        StudentIdentity::new("Test Name".into(), "BT24CS999".into()),
    );
    let outcomes = pipeline.run_with_outcomes().unwrap();

    assert_eq!(outcomes.len(), 2);
    // Both should be patched with different output names
    let names: Vec<_> = outcomes
        .iter()
        .map(|o| {
            o.destination()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_string()
        })
        .collect();
    assert!(names.contains(&"same.logic".to_string()));
    assert!(
        names
            .iter()
            .any(|n| n.starts_with("same_") && n.ends_with(".logic"))
    );
}

#[test]
fn integration_preserve_structure() {
    let input = tempdir().unwrap();
    let output = tempdir().unwrap();

    let subdir = input.path().join("nested");
    fs::create_dir_all(&subdir).unwrap();

    copy_fixture_to(
        "exp 1/carry_look_ahead_adder.logic",
        input.path().join("top.logic"),
    );
    copy_fixture_to(
        "exp 2/ripple_carry_adder.logic",
        subdir.join("nested.logic"),
    );

    let pipeline = Pipeline::new(
        Source::folder_with_config(
            input.path(),
            FolderConfig {
                recursive: true,
                follow_symlinks: false,
            },
        ),
        output.path().to_path_buf(),
        StudentIdentity::new("Test Name".into(), "BT24CS999".into()),
    )
    .with_preserve_structure(true, Some(input.path().to_path_buf()));

    let outcomes = pipeline.run_with_outcomes().unwrap();

    assert_eq!(outcomes.len(), 2);
    let paths: Vec<_> = outcomes
        .iter()
        .map(|o| o.destination().unwrap().clone())
        .collect();
    assert!(paths.iter().any(|p| p.ends_with("top.logic")));
    assert!(
        paths
            .iter()
            .any(|p| p.to_string_lossy().ends_with("nested/nested.logic")
                || p.to_string_lossy().ends_with("nested\\nested.logic"))
    );
}

#[test]
fn integration_symlink_rejection() {
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let input = tempdir().unwrap();
        let output = tempdir().unwrap();

        copy_fixture_to(
            "exp 1/carry_look_ahead_adder.logic",
            input.path().join("real.logic"),
        );

        // Create a symlink to a file outside the input directory
        let target = tempdir().unwrap();
        copy_fixture_to(
            "exp 2/ripple_carry_adder.logic",
            target.path().join("target.logic"),
        );
        symlink(
            target.path().join("target.logic"),
            input.path().join("link.logic"),
        )
        .unwrap();

        // Default: reject symlinks
        let pipeline = Pipeline::new(
            Source::folder_with_config(
                input.path(),
                FolderConfig {
                    recursive: false,
                    follow_symlinks: false,
                },
            ),
            output.path().to_path_buf(),
            StudentIdentity::new("Test Name".into(), "BT24CS999".into()),
        );
        let outcomes = pipeline.run_with_outcomes().unwrap();

        // Only real.logic should be processed
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].source().ends_with("real.logic"));
    }
}

#[test]
fn integration_symlink_following() {
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let input = tempdir().unwrap();
        let output = tempdir().unwrap();

        copy_fixture_to(
            "exp 1/carry_look_ahead_adder.logic",
            input.path().join("real.logic"),
        );

        let target = tempdir().unwrap();
        copy_fixture_to(
            "exp 2/ripple_carry_adder.logic",
            target.path().join("target.logic"),
        );
        symlink(
            target.path().join("target.logic"),
            input.path().join("link.logic"),
        )
        .unwrap();

        // With follow_symlinks: true
        let pipeline = Pipeline::new(
            Source::folder_with_config(
                input.path(),
                FolderConfig {
                    recursive: false,
                    follow_symlinks: true,
                },
            ),
            output.path().to_path_buf(),
            StudentIdentity::new("Test Name".into(), "BT24CS999".into()),
        );
        let outcomes = pipeline.run_with_outcomes().unwrap();

        // Both should be processed
        assert_eq!(outcomes.len(), 2);
    }
}

#[test]
fn integration_in_place_with_backup() {
    let input = tempdir().unwrap();

    copy_fixture_to(
        "exp 1/carry_look_ahead_adder.logic",
        input.path().join("test.logic"),
    );

    // Read original
    let orig_file = input.path().join("test.logic");
    let orig_data = read_binary(&orig_file).unwrap();
    let orig_parsed = read_student_identity(&orig_data).unwrap();

    // Run in-place
    let pipeline = Pipeline::new(
        Source::folder_with_config(
            input.path(),
            FolderConfig {
                recursive: false,
                follow_symlinks: false,
            },
        ),
        input.path().to_path_buf(), // ignored for in-place
        StudentIdentity::new("Test Name".into(), "BT24CS999".into()),
    )
    .with_in_place(true, None, true); // force = true to skip prompt

    let outcomes = pipeline.run_with_outcomes().unwrap();

    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].is_changed());

    // Check backup was created
    let entries: Vec<_> = fs::read_dir(input.path()).unwrap().collect();
    let bak_files: Vec<_> = entries
        .iter()
        .filter_map(|e| e.as_ref().ok())
        .filter(|e| e.path().extension().map(|x| x == "bak").unwrap_or(false))
        .collect();
    assert_eq!(bak_files.len(), 1);

    // Check file was patched
    let patched_data = read_binary(&orig_file).unwrap();
    let patched_parsed = read_student_identity(&patched_data).unwrap();
    assert_eq!(patched_parsed.raw, "Test Name BT24CS999");

    // Check backup has original content
    let bak_path = &bak_files[0].path();
    let bak_data = read_binary(bak_path).unwrap();
    let bak_parsed = read_student_identity(&bak_data).unwrap();
    assert_eq!(bak_parsed.raw, orig_parsed.raw);
}

#[test]
fn integration_output_dir_pruning() {
    let input = tempdir().unwrap();
    let output = tempdir().unwrap();

    copy_fixture_to(
        "exp 1/carry_look_ahead_adder.logic",
        input.path().join("test.logic"),
    );

    // Create a nested replaced_output directory with a .logic file
    let stale = input.path().join("replaced_output");
    fs::create_dir_all(&stale).unwrap();
    copy_fixture_to("exp 2/ripple_carry_adder.logic", stale.join("stale.logic"));

    let pipeline = Pipeline::new(
        Source::folder_with_config(
            input.path(),
            FolderConfig {
                recursive: true,
                follow_symlinks: false,
            },
        ),
        output.path().to_path_buf(),
        StudentIdentity::new("Test Name".into(), "BT24CS999".into()),
    );
    let outcomes = pipeline.run_with_outcomes().unwrap();

    // Only test.logic should be processed, not stale.logic
    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].source().ends_with("test.logic"));
}

#[test]
fn integration_lowercase_logic_extension_only() {
    let input = tempdir().unwrap();
    let output = tempdir().unwrap();

    // Create files with different case extensions
    let file_lower = input.path().join("test.logic");
    let file_upper = input.path().join("test.LOGIC");
    let file_mixed = input.path().join("test.Logic");

    fs::write(&file_lower, b"dummy").unwrap();
    fs::write(&file_upper, b"dummy").unwrap();
    fs::write(&file_mixed, b"dummy").unwrap();

    // Need valid .logic files - create minimal valid ones
    use logic_patcher_core::format::anchor::ANCHOR_PREFIX;
    use logic_patcher_core::format::tags::{TC_NULL, TC_STRING};
    use logic_patcher_core::mutf8::encode;
    let payload = encode("Old Name BT24CS001");
    let mut data = Vec::with_capacity(ANCHOR_PREFIX.len() + 6 + 3 + payload.len());
    data.extend_from_slice(ANCHOR_PREFIX);
    data.extend_from_slice(&[TC_NULL; 6]);
    data.push(TC_STRING);
    data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    data.extend_from_slice(&payload);

    fs::write(&file_lower, &data).unwrap();
    fs::write(&file_upper, &data).unwrap();
    fs::write(&file_mixed, &data).unwrap();

    let pipeline = Pipeline::new(
        Source::folder_with_config(
            input.path(),
            FolderConfig {
                recursive: false,
                follow_symlinks: false,
            },
        ),
        output.path().to_path_buf(),
        StudentIdentity::new("Test Name".into(), "BT24CS999".into()),
    );
    let outcomes = pipeline.run_with_outcomes().unwrap();

    // Only lowercase .logic should be processed
    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].source().ends_with("test.logic"));
}

#[test]
fn integration_multiple_anchors_first_only() {
    let input = tempdir().unwrap();
    let output = tempdir().unwrap();

    // Create a file with two anchor sequences - should use first one
    use logic_patcher_core::format::anchor::ANCHOR_PREFIX;
    use logic_patcher_core::format::tags::{TC_NULL, TC_STRING};
    use logic_patcher_core::mutf8::encode;

    let payload1 = encode("First Name BT24CS001");
    let payload2 = encode("Second Name BT24CS002");

    let mut data = Vec::new();
    // First anchor + payload
    data.extend_from_slice(ANCHOR_PREFIX);
    data.extend_from_slice(&[TC_NULL; 6]);
    data.push(TC_STRING);
    data.extend_from_slice(&(payload1.len() as u16).to_be_bytes());
    data.extend_from_slice(&payload1);
    // Second anchor + payload
    data.extend_from_slice(ANCHOR_PREFIX);
    data.extend_from_slice(&[TC_NULL; 6]);
    data.push(TC_STRING);
    data.extend_from_slice(&(payload2.len() as u16).to_be_bytes());
    data.extend_from_slice(&payload2);

    fs::write(input.path().join("double_anchor.logic"), &data).unwrap();

    let pipeline = Pipeline::new(
        Source::folder_with_config(
            input.path(),
            FolderConfig {
                recursive: false,
                follow_symlinks: false,
            },
        ),
        output.path().to_path_buf(),
        StudentIdentity::new("New Name".into(), "BT24CS999".into()),
    );
    let outcomes = pipeline.run_with_outcomes().unwrap();

    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].is_changed());

    // Verify the first anchor was patched (the one that appears first in file)
    let out_file = output.path().join("double_anchor.logic");
    let patched_data = read_binary(&out_file).unwrap();
    let parsed = read_student_identity(&patched_data).unwrap();
    assert_eq!(parsed.raw, "New Name BT24CS999");
}

#[test]
fn integration_unicode_names() {
    let input = tempdir().unwrap();
    let output = tempdir().unwrap();

    // Create a logic file with Unicode name
    use logic_patcher_core::format::anchor::ANCHOR_PREFIX;
    use logic_patcher_core::format::tags::{TC_NULL, TC_STRING};
    use logic_patcher_core::mutf8::encode;

    let payload = encode("José María BT24CS001");
    let mut data = Vec::with_capacity(ANCHOR_PREFIX.len() + 6 + 3 + payload.len());
    data.extend_from_slice(ANCHOR_PREFIX);
    data.extend_from_slice(&[TC_NULL; 6]);
    data.push(TC_STRING);
    data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    data.extend_from_slice(&payload);

    fs::write(input.path().join("unicode.logic"), &data).unwrap();

    let pipeline = Pipeline::new(
        Source::folder_with_config(
            input.path(),
            FolderConfig {
                recursive: false,
                follow_symlinks: false,
            },
        ),
        output.path().to_path_buf(),
        StudentIdentity::new("José María".into(), "BT24CS999".into()),
    );
    let outcomes = pipeline.run_with_outcomes().unwrap();

    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].is_changed());

    // Verify Unicode preserved correctly
    let out_file = output.path().join("unicode.logic");
    let patched_data = read_binary(&out_file).unwrap();
    let parsed = read_student_identity(&patched_data).unwrap();
    assert_eq!(parsed.raw, "José María BT24CS999");
}

#[test]
fn integration_supplementary_chars() {
    let input = tempdir().unwrap();
    let output = tempdir().unwrap();

    // Create a logic file with supplementary Unicode (emoji)
    use logic_patcher_core::format::anchor::ANCHOR_PREFIX;
    use logic_patcher_core::format::tags::{TC_NULL, TC_STRING};
    use logic_patcher_core::mutf8::encode;

    let payload = encode("Student 😀 BT24CS001");
    let mut data = Vec::with_capacity(ANCHOR_PREFIX.len() + 6 + 3 + payload.len());
    data.extend_from_slice(ANCHOR_PREFIX);
    data.extend_from_slice(&[TC_NULL; 6]);
    data.push(TC_STRING);
    data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    data.extend_from_slice(&payload);

    fs::write(input.path().join("emoji.logic"), &data).unwrap();

    let pipeline = Pipeline::new(
        Source::folder_with_config(
            input.path(),
            FolderConfig {
                recursive: false,
                follow_symlinks: false,
            },
        ),
        output.path().to_path_buf(),
        StudentIdentity::new("Student 😀".into(), "BT24CS999".into()),
    );
    let outcomes = pipeline.run_with_outcomes().unwrap();

    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].is_changed());

    let out_file = output.path().join("emoji.logic");
    let patched_data = read_binary(&out_file).unwrap();
    let parsed = read_student_identity(&patched_data).unwrap();
    assert_eq!(parsed.raw, "Student 😀 BT24CS999");
}

#[test]
fn integration_long_name_validation() {
    let input = tempdir().unwrap();
    let output = tempdir().unwrap();

    // Create a valid logic file first
    use logic_patcher_core::format::anchor::ANCHOR_PREFIX;
    use logic_patcher_core::format::tags::{TC_NULL, TC_STRING};
    use logic_patcher_core::mutf8::encode;

    let payload = encode("Old Name BT24CS001");
    let mut data = Vec::with_capacity(ANCHOR_PREFIX.len() + 6 + 3 + payload.len());
    data.extend_from_slice(ANCHOR_PREFIX);
    data.extend_from_slice(&[TC_NULL; 6]);
    data.push(TC_STRING);
    data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    data.extend_from_slice(&payload);
    fs::write(input.path().join("test.logic"), &data).unwrap();

    // Try to patch with a name that exceeds MUTF-8 limit (65535 bytes)
    let long_name = "A".repeat(70000);
    let identity = StudentIdentity::new(long_name, "BT24CS999".into());

    let pipeline = Pipeline::new(
        Source::folder_with_config(
            input.path(),
            FolderConfig {
                recursive: false,
                follow_symlinks: false,
            },
        ),
        output.path().to_path_buf(),
        identity,
    );
    let outcomes = pipeline.run_with_outcomes().unwrap();

    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].is_failed());
}
