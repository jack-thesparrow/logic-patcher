//! Std-only micro-benchmarks for the patch pipeline (no criterion dep).
//!
//! Run: `cargo run --release -p logic-patcher-core --example bench_pipeline`
//!
//! Covers the three costs that matter: in-memory patch of one file,
//! a 100-file batch on the default parallel pool, and the same batch
//! sequentially. Numbers are for regression spotting, not publication.

use logic_patcher_core::{
    Pipeline, STRICT_ANCHOR, Source, StudentIdentity, TC_STRING, encode, patch,
    read_student_identity,
};
use std::time::Instant;

fn logic_bytes(raw_identity: &str, filler_len: usize) -> Vec<u8> {
    let payload = encode(raw_identity);
    let mut data = vec![0xAC, 0xED, 0x00, 0x05];
    data.extend(std::iter::repeat_n(0x42, filler_len));
    data.extend_from_slice(STRICT_ANCHOR);
    data.push(TC_STRING);
    data.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    data.extend_from_slice(&payload);
    data.extend(std::iter::repeat_n(0x43, filler_len));
    data
}

fn bench_in_memory() {
    let data = logic_bytes("Old Name OLD001", 4096);
    let parsed = read_student_identity(&data).expect("fixture parses");
    let start = Instant::now();
    let mut total_len = 0usize;
    for _ in 0..10_000 {
        let out = patch(&data, parsed.tag_offset, &parsed.raw, "New Name NEW001")
            .expect("patch succeeds");
        total_len += out.len();
    }
    let elapsed = start.elapsed();
    println!(
        "in-memory patch (8 KiB file): {:.2} µs/op ({} bytes total)",
        elapsed.as_secs_f64() * 1e6 / 10_000.0,
        total_len
    );
}

fn bench_batch(files: usize, parallel: bool, label: &str) {
    let root = std::env::temp_dir().join(format!(
        "logic-patcher-bench-{}-{}",
        std::process::id(),
        if parallel { "par" } else { "seq" }
    ));
    let input = root.join("in");
    let output = root.join("out");
    std::fs::create_dir_all(&input).expect("create input dir");
    for i in 0..files {
        std::fs::write(
            input.join(format!("f{i:03}.logic")),
            logic_bytes("Old Name OLD001", 1024),
        )
        .expect("write fixture");
    }

    let pipeline = Pipeline::new(
        Source::folder(input.clone()),
        output.clone(),
        StudentIdentity::new("New Name".into(), "NEW001".into()),
    )
    .with_parallel(parallel);
    let start = Instant::now();
    let summary = pipeline.run().expect("pipeline run");
    let elapsed = start.elapsed();
    assert_eq!(summary.changed, files);
    println!(
        "{label}: {} files in {:.2} ms ({:.1} µs/file)",
        files,
        elapsed.as_secs_f64() * 1e3,
        elapsed.as_secs_f64() * 1e6 / files as f64
    );
    let _ = std::fs::remove_dir_all(root);
}

fn main() {
    bench_in_memory();
    bench_batch(100, true, "batch parallel (default pool)");
    bench_batch(100, false, "batch sequential");
}
