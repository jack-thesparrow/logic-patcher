use clap::{ArgAction, Parser, Subcommand, ValueEnum};
use std::io::IsTerminal;
use std::path::PathBuf;

fn default_jobs() -> usize {
    logic_patcher_core::default_workers()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColorWhen {
    Auto,
    Always,
    Never,
}

#[derive(Debug, Clone, Subcommand)]
pub enum Command {
    /// Generate shell completions or man page.
    Generate {
        #[command(subcommand)]
        cmd: GenerateCmd,
    },
    /// Extract bundled assets and patch them with student identity.
    Extract {
        /// Output directory (default: logic-patcher-assets in current directory).
        #[arg(short = 'o', long, value_name = "DIR")]
        output: Option<PathBuf>,

        /// Student name.
        #[arg(short = 'n', long, value_name = "NAME")]
        name: Option<String>,

        /// Roll number.
        #[arg(short = 'r', long, value_name = "ROLL")]
        roll: Option<String>,

        /// Run in interactive mode (prompt for name/roll).
        #[arg(long, short = 'i')]
        interactive: bool,

        /// Show what would be done without making changes.
        #[arg(long)]
        dry_run: bool,

        /// Overwrite output directory if it exists.
        #[arg(long)]
        force: bool,

        /// Show progress output.
        #[arg(long, default_value_t = true)]
        progress: bool,
    },
    /// Inspect a `.logic` file without modifying it.
    Inspect {
        /// File to inspect.
        #[arg(value_name = "FILE")]
        file: PathBuf,

        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Verify that a `.logic` file contains the requested identity.
    Verify {
        /// File to verify.
        #[arg(value_name = "FILE")]
        file: PathBuf,

        /// Expected student name.
        #[arg(short = 'n', long, value_name = "NAME")]
        name: String,

        /// Expected roll number.
        #[arg(short = 'r', long, value_name = "ROLL")]
        roll: String,
    },
}

#[derive(Debug, Clone, Subcommand)]
pub enum GenerateCmd {
    /// Generate shell completions.
    Completions {
        /// Shell to generate completions for.
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
    /// Generate man page.
    Manpage,
}

/// Color configuration derived from CLI flags.
#[derive(Debug, Clone, Copy)]
pub struct ColorConfig {
    pub enabled: bool,
}

impl ColorConfig {
    pub fn from_when(when: ColorWhen) -> Self {
        let enabled = match when {
            ColorWhen::Auto => std::io::stdout().is_terminal(),
            ColorWhen::Always => true,
            ColorWhen::Never => false,
        };
        Self { enabled }
    }

    pub fn apply(&self) {
        owo_colors::set_override(self.enabled);
    }
}

/// Why argument validation failed (a usage error; `main.rs` maps it to
/// exit code 2 and prints `error: {0}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageError {
    /// `--name` was missing or empty (patch command).
    NameEmpty,
    /// `--roll` was missing or empty (patch command).
    RollEmpty,
    /// Neither `--folder` nor `--files` was provided.
    NoInput,
    /// `--jobs` was 0.
    InvalidJobs,
    /// `--name is required` (defensive; `validate` reports it first).
    NameRequired,
    /// `--roll is required` (defensive; `validate` reports it first).
    RollRequired,
    /// Extract without name and not interactive.
    ExtractNameRequired,
    /// Extract without roll and not interactive.
    ExtractRollRequired,
}

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UsageError::NameEmpty => write!(f, "--name cannot be empty"),
            UsageError::RollEmpty => write!(f, "--roll cannot be empty"),
            UsageError::NoInput => write!(f, "either --folder or --files must be provided"),
            UsageError::InvalidJobs => write!(f, "--jobs must be at least 1"),
            UsageError::NameRequired => write!(f, "--name is required"),
            UsageError::RollRequired => write!(f, "--roll is required"),
            UsageError::ExtractNameRequired => {
                write!(f, "--name is required when not in interactive mode")
            }
            UsageError::ExtractRollRequired => {
                write!(f, "--roll is required when not in interactive mode")
            }
        }
    }
}

impl std::error::Error for UsageError {}

