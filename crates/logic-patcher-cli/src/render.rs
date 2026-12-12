//! Pure formatting for CLI output: events, summaries, JSON.
//!
//! Nothing here prints or touches the process; `main.rs` (and the
//! progress callback in `patch.rs`) decide what reaches the terminal.

use logic_patcher_core::{Event, Summary};
use owo_colors::OwoColorize;
use serde::{Deserialize, Serialize};

/// JSON summary object emitted by `--json` and `--post-hook`.
#[derive(Debug, Serialize, Deserialize)]
pub struct JsonSummary {
    /// Files changed.
    pub changed: usize,
    /// Total files.
    pub total: usize,
    /// Files skipped.
    pub skipped: usize,
    /// Files that errored.
    pub errors: usize,
    /// Elapsed milliseconds.
    pub elapsed_ms: u64,
}

/// Convert a pipeline event to its JSON representation.
pub fn event_to_json(event: Event) -> serde_json::Value {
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

/// Format one event as a colored log line.
pub fn format_event(event: &Event) -> String {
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

/// Format the human-readable final summary (one or two lines, no
/// leading blank line; the caller prints the blank line).
pub fn format_final_summary(summary: &Summary, elapsed_ms: u64) -> String {
    let mut text = format!(
        "{} {} file(s) in {}ms",
        "Done.".green().bold(),
        summary.changed,
        elapsed_ms
    );
    if summary.errors > 0 {
        text.push_str(&format!(
            "\n{} {} error(s)",
            "Errors:".red(),
            summary.errors
        ));
    }
    text
}

/// Format the `--json` summary document (summary + per-event records).
pub fn format_json_summary(
    summary: &Summary,
    elapsed_ms: u64,
    results: &[serde_json::Value],
) -> Result<String, serde_json::Error> {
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
    serde_json::to_string_pretty(&json)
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

    #[test]
    fn final_summary_includes_error_line_only_when_errors() {
        let mut clean = Summary::default();
        clean.total = 2;
        clean.changed = 1;
        clean.skipped = 1;
        assert!(!format_final_summary(&clean, 3).contains("error(s)"));

        let mut failing = clean.clone();
        failing.errors = 2;
        let text = format_final_summary(&failing, 3);
        assert!(text.contains("2 error(s)"), "unexpected summary: {text}");
    }
}
