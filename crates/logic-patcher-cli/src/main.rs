//! `logic-patcher` binary entry point: parse → call core → render → exit.
//!
//! All printing of final results and all exit-code mapping live here;
//! subcommand modules (`patch`, `extract`, `inspect`) return data or
//! typed [`CliError`]s and never decide exit codes.

mod args;
mod config;
mod error;
mod extract;
mod inspect;
mod patch;
mod render;

use crate::args::{Args, ColorConfig, Command, GenerateCmd};
use crate::error::CliError;
use clap::{CommandFactory, FromArgMatches};
use logic_patcher_core::Summary;

/// Process exit codes for the CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ExitCode {
    /// Success.
    Success = 0,
    /// Operational error.
    Error = 1,
    /// Usage error (bad/missing arguments).
    Usage = 2,
    /// No input files were found.
    NoFiles = 3,
}

impl From<ExitCode> for i32 {
    fn from(c: ExitCode) -> i32 {
        c as i32
    }
}

/// Map a CLI error to its exit code: usage errors are 2, everything
/// else is 1.
fn exit_code_for(error: &CliError) -> ExitCode {
    match error {
        CliError::Usage(_) => ExitCode::Usage,
        _ => ExitCode::Error,
    }
}

/// Map a finished patch summary to its exit code.
fn exit_code_for_summary(summary: &Summary) -> ExitCode {
    if summary.total == 0 {
        ExitCode::NoFiles
    } else if summary.errors > 0 {
        ExitCode::Error
    } else {
        ExitCode::Success
    }
}

/// Print a typed error (`error: ...`) and exit with its mapped code.
fn finish<T>(result: Result<T, CliError>) -> ! {
    match result {
        Ok(_) => std::process::exit(ExitCode::Success.into()),
        Err(error) => {
            let code = exit_code_for(&error);
            eprintln!("error: {error}");
            std::process::exit(code.into());
        }
    }
}

fn main() {
    let matches = Args::command().get_matches();
    let mut args = Args::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());

    if let Some(command) = args.command.take() {
        match command {
            Command::Generate { cmd } => match cmd {
                GenerateCmd::Completions { shell } => {
                    clap_complete::generate(
                        shell,
                        &mut Args::command(),
                        "logic-patcher",
                        &mut std::io::stdout(),
                    );
                    return;
                }
                GenerateCmd::Manpage => {
                    if let Err(err) =
                        clap_mangen::Man::new(Args::command()).render(&mut std::io::stdout())
                    {
                        eprintln!("error: failed to render manpage: {err}");
                        std::process::exit(ExitCode::Error.into());
                    }
                    return;
                }
            },
            Command::Extract {
                output,
                name,
                roll,
                interactive,
                dry_run,
                force,
                ..
            } => {
                // Prompt failures are deliberately swallowed (empty
                // string): identity validation downstream reports the
                // real problem, exactly as before the typed-error move.
                let name = if interactive && name.as_deref().is_none_or(str::is_empty) {
                    crate::extract::prompt_input("Enter student name")
                        .map_err(CliError::Prompt)
                        .unwrap_or_default()
                } else {
                    name.unwrap_or_default()
                };
                let roll = if interactive && roll.as_deref().is_none_or(str::is_empty) {
                    crate::extract::prompt_input("Enter roll number")
                        .map_err(CliError::Prompt)
                        .unwrap_or_default()
                } else {
                    roll.unwrap_or_default()
                };

                let extract_config = extract::ExtractConfigCli {
                    output_dir: output.unwrap_or_else(|| {
                        std::env::current_dir()
                            .unwrap_or_default()
                            .join("logic-patcher-assets")
                    }),
                    name,
                    roll,
                    dry_run,
                    force,
                };
                finish(extract::run_extract(extract_config).map(|_| ()));
            }
            Command::Inspect { file, json } => {
                let text = inspect::inspect_command(&file, json);
                match text {
                    Ok(text) => {
                        println!("{text}");
                        std::process::exit(ExitCode::Success.into());
                    }
                    Err(error) => {
                        let code = exit_code_for(&error);
                        eprintln!("error: {error}");
                        std::process::exit(code.into());
                    }
                }
            }
            Command::Verify { file, name, roll } => {
                let text = inspect::verify_command(&file, name, roll);
                match text {
                    Ok(text) => {
                        println!("{text}");
                        std::process::exit(ExitCode::Success.into());
                    }
                    Err(error) => {
                        let code = exit_code_for(&error);
                        eprintln!("error: {error}");
                        std::process::exit(code.into());
                    }
                }
            }
        }
    }

    if let Some(cfg_path) = config::default_config_path() {
        match config::load_config(&cfg_path) {
            Ok(cfg) => config::apply_config_defaults(&mut args, &cfg, &matches),
            Err(err) => {
                let error = CliError::Config(err);
                eprintln!("error: {error}");
                std::process::exit(ExitCode::Error.into());
            }
        }
    }

    let color = ColorConfig::from_when(args.color);
    color.apply();

    match patch::run_patch_command(&args) {
        Ok(outcome) => {
            if args.json {
                match render::format_json_summary(
                    &outcome.summary,
                    outcome.elapsed_ms,
                    &outcome.json_results,
                ) {
                    Ok(text) => println!("{text}"),
                    Err(err) => {
                        eprintln!("error: failed to serialize JSON summary: {err}")
                    }
                }
            } else if !args.quiet {
                println!(
                    "\n{}",
                    render::format_final_summary(&outcome.summary, outcome.elapsed_ms)
                );
            }

            if let Some(hook_cmd) = &args.post_hook
                && let Err(err) =
                    patch::run_post_hook(hook_cmd, &outcome.summary, outcome.elapsed_ms)
            {
                eprintln!("warning: post-hook failed: {err}");
            }

            std::process::exit(exit_code_for_summary(&outcome.summary).into());
        }
        Err(error) => {
            let code = exit_code_for(&error);
            eprintln!("error: {error}");
            std::process::exit(code.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::UsageError;

    #[test]
    fn usage_errors_map_to_two_everything_else_to_one() {
        assert_eq!(
            exit_code_for(&CliError::Usage(UsageError::NoInput)),
            ExitCode::Usage
        );
        assert_eq!(
            exit_code_for(&CliError::Prompt(crate::error::PromptError::Empty)),
            ExitCode::Error
        );
    }

    #[test]
    fn summary_exit_codes_match_the_documented_mapping() {
        let mut summary = Summary::default();
        assert_eq!(exit_code_for_summary(&summary), ExitCode::NoFiles);

        summary.total = 2;
        summary.changed = 1;
        assert_eq!(exit_code_for_summary(&summary), ExitCode::Success);

        summary.errors = 1;
        assert_eq!(exit_code_for_summary(&summary), ExitCode::Error);
    }
}