/// CLI arguments for logic-patcher.
#[derive(Debug, Parser)]
#[command(
    name = "logic-patcher",
    version,
    about = "Patch student identity in .logic files",
    long_about = "Patch student identity (name + roll) in Java-serialized .logic files.\n\
                   The identity is stored as a TC_STRING in a Java Object Serialization stream.",
    after_help = "EXAMPLES:
    logic-patcher --name \"Rahul Tudu\" --roll BT24CS001 --folder ./input
    logic-patcher -n \"Kaia\" -r BT24CS010 -f file1.logic -f file2.logic -o ./out
    logic-patcher --name Test --roll 123 --folder ./data --dry-run --json
    logic-patcher -n A -r B --files *.logic --jobs 4 --color always
    logic-patcher extract --output ./assets --interactive"
)]
#[derive(Clone)]
pub struct Args {
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Student name (required for patching).
    #[arg(short = 'n', long, value_name = "NAME")]
    pub name: Option<String>,

    /// Roll number (required for patching).
    #[arg(short = 'r', long, value_name = "ROLL")]
    pub roll: Option<String>,

    /// Recursively scan directory for .logic files.
    #[arg(short = 'd', long, value_name = "DIR", conflicts_with = "files")]
    pub folder: Option<PathBuf>,

    /// Explicit list of .logic files to process.
    #[arg(short = 'f', long, value_name = "FILES", num_args = 1.., conflicts_with = "folder")]
    pub files: Vec<PathBuf>,

    /// Output directory for patched files.
    #[arg(
        short = 'o',
        long,
        value_name = "DIR",
        default_value = "replaced_output"
    )]
    pub output: PathBuf,

    /// Preserve directory structure when using --folder (mirrors input tree).
    #[arg(long, requires = "folder")]
    pub preserve_structure: bool,

    /// Recurse into subdirectories (with --folder).
    #[arg(long, requires = "folder")]
    pub recursive: bool,

    /// Don't recurse into subdirectories (with --folder).
    #[arg(long, conflicts_with = "recursive")]
    pub no_recursive: bool,

    /// Follow symbolic links when scanning directories (with --folder).
    #[arg(long, requires = "folder")]
    pub follow_symlinks: bool,

    /// Modify files in-place (creates timestamped .bak files).
    #[arg(long)]
    pub in_place: bool,

    /// Directory to store backup files (default: alongside original files).
    #[arg(long, requires = "in_place", value_name = "DIR")]
    pub backup_dir: Option<PathBuf>,

    /// Skip confirmation prompt for in-place modification.
    #[arg(long, requires = "in_place")]
    pub yes: bool,

    /// Number of parallel workers.
    #[arg(short = 'j', long, value_name = "N", default_value_t = default_jobs())]
    pub jobs: usize,

    /// Run sequentially (disable parallelism).
    #[arg(long, conflicts_with = "jobs")]
    pub no_parallel: bool,

    /// Show what would be patched without writing.
    #[arg(long)]
    pub dry_run: bool,

    /// Only patch the first top-level identity label (mimics the
    /// simulator's reuse on save). Default: patch every top-level
    /// identity label so the file stays consistent however it is read.
    #[arg(long = "first-only")]
    pub first_only: bool,

    /// Output results as JSON.
    #[arg(long)]
    pub json: bool,

    /// Color mode for output.
    #[arg(long, value_enum, default_value_t = ColorWhen::Auto)]
    pub color: ColorWhen,

    /// Suppress progress output (only errors).
    #[arg(short = 'q', long, action = ArgAction::SetTrue)]
    pub quiet: bool,

    /// Enable debug logging.
    #[arg(short = 'v', long, action = ArgAction::SetTrue)]
    pub verbose: bool,

    /// Optional command to run after patching finishes (receives JSON summary on stdin).
    #[arg(long, value_name = "CMD")]
    pub post_hook: Option<String>,
}

impl Args {
    /// Compute effective recursive setting.
    pub fn recursive(&self) -> bool {
        self.recursive && !self.no_recursive
    }

    /// Compute effective parallel setting.
    pub fn parallel(&self) -> bool {
        !self.no_parallel
    }

