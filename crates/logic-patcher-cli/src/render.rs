use crate::args::ExitCode;
use logic_patcher_core::{Event, Pipeline, Source, StudentIdentity, Summary};
use owo_colors::OwoColorize;
use serde::{Deserialize, Serialize};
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

    let source = if let Some(folder) = &args.folder {
        Source::folder(folder.clone(), args.recursive())
    } else {
        Source::files(args.files.clone())
    };

    let start = Instant::now();
    let json_results = Arc::new(Mutex::new(Vec::new()));
    let json_enabled = args.json;
    let quiet = args.quiet;
    let output_dir = args.output.clone();

    let pipeline = Pipeline::new(source, output_dir.clone(), identity)
        .with_parallel(args.parallel())
        .with_dry_run(args.dry_run)
        .with_preserve_structure(args.preserve_structure, args.folder.clone())
        .with_event_handler({
            let json_results = json_results.clone();
            let output_dir = output_dir.clone();
            move |e| {
                if json_enabled {
                    json_results.lock().unwrap().push(event_to_json(e, &output_dir));
                } else if !quiet {
                    print_event(&e);
                }
            }
        });

    let summary = pipeline.run().map_err(|e| {
        eprintln!("error: {e}");
        ExitCode::Error
    })?;

    let elapsed = start.elapsed().as_millis() as u64;

    if args.json {
        let results = json_results.lock().unwrap().clone();
        print_json_summary(&summary, elapsed, &results);
    } else if !args.quiet {
        print_final_summary(&summary, elapsed);
    }

    determine_exit_code(&summary)
}

fn event_to_json(event: Event, output_dir: &std::path::Path) -> serde_json::Value {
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
        Event::FilePatched { path, identity } => {
            let output = output_dir.join(path.file_name().unwrap());
            serde_json::json!({
                "type": "file_patched",
                "input": path,
                "output": output,
                "name": identity.name,
                "roll": identity.roll
            })
        }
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

fn print_event(event: &Event) {
    let line = event.as_log_line();
    match event {
        Event::FilePatched { .. } => println!("{}", line.green()),
        Event::FileSkipped { .. } => println!("{}", line.yellow()),
        Event::FileError { .. } => println!("{}", line.red()),
        Event::Started { .. } | Event::Progress { .. } | Event::Finished { .. } => {
            println!("{}", line.blue())
        }
        Event::FileStarted { .. } => println!("{}", line),
        _ => println!("{}", line),
    }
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
    println!("{}", serde_json::to_string_pretty(&json).unwrap());
}

fn determine_exit_code(summary: &Summary) -> Result<Summary, ExitCode> {
    if summary.total == 0 {
        Err(ExitCode::NoFiles)
    } else if summary.changed == 0 {
        Err(ExitCode::NoPatched)
    } else {
        Ok(summary.clone())
    }
}