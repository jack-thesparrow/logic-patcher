#![no_main]

use libfuzzer_sys::fuzz_target;
use logic_patcher_core::{
    decode, find_identity_labels, patch, patch_semantic, read_student_identity,
};

fuzz_target!(|data: &[u8]| {
    // The invariant under test: arbitrary/malformed input yields Ok or Err,
    // never a panic or out-of-bounds slice, across the whole parse path a
    // hostile .logic file would travel — anchor scan and semantic parser
    // alike, including the semantic patch + reparse-verify round trip.
    let _ = decode(data);
    if let Ok(parsed) = read_student_identity(data) {
        let _ = patch(data, parsed.tag_offset, &parsed.raw, "Fuzz Name FuzzRoll");
    }
    if let Ok(scan) = find_identity_labels(data) {
        let _ = patch_semantic(data, &scan, "Fuzz Name FuzzRoll", false);
        let _ = patch_semantic(data, &scan, "Fuzz Name FuzzRoll", true);
    }
});
