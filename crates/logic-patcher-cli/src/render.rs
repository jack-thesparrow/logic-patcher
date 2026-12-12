use crate::args::ExitCode;
use indicatif::{ProgressBar, ProgressStyle};
use logic_patcher_core::{
    CancelToken, Event, FolderConfig, StudentIdentity, Summary,
    app::{PatchConfig, PatchOptions, PatchSource},
};
use owo_colors::OwoColorize;
use serde::{Deserialize, Serialize};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Debug, Serialize, Deserialize)]
pub struct JsonSummary {
    pub changed: usize,
    pub total: usize,
    pub skipped: usize,
    pub errors: usize,
    pub elapsed_ms: u64,
}

pub fn run(args: &crate::args::Args) -> Result<Summary, ExitCode> {
    let args = args.clone();
    args.validate()?;

    let name = args.name.clone().ok_or_else(|| {
        eprintln!("error: --name is required");
        ExitCode::Usage
    })?;
    let roll = args.roll.clone().ok_or_else(|| {
        eprintln!("error: --roll is required");
        ExitCode::Usage
    })?;

    let identity = StudentIdentity::new(name, roll);
    identity.validate().map_err(|e| {
        eprintln!("error: {e}");
        ExitCode::Error
    })?;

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
    ctrlc::set_handler(move || interrupt_cancel.cancel()).map_err(|error| {
        eprintln!("error: failed to install interrupt handler: {error}");
        ExitCode::Error
    })?;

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
                    print_event(&e);
                }
            })
        }),
    };

    let result = logic_patcher_core::app::run_patch(config).map_err(|e| {
        eprintln!("error: {e}");
        ExitCode::Error
    })?;

    let elapsed = start.elapsed().as_millis() as u64;

    if args.json {
        let results = json_results
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        print_json_summary(&result.summary, elapsed, &results);
    } else if !args.quiet {
        print_final_summary(&result.summary, elapsed);
    }

    if let Some(hook_cmd) = &args.post_hook
        && let Err(err) = run_post_hook(hook_cmd, &result.summary, elapsed)
    {
        eprintln!("warning: post-hook failed: {err}");
    }

    determine_exit_code(&result.summary)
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

fn event_to_json(event: Event) -> serde_json::Value {
    match event {
        Event::Started { total_files } => serde_json::json!({
            "type": "started",
            "total_files": total_files
        }),
        Event::FileStarted { path, index, total } => serde_json::json!({
            "type": "file_started",
            "path": path,
            "index": index,
            "total": total
        }),
        Event::FilePatched {
            path,
            destination,
            identity,
        } => {
            serde_json::json!({
                "type": "file_patched",
                "input": path,
                "output": destination,
                "name": identity.name,
                "roll": identity.roll
            })
        }
        Event::IdentityLabels {
            path,
            patched_labels,
            nested_labels,
        } => serde_json::json!({
            "type": "identity_labels",
            "path": path,
            "patched_labels": patched_labels,
            "nested_labels": nested_labels
        }),
        Event::FileSkipped { path, reason } => serde_json::json!({
            "type": "file_skipped",
            "path": path,
            "reason": reason
        }),
        Event::FileError { path, error } => serde_json::json!({
            "type": "file_error",
            "path": path,
            "error": error
        }),
        Event::Progress { completed, total } => serde_json::json!({
            "type": "progress",
            "completed": completed,
            "total": total
        }),
        Event::Finished { changed, total } => serde_json::json!({
            "type": "finished",
            "changed": changed,
            "total": total
        }),
        _ => serde_json::json!({ "type": "unknown" }),
    }
}

fn format_event(event: &Event) -> String {
    let line = event.as_log_line();
    match event {
        Event::FilePatched { .. } => format!("{}", line.green()),
        Event::FileSkipped { .. } | Event::IdentityLabels { .. } => format!("{}", line.yellow()),
        Event::FileError { .. } => format!("{}", line.red()),
        Event::Started { .. } | Event::Progress { .. } | Event::Finished { .. } => {
            format!("{}", line.blue())
        }
        _ => line,
    }
}

fn print_event(event: &Event) {
    println!("{}", format_event(event));
}

fn run_post_hook(cmd: &str, summary: &Summary, elapsed_ms: u64) -> Result<(), String> {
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

fn print_final_summary(summary: &Summary, elapsed_ms: u64) {
    println!();
    println!(
        "{} {} file(s) in {}ms",
        "Done.".green().bold(),
        summary.changed,
        elapsed_ms
    );
    if summary.errors > 0 {
        println!("{} {} error(s)", "Errors:".red(), summary.errors);
    }
}

fn print_json_summary(summary: &Summary, elapsed_ms: u64, results: &[serde_json::Value]) {
    let json = serde_json::json!({
        "summary": JsonSummary {
            changed: summary.changed,
            total: summary.total,
            skipped: summary.skipped,
            errors: summary.errors,
            elapsed_ms,
        },
        "files": results,
    });
    match serde_json::to_string_pretty(&json) {
        Ok(text) => println!("{text}"),
        Err(err) => eprintln!("error: failed to serialize JSON summary: {err}"),
    }
}

fn determine_exit_code(summary: &Summary) -> Result<Summary, ExitCode> {
    if summary.total == 0 {
        Err(ExitCode::NoFiles)
    } else if summary.errors > 0 {
        Err(ExitCode::Error)
    } else {
        Ok(summary.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use logic_patcher_core::{Event, StudentIdentity};
    use std::path::PathBuf;

    #[test]
    fn event_to_json_reports_the_real_destination() {
        // With --preserve-structure the destination is not
        // output_dir/file_name; the JSON must carry the pipeline's
        // actual destination verbatim.
        let event = Event::FilePatched {
            path: PathBuf::from("/in/sub/a.logic"),
            destination: PathBuf::from("/out/sub/a.logic"),
            identity: StudentIdentity::new("Jane".into(), "R1".into()),
        };
        let json = event_to_json(event);
        assert_eq!(json["type"], "file_patched");
        assert_eq!(json["input"], "/in/sub/a.logic");
        assert_eq!(json["output"], "/out/sub/a.logic");
        assert_eq!(json["name"], "Jane");
        assert_eq!(json["roll"], "R1");
    }
}
