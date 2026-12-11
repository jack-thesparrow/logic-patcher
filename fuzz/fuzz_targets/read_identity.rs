#![no_main]

use libfuzzer_sys::fuzz_target;
use logic_patcher_core::{decode, patch, read_student_identity};

fuzz_target!(|data: &[u8]| {
    // The invariant under test: arbitrary/malformed input yields Ok or Err,
    // never a panic or out-of-bounds slice, across the whole parse path a
    // hostile .logic file would travel.
    let _ = decode(data);
    if let Ok(parsed) = read_student_identity(data) {
        let _ = patch(data, parsed.tag_offset, &parsed.raw, "Fuzz Name FuzzRoll");
    }
});
