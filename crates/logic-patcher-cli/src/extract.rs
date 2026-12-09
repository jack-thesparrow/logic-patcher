use anyhow::{Context, Result};
use include_dir::{include_dir, Dir};
use logic_patcher_core::{Pipeline, Source, StudentIdentity};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

static ASSETS_DIR: include_dir::Dir = include_dir!("$CARGO_MANIFEST_DIR/../../assets");

pub struct ExtractConfig {
    pub output_dir: PathBuf,
    pub name: String,
    pub roll: String,
    pub dry_run: bool,
    pub interactive: bool,
}

pub struct ExtractResult {
    pub extracted: usize,
    pub patched: usize,
    pub errors: usize,
    pub elapsed_ms: u64,
}

pub fn run_extract(config: ExtractConfig) -> Result<ExtractResult> {
    let start = Instant::now();

    // Debug: list all embedded assets
    eprintln!("[DEBUG] Embedded assets:");
    for entry in ASSETS_DIR.entries() {
        eprintln!("[DEBUG]   {}", entry.path().display());
    }

    // Determine output directory
    let output_dir = if config.output_dir.as_os_str().is_empty() {
        std::env::current_dir()?.join("logic-patcher-assets")
    } else {
        config.output_dir.clone()
    };

    println!("[..] Extracting assets to: {}", output_dir.display());

    // Remove existing output directory if it exists
    if output_dir.exists() {
        println!("[..] Removing existing output directory");
        fs::remove_dir_all(&output_dir).context("Failed to remove existing output directory")?;
    }

    // Create output directory
    fs::create_dir_all(&output_dir).context("Failed to create output directory")?;

    // Extract all assets
    let mut extracted_count = 0;
    let mut errors = Vec::new();

    extract_dir(&ASSETS_DIR, &output_dir, &Path::new(""), &mut extracted_count, &mut errors)?;

    if extracted_count == 0 {
        anyhow::bail!("No assets found to extract");
    }

    println!("[..] Extracted {} files", extracted_count);

    if config.dry_run {
        println!("[..] Dry run: skipping patch phase");
        return Ok(ExtractResult {
            extracted: extracted_count,
            patched: 0,
            errors: 0,
            elapsed_ms: start.elapsed().as_millis() as u64,
        });
    }

    // Prompt for name/roll if not provided
    let name = if config.interactive && config.name.is_empty() {
        prompt_input("Enter student name")?
    } else {
        config.name.clone()
    };

    let roll = if config.interactive && config.roll.is_empty() {
        prompt_input("Enter roll number")?
    } else {
        config.roll.clone()
    };

    if name.is_empty() || roll.is_empty() {
        anyhow::bail!("Name and roll number are required");
    }

    // Validate identity
    let identity = StudentIdentity::new(name, roll);
    identity.validate().context("Invalid identity")?;

    println!("[..] Starting patch phase for {} files", extracted_count);

    // Run pipeline on extracted files
    let source = Source::folder(&output_dir, true);
    let identity = StudentIdentity::new(config.name, config.roll);

    let pipeline = Pipeline::new(source, output_dir.clone(), identity)
        .with_event_handler(|e| println!("{}", e.as_log_line()))
        .with_parallel(true);

    let summary = pipeline.run().context("Pipeline failed")?;

    let elapsed_ms = start.elapsed().as_millis() as u64;

    println!(
        "\n[..] Done. Extracted: {}, Patched: {}, Errors: {} in {}ms",
        extracted_count, summary.changed, summary.errors, elapsed_ms
    );

    Ok(ExtractResult {
        extracted: extracted_count,
        patched: summary.changed,
        errors: summary.errors,
        elapsed_ms,
    })
}

fn extract_dir(dir: &Dir, output_base: &Path, dir_base_path: &Path, count: &mut usize, errors: &mut Vec<String>) -> Result<()> {
    for entry in dir.entries() {
        let full_rel_path = entry.path();
        // Compute path relative to the current directory's base path
        let rel_to_dir = full_rel_path.strip_prefix(dir_base_path).unwrap_or(&full_rel_path);
        
        // Only process direct children of the current directory
        if rel_to_dir.components().count() != 1 {
            continue;
        }
        
        let output_path = output_base.join(rel_to_dir);

        eprintln!("[DEBUG] full_rel_path={}, dir_base_path={}, rel_to_dir={}, output_path={}", 
                  full_rel_path.display(), dir_base_path.display(), rel_to_dir.display(), output_path.display());

        if let Some(subdir) = entry.as_dir() {
            fs::create_dir_all(&output_path)
                .with_context(|| format!("Failed to create directory: {}", output_path.display()))?;
            // Recursively extract subdirectory
            extract_dir(subdir, &output_path, &full_rel_path, count, errors)?;
        } else if let Some(file) = entry.as_file() {
            if let Some(parent) = output_path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("Failed to create parent directory: {}", parent.display()))?;
            }
            fs::write(&output_path, file.contents())
                .with_context(|| format!("Failed to write file: {}", output_path.display()))?;
            *count += 1;
        } else {
            errors.push(format!("Failed to read file contents: {}", full_rel_path.display()));
        }
    }
    Ok(())
}

fn prompt_input(prompt: &str) -> Result<String> {
    if !atty::is(atty::Stream::Stdin) {
        anyhow::bail!("Interactive input required but stdin is not a TTY");
    }

    print!("{}: ", prompt);
    io::stdout().flush().context("Failed to flush stdout")?;

    let mut input = String::new();
    io::stdin().read_line(&mut input).context("Failed to read input")?;

    let input = input.trim().to_string();
    if input.is_empty() {
        anyhow::bail!("Input cannot be empty");
    }
    Ok(input)
}