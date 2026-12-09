use crate::args::{Args, ExitCode};
use crate::render::run;
use clap::Parser;

mod args;
mod render;

fn main() {
    let args = Args::parse();
    let color = crate::args::ColorConfig::from_when(args.color);
    color.apply();

    let result = run(&args);
    std::process::exit(match result {
        Ok(_) => ExitCode::Success,
        Err(code) => code,
    } as i32);
}