    /// Validate args. Pure: returns a typed [`UsageError`]; printing and
    /// exit-code mapping are `main.rs`'s job.
    pub fn validate(&self) -> Result<(), UsageError> {
        // If extract subcommand is used, validate extract-specific args
        if let Some(ref command) = self.command {
            match command {
                Command::Extract {
                    interactive,
                    name,
                    roll,
                    ..
                } => {
                    // If not interactive, name and roll must be provided
                    if !interactive {
                        if name.as_deref().is_none_or(str::is_empty) {
                            return Err(UsageError::ExtractNameRequired);
                        }
                        if roll.as_deref().is_none_or(str::is_empty) {
                            return Err(UsageError::ExtractRollRequired);
                        }
                    }
                    return Ok(());
                }
                Command::Generate { .. } | Command::Inspect { .. } | Command::Verify { .. } => {
                    return Ok(());
                }
            }
        }

        // Main command validation
        if self.name.as_deref().is_none_or(str::is_empty) {
            return Err(UsageError::NameEmpty);
        }
        if self.roll.as_deref().is_none_or(str::is_empty) {
            return Err(UsageError::RollEmpty);
        }
        if self.folder.is_none() && self.files.is_empty() {
            return Err(UsageError::NoInput);
        }
        if self.jobs == 0 {
            return Err(UsageError::InvalidJobs);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_ok() {
        let args = Args {
            command: None,
            name: Some("Test".into()),
            roll: Some("123".into()),
            folder: Some(".".into()),
            files: vec![],
            output: "out".into(),
            recursive: true,
            no_recursive: false,
            follow_symlinks: false,
            in_place: false,
            backup_dir: None,
            yes: false,
            jobs: 4,
            no_parallel: false,
            dry_run: false,
            json: false,
            color: ColorWhen::Auto,
            quiet: false,
            verbose: false,
            preserve_structure: false,
            first_only: false,
            post_hook: None,
        };
        assert!(args.validate().is_ok());
    }

    #[test]
    fn validate_empty_name() {
        let args = Args {
            command: None,
            name: Some("".into()),
            roll: Some("123".into()),
            folder: Some(".".into()),
            files: vec![],
            output: "out".into(),
            recursive: true,
            no_recursive: false,
            follow_symlinks: false,
            in_place: false,
            backup_dir: None,
            yes: false,
            jobs: 4,
            no_parallel: false,
            dry_run: false,
            json: false,
            color: ColorWhen::Auto,
            quiet: false,
            verbose: false,
            preserve_structure: false,
            first_only: false,
            post_hook: None,
        };
        assert_eq!(args.validate(), Err(UsageError::NameEmpty));
    }

    #[test]
    fn validate_no_input() {
        let args = Args {
            command: None,
            name: Some("Test".into()),
            roll: Some("123".into()),
            folder: None,
            files: vec![],
            output: "out".into(),
            recursive: true,
            no_recursive: false,
            follow_symlinks: false,
            in_place: false,
            backup_dir: None,
            yes: false,
            jobs: 4,
            no_parallel: false,
            dry_run: false,
            json: false,
            color: ColorWhen::Auto,
            quiet: false,
            verbose: false,
            preserve_structure: false,
            first_only: false,
            post_hook: None,
        };
        assert_eq!(args.validate(), Err(UsageError::NoInput));
    }

    #[test]
    fn recursive_computed() {
        let mut args = Args {
            command: None,
            name: Some("Test".into()),
            roll: Some("123".into()),
            folder: Some(".".into()),
            files: vec![],
            output: "out".into(),
            recursive: true,
            no_recursive: false,
            follow_symlinks: false,
            in_place: false,
            backup_dir: None,
            yes: false,
            jobs: 4,
            no_parallel: false,
            dry_run: false,
            json: false,
            color: ColorWhen::Auto,
            quiet: false,
            verbose: false,
            preserve_structure: false,
            first_only: false,
            post_hook: None,
        };
        assert!(args.recursive());

        args.no_recursive = true;
        assert!(!args.recursive());
    }
}
