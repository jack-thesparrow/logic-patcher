use crate::args::{Args, Command, ExitCode, GenerateCmd};
use crate::extract::{ExtractConfigCli, run_extract};
use crate::render::run;
use clap::{CommandFactory, FromArgMatches};

mod args;
mod config;
mod extract;
mod inspect;
mod render;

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
                let name = if interactive && name.as_deref().is_none_or(str::is_empty) {
                    crate::extract::prompt_input("Enter student name").unwrap_or_default()
                } else {
                    name.unwrap_or_default()
                };
                let roll = if interactive && roll.as_deref().is_none_or(str::is_empty) {
                    crate::extract::prompt_input("Enter roll number").unwrap_or_default()
                } else {
                    roll.unwrap_or_default()
                };

                let extract_config = ExtractConfigCli {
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
                let result = run_extract(extract_config);
                std::process::exit(match result {
                    Ok(_) => ExitCode::Success.into(),
                    Err(e) => {
                        eprintln!("error: {e:#}");
                        ExitCode::Error.into()
                    }
                });
            }
            Command::Inspect { file, json } => {
                let result = crate::inspect::inspect(&file, json);
                std::process::exit(match result {
                    Ok(()) => ExitCode::Success.into(),
                    Err(error) => {
                        eprintln!("error: {error:#}");
                        ExitCode::Error.into()
                    }
                });
            }
            Command::Verify { file, name, roll } => {
                let result = crate::inspect::verify(&file, name, roll);
                std::process::exit(match result {
                    Ok(()) => ExitCode::Success.into(),
                    Err(error) => {
                        eprintln!("error: {error:#}");
                        ExitCode::Error.into()
                    }
                });
            }
        }
    }

    if let Some(cfg_path) = config::default_config_path() {
        match config::load_config(&cfg_path) {
            Ok(cfg) => config::apply_config_defaults(&mut args, &cfg, &matches),
            Err(err) => {
                eprintln!("error: {err:#}");
                std::process::exit(ExitCode::Error.into());
            }
        }
    }

    let color = crate::args::ColorConfig::from_when(args.color);
    color.apply();

    let result = run(&args);
    std::process::exit(match result {
        Ok(_) => ExitCode::Success.into(),
        Err(code) => code.into(),
    });
}
