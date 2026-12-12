use anyhow::{Context, Result};
use logic_patcher_core::{
    StudentIdentity,
    app::{ExtractConfig, PatchOptions},
};
use std::io::{self, Write};

pub struct ExtractConfigCli {
    pub output_dir: std::path::PathBuf,
    pub name: String,
    pub roll: String,
    pub dry_run: bool,
    /// Replace the output directory if it already has contents.
    pub force: bool,
}

pub fn run_extract(config: ExtractConfigCli) -> Result<logic_patcher_core::app::ExtractResult> {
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

    logic_patcher_core::app::run_extract(app_config).context("Extract failed")
}

pub fn prompt_input(prompt: &str) -> Result<String> {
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
