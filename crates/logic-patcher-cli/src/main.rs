use crate::args::{Args, ExitCode};
use crate::render::run;
use clap::{CommandFactory, Parser};

mod args;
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
            }
        }
    }

    // Normal parsing for main command
    let args = Args::parse();
    let color = crate::args::ColorConfig::from_when(args.color);
    color.apply();

    let result = run(&args);
    std::process::exit(match result {
        Ok(_) => ExitCode::Success,
        Err(code) => code,
    } as i32);
}