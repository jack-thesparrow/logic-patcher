use anyhow::{Context, Result};
use std::path::Path;
use std::process::Command;
use std::time::Instant;
use tempfile::TempDir;
use walkdir::WalkDir;

use crate::divergences::DivergenceRules;
use crate::report::ComparisonReport;

/// Run Python implementation on a single file.
pub fn run_python(
    _python_cmd: &str,
    input_file: &Path,
    output_dir: &Path,
    name: &str,
    roll: &str,
) -> Result<(Vec<u8>, String)> {
    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg(format!(
            "python3 -m logic_patcher -n {} -r {} -f {} -o {} 2>&1",
            shell_escape(name),
            shell_escape(roll),
            shell_escape(input_file.to_str().unwrap()),
            shell_escape(output_dir.to_str().unwrap())
        ))
        .current_dir("/home/rahul/.projects/logic-patcher");

    let output = cmd.output().context("Failed to run Python command")?;
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    let _output_file = output_dir.join(input_file.file_name().unwrap());
    let output_bytes = if _output_file.exists() {
        std::fs::read(&_output_file).context("Failed to read Python output")?
    } else {
        Vec::new()
    };

    Ok((output_bytes, stderr))
}

/// Run Rust implementation on a single file.
pub fn run_rust(
    input_file: &Path,
    output_dir: &Path,
    name: &str,
    roll: &str,
) -> Result<(Vec<u8>, Option<String>)> {
    let _output_file = output_dir.join(input_file.file_name().unwrap());
    let source = logic_patcher_core::Source::files(vec![input_file.to_path_buf()]);
    let identity = logic_patcher_core::StudentIdentity::new(name.to_string(), roll.to_string());

    let pipeline = logic_patcher_core::Pipeline::new(source, output_dir.to_path_buf(), identity);
    let summary = pipeline.run().map_err(|e| anyhow::anyhow!(e.to_string()))?;

    let output_file = output_dir.join(input_file.file_name().unwrap());
    let output_bytes = if output_file.exists() {
        std::fs::read(&output_file).context("Failed to read Rust output")?
    } else {
        Vec::new()
    };

    let error = if summary.errors > 0 {
        Some(format!("Rust pipeline errors: {}", summary.errors))
    } else {
        None
    };

    Ok((output_bytes, error))
}

/// Run harness on a directory of .logic files.
pub fn run_harness(
    input_dir: &Path,
    _python_cmd: &str,
    name: &str,
    roll: &str,
    output_json: bool,
) -> Result<ComparisonReport> {
    let start = Instant::now();
    let temp_dir = TempDir::new().context("Failed to create temp dir")?;
    let python_out_dir = temp_dir.path().join("python_out");
    let rust_out_dir = temp_dir.path().join("rust_out");
    std::fs::create_dir_all(&python_out_dir)?;
    std::fs::create_dir_all(&rust_out_dir)?;

    // Find all .logic files
    let mut files = Vec::new();
    for entry in WalkDir::new(input_dir).into_iter().filter_map(Result::ok) {
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|e| e == "logic") {
            files.push(path.to_path_buf());
        }
    }

    if files.is_empty() {
        anyhow::bail!("No .logic files found in input directory");
    }

    let mut results = Vec::new();

    for file in &files {
        // Run Python
        let (py_out, py_stderr) = run_python(
            "python3 -m logic_patcher",
            file,
            &python_out_dir,
            name,
            roll,
        )?;

        // Run Rust
        let (rs_out, rs_error) = run_rust(file, &rust_out_dir, name, roll)?;

        // Classify
        let result = DivergenceRules::classify(&py_out, &rs_out, &py_stderr, rs_error.as_deref());

        results.push((
            file.file_name().unwrap().to_string_lossy().to_string(),
            result,
        ));
    }

    let _elapsed_ms = start.elapsed().as_millis() as u64;

    // Generate report
    let mut report = ComparisonReport::from_results(results, 0);
    report.elapsed_ms = start.elapsed().as_millis() as u64;

    if output_json {
        println!("{}", report.to_json());
    } else {
        report.print_summary();
    }

    Ok(report)
}

fn shell_escape(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
    {
        return s.to_string();
    }
    let mut escaped = String::new();
    escaped.push('\'');
    for c in s.chars() {
        if c == '\'' {
            escaped.push_str("'\\''");
        } else {
            escaped.push(c);
        }
    }
    escaped.push('\'');
    escaped
}
