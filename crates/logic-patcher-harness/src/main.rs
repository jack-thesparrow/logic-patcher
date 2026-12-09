use anyhow::Context;
use clap::Parser;

mod divergences;
mod report;
mod runner;

use crate::runner::run_harness;

#[derive(Parser)]
#[command(
    name = "logic-patcher-harness",
    version,
    about = "Differential testing harness for logic-patcher",
    long_about = "Runs both Python and Rust logic-patcher implementations on the same inputs\nand compares outputs byte-for-byte, allowing declared intentional divergences."
)]
struct Args {
    /// Input directory containing .logic files.
    #[arg(short = 'i', long, value_name = "DIR", required = true)]
    input_dir: std::path::PathBuf,

    /// Python command to run (default: python3 -m logic_patcher).
    #[arg(long, value_name = "CMD", default_value = "python3 -m logic_patcher")]
    python_cmd: String,

    /// Student name for patching.
    #[arg(short = 'n', long, value_name = "NAME", default_value = "Test Student")]
    name: String,

    /// Roll number for patching.
    #[arg(short = 'r', long, value_name = "ROLL", default_value = "BT24CS001")]
    roll: String,

    /// Output results as JSON.
    #[arg(long)]
    json: bool,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    if !args.input_dir.exists() {
        anyhow::bail!(
            "Input directory does not exist: {}",
            args.input_dir.display()
        );
    }

    let _success = run_harness(
        &args.input_dir,
        &args.python_cmd,
        &args.name,
        &args.roll,
        args.json,
    )
    .context("Harness execution failed")?;

    Ok(())
}
