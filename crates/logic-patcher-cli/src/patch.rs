//! Patch subcommand orchestration: validate → core call → outcome data.
//!
//! Printing of summaries and exit-code mapping live in `main.rs`;
//! this module owns the run itself (config building, Ctrl-C wiring,
//! the terminal progress callback, and the post-hook command).

use crate::args::{Args, UsageError};
use crate::error::CliError;
use crate::render::{JsonSummary, event_to_json, format_event};
use indicatif::{ProgressBar, ProgressStyle};
use logic_patcher_core::{
    CancelToken, Event, FolderConfig, StudentIdentity, Summary,
    app::{PatchConfig, PatchOptions, PatchSource},
};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Result of a completed patch run, before rendering/exit mapping.
pub struct PatchOutcome {
    /// Run summary.
    pub summary: Summary,
    /// Elapsed wall time in milliseconds.
    pub elapsed_ms: u64,
    /// Per-event JSON records (populated only with `--json`).
    pub json_results: Vec<serde_json::Value>,
}

/// Run the patch command end-to-end (except printing/exit codes).
pub fn run_patch_command(args: &Args) -> Result<PatchOutcome, CliError> {
    let args = args.clone();
    args.validate().map_err(CliError::Usage)?;

    let name = args
        .name
        .clone()
        .ok_or(CliError::Usage(UsageError::NameRequired))?;
    let roll = args
        .roll
        .clone()
        .ok_or(CliError::Usage(UsageError::RollRequired))?;

    let identity = StudentIdentity::new(name, roll);
    identity.validate().map_err(CliError::Identity)?;

    let folder = args.folder.as_deref().map(expand_tilde);
    let source = if let Some(folder) = folder {
        PatchSource::Folder {
            path: folder,
            config: FolderConfig {
                recursive: args.recursive(),
                follow_symlinks: args.follow_symlinks,
            },
        }
    } else {
        PatchSource::Files(args.files.iter().map(|path| expand_tilde(path)).collect())
    };

    let start = Instant::now();
    let json_results = Arc::new(Mutex::new(Vec::new()));
    let json_enabled = args.json;
    let quiet = args.quiet;
    let show_progress = !json_enabled && !quiet && std::io::stderr().is_terminal();
    let progress_bar: Arc<Mutex<Option<ProgressBar>>> = Arc::new(Mutex::new(None));
    let output_dir = expand_tilde(&args.output);
    let cancel = CancelToken::default();
    let interrupt_cancel = cancel.clone();
    ctrlc::set_handler(move || interrupt_cancel.cancel()).map_err(CliError::Interrupt)?;

    let config = PatchConfig {
        identity,
        source,
        output_dir: output_dir.clone(),
        options: PatchOptions {
            parallel: args.parallel(),
            workers: Some(args.jobs),
            dry_run: args.dry_run,
            first_only: args.first_only,
            preserve_structure: args.preserve_structure,
            in_place: args.in_place,
            backup_dir: args.backup_dir.clone(),
            force: args.yes,
        },
        cancel,
        // In-place confirmation is a frontend concern: the core library
        // never prompts on stdin itself.
        confirm_in_place: Some(Arc::new(prompt_in_place_confirmation)),
        on_event: Some({
            let json_results = json_results.clone();
            let progress_bar = progress_bar.clone();
            Box::new(move |e| {
                if json_enabled {
                    json_results
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner())
                        .push(event_to_json(e));
                    return;
                }
                if show_progress {
                    let mut guard = progress_bar.lock().unwrap_or_else(|p| p.into_inner());
                    match &e {
                        Event::Started { total_files } => {
                            let pb = ProgressBar::new(*total_files as u64);
                            pb.set_style(
                                ProgressStyle::with_template(
                                    "{spinner:.cyan} [{bar:30.cyan/blue}] {pos}/{len} ({eta})",
                                )
                                .unwrap_or_else(|_| ProgressStyle::default_bar())
                                .progress_chars("#>-"),
                            );
                            *guard = Some(pb);
                        }
                        Event::Progress { completed, .. } => {
                            if let Some(pb) = guard.as_ref() {
                                pb.set_position(*completed as u64);
                            }
                        }
                        Event::Finished { .. } => {
                            if let Some(pb) = guard.take() {
                                pb.finish_and_clear();
                            }
                        }
                        Event::FilePatched { .. }
                        | Event::FileSkipped { .. }
                        | Event::FileError { .. } => {
                            if let Some(pb) = guard.as_ref() {
                                pb.println(format_event(&e));
                                return;
                            }
                        }
                        _ => {}
                    }
                }
                if !quiet && !matches!(e, Event::Progress { .. } | Event::BytesProgress { .. }) {
                    println!("{}", format_event(&e));
                }
            })
        }),
    };

    let result = logic_patcher_core::app::run_patch(config).map_err(CliError::Patch)?;

    let elapsed_ms = start.elapsed().as_millis() as u64;
    let json_results = if args.json {
        json_results
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    } else {
        Vec::new()
    };

    Ok(PatchOutcome {
        summary: result.summary,
        elapsed_ms,
        json_results,
    })
}

/// Prompt on stderr/stdin before an in-place run (unless `--yes`).
///
/// Installed as the core pipeline's confirmation handler; returns
/// whether the user answered exactly `y` (case-insensitive).
fn prompt_in_place_confirmation(total: usize) -> std::io::Result<bool> {
    eprintln!(
        "WARNING: About to modify {} file(s) in-place with automatic backup.",
        total
    );
    eprint!("Continue? [y/N] ");
    std::io::stderr().flush()?;
    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;
    Ok(input.trim().eq_ignore_ascii_case("y"))
}

/// Run the `--post-hook` command with the JSON summary on stdin.
pub fn run_post_hook(cmd: &str, summary: &Summary, elapsed_ms: u64) -> Result<(), String> {
    let payload = serde_json::to_string(&JsonSummary {
        changed: summary.changed,
        total: summary.total,
        skipped: summary.skipped,
        errors: summary.errors,
        elapsed_ms,
    })
    .map_err(|e| e.to_string())?;

    let mut child = if cfg!(windows) {
        ProcessCommand::new("cmd")
            .args(["/C", cmd])
            .stdin(Stdio::piped())
            .spawn()
    } else {
        ProcessCommand::new("sh")
            .args(["-c", cmd])
            .stdin(Stdio::piped())
            .spawn()
    }
    .map_err(|e| e.to_string())?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(payload.as_bytes());
    }

    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("exited with status {status}"));
    }
    Ok(())
}

fn expand_tilde(path: &Path) -> PathBuf {
    let original = path;
    let Some(path) = original.to_str() else {
        return original.to_path_buf();
    };
    let Some(rest) = path.strip_prefix('~') else {
        return PathBuf::from(path);
    };
    if !rest.is_empty() && !rest.starts_with('/') {
        return PathBuf::from(path);
    }

    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    match home {
        Some(home) => PathBuf::from(home).join(rest.trim_start_matches('/')),
        None => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_tilde_leaves_non_tilde_and_tilde_user_paths_alone() {
        assert_eq!(
            expand_tilde(Path::new("relative/out")),
            PathBuf::from("relative/out")
        );
        assert_eq!(
            expand_tilde(Path::new("~someone/out")),
            PathBuf::from("~someone/out")
        );
        assert_eq!(
            expand_tilde(Path::new("/abs/out")),
            PathBuf::from("/abs/out")
        );
    }
}
