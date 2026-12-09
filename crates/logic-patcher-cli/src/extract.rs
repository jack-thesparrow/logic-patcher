use anyhow::{Context, Result};
use include_dir::{Dir, include_dir};
use logic_patcher_core::{FolderConfig, Pipeline, Source, StudentIdentity};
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

#[allow(dead_code)]
pub struct ExtractResult {
    pub extracted: usize,
    pub patched: usize,
    pub errors: usize,
    pub elapsed_ms: u64,
}

pub fn run_extract(config: ExtractConfig) -> Result<ExtractResult> {
    let start = Instant::now();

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
    extract_dir(
        &ASSETS_DIR,
        &output_dir,
        Path::new(""),
        &mut extracted_count,
    )?;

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
    let folder_config = FolderConfig {
        recursive: true,
        follow_symlinks: false,
    };
    let source = Source::folder_with_config(&output_dir, folder_config);
    let identity = StudentIdentity::new(config.name, config.roll);

    let pipeline = Pipeline::new(source, output_dir.clone(), identity)
        .with_event_handler(|e| println!("{}", e.as_log_line()))
        .with_parallel(true)
        .with_preserve_structure(true, Some(output_dir.clone()));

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

fn dir_has_logic_files(dir: &Dir) -> bool {
    dir.files()
        .any(|f| logic_patcher_core::is_logic_file(f.path()))
        || dir.dirs().any(dir_has_logic_files)
}

fn extract_dir(
    dir: &Dir,
    output_base: &Path,
    dir_base_path: &Path,
    count: &mut usize,
) -> Result<()> {
    for entry in dir.entries() {
        let full_rel_path = entry.path();
        let rel_to_dir = full_rel_path
            .strip_prefix(dir_base_path)
            .unwrap_or(full_rel_path);
        let output_path = output_base.join(rel_to_dir);

        if let Some(subdir) = entry.as_dir() {
            if !dir_has_logic_files(subdir) {
                continue;
            }
            fs::create_dir_all(&output_path).with_context(|| {
                format!("Failed to create directory: {}", output_path.display())
            })?;
            extract_dir(subdir, &output_path, full_rel_path, count)?;
        } else if let Some(file) = entry.as_file() {
            if !logic_patcher_core::is_logic_file(full_rel_path) {
                continue;
            }
            if let Some(parent) = output_path.parent() {
                fs::create_dir_all(parent).with_context(|| {
                    format!("Failed to create parent directory: {}", parent.display())
                })?;
            }
            fs::write(&output_path, file.contents())
                .with_context(|| format!("Failed to write file: {}", output_path.display()))?;
            *count += 1;
        }
    }
    Ok(())
}

fn prompt_input(prompt: &str) -> Result<String> {
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() {
        anyhow::bail!("Interactive input required but stdin is not a TTY");
    }

    print!("{}: ", prompt);
    io::stdout().flush().context("Failed to flush stdout")?;

    let mut input = String::new();
    io::stdin()
        .read_line(&mut input)
        .context("Failed to read input")?;

    let input = input.trim().to_string();
    if input.is_empty() {
        anyhow::bail!("Input cannot be empty");
    }
    Ok(input)
}
