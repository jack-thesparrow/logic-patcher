//! Test the core library against real `.logic` files from the assets directory.

use logic_patcher_core::{Pipeline, Source, StudentIdentity, extract_identity, read_binary};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets");
    let out_dir = PathBuf::from("/tmp/logic-patcher-test-output");

    println!(
        "Testing with real .logic files from: {}",
        assets_dir.display()
    );

    for entry in std::fs::read_dir(&assets_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().map_or(false, |e| e == "logic") {
            println!("\n--- Processing: {} ---", path.display());

            let data = read_binary(&path)?;
            println!("File size: {} bytes", data.len());

            match extract_identity(&data) {
                Ok(identity) => {
                    println!("Extracted: {} {}", identity.name, identity.roll);
                    println!("Full string: {}", identity.to_string());

                    let new_identity = StudentIdentity::new(
                        format!("PATCHED_{}", identity.name),
                        format!("NEW_{}", identity.roll),
                    );

                    let source = Source::files(vec![path.clone()]);
                    let pipeline = Pipeline::new(source, out_dir.clone(), new_identity)
                        .with_event_handler(|e| println!("{}", e.as_log_line()));

                    let summary = pipeline.run()?;
                    println!(
                        "Summary: changed={}, total={}, errors={}",
                        summary.changed, summary.total, summary.errors
                    );

                    let output_files: Vec<_> = std::fs::read_dir(&out_dir)?
                        .filter_map(|e| e.ok())
                        .filter(|e| e.path().extension().map_or(false, |ext| ext == "logic"))
                        .collect();

                    for out_file in output_files {
                        let out_data = read_binary(&out_file.path())?;
                        let patched_identity = extract_identity(&out_data)?;
                        println!(
                            "Patched output: {} {}",
                            patched_identity.name, patched_identity.roll
                        );
                        println!("Output size: {} bytes", out_data.len());
                    }
                }
                Err(e) => {
                    println!("Failed to extract identity: {}", e);
                }
            }
        }
    }

    Ok(())
}
