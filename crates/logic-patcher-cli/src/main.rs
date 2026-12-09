use crate::args::{Args, ExitCode, Command};
use crate::extract::run_extract;
use crate::render::run;
use clap::{CommandFactory, Parser};

mod args;
mod extract;
mod render;

fn main() {
    // Check for generate subcommand before full parsing
    let args_os: Vec<_> = std::env::args_os().collect();
    if args_os.len() >= 2 {
        if let Some(arg) = args_os.get(1) {
            if arg == "generate" {
                if let Some(sub) = std::env::args().nth(2) {
                    if sub == "completions" {
                        if let Some(shell_str) = std::env::args().nth(3) {
                            let shell = shell_str.parse::<clap_complete::Shell>().unwrap_or_else(|_| {
                                eprintln!("Invalid shell: use bash, zsh, fish, or powershell");
                                std::process::exit(1);
                            });
                            use clap_complete::generate;
                            generate(shell, &mut Args::command(), "logic-patcher", &mut std::io::stdout());
                            return;
                        } else {
                            eprintln!("Usage: logic-patcher generate completions <shell>");
                            std::process::exit(1);
                        }
                    } else if sub == "manpage" {
                        use clap_mangen::Man;
                        Man::new(Args::command())
                            .render(&mut std::io::stdout())
                            .unwrap();
                        return;
                    }
                }
                eprintln!("Usage: logic-patcher generate <completions|manpage>");
                std::process::exit(1);
            } else if arg == "extract" {
                // Handle extract subcommand
                let args = Args::parse();
                if let Some(Command::Extract {
                    output,
                    name,
                    roll,
                    interactive,
                    dry_run,
                    force: _,
                    progress: _,
                }) = args.command
                {
                    let config = crate::extract::ExtractConfig {
                        output_dir: output.unwrap_or_else(|| std::env::current_dir().unwrap().join("logic-patcher-assets")),
                        name: name.unwrap_or_default(),
                        roll: roll.unwrap_or_default(),
                        dry_run,
                        interactive,
                    };
                    let result = run_extract(config);
                    std::process::exit(match result {
                        Ok(_) => ExitCode::Success.into(),
                        Err(e) => {
                            eprintln!("error: {}", e);
                            ExitCode::Error.into()
                        }
                    });
                }
            }
        }
    }

    // Normal parsing for main command
    let args = Args::parse();
    let color = crate::args::ColorConfig::from_when(args.color);
    color.apply();

    let result = run(&args);
    std::process::exit(match result {
        Ok(_) => ExitCode::Success.into(),
        Err(code) => code.into(),
    });
}