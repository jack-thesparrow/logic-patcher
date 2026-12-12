//! `extract` subcommand adapter: core call plus interactive prompting.

use crate::error::{CliError, PromptError};
use logic_patcher_core::{
    StudentIdentity,
    app::{ExtractConfig, ExtractResult, PatchOptions},
};
use std::io::{self, Write};

/// Inputs for the extract subcommand.
pub struct ExtractConfigCli {
    /// Directory to extract assets into.
    pub output_dir: std::path::PathBuf,
    /// Student name to patch in.
    pub name: String,
    /// Roll number to patch in.
    pub roll: String,
    /// Dry run (write assets without patching).
    pub dry_run: bool,
    /// Replace the output directory if it already has contents.
    pub force: bool,
}

/// Run the core extract operation, printing progress lines as they arrive.
pub fn run_extract(config: ExtractConfigCli) -> Result<ExtractResult, CliError> {
    let identity = StudentIdentity::new(config.name.clone(), config.roll.clone());

    let app_config = ExtractConfig {
        output_dir: config.output_dir.clone(),
        identity,
        options: PatchOptions {
            parallel: true,
            workers: None,
            dry_run: config.dry_run,
            first_only: false,
            preserve_structure: true,
            in_place: false,
            backup_dir: None,
            force: config.force,
        },
        cancel: logic_patcher_core::CancelToken::default(),
        on_event: Some(Box::new(|e| println!("{}", e.as_log_line()))),
    };

    logic_patcher_core::app::run_extract(app_config).map_err(CliError::Extract)
}

/// Prompt for one line of interactive input on stdin/stdout.
pub fn prompt_input(prompt: &str) -> Result<String, PromptError> {
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() {
        return Err(PromptError::NotTty);
    }

    print!("{}: ", prompt);
    io::stdout().flush().map_err(|source| PromptError::Io {
        context: "Failed to flush stdout",
        source,
    })?;

    let mut input = String::new();
    io::stdin()
        .read_line(&mut input)
        .map_err(|source| PromptError::Io {
            context: "Failed to read input",
            source,
        })?;

    let input = input.trim().to_string();
    if input.is_empty() {
        return Err(PromptError::Empty);
    }
    Ok(input)
}
