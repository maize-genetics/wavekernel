use std::{env, process::ExitCode};

const HELP: &str = concat!(
    env!("CARGO_PKG_DESCRIPTION"),
    "\n\nUsage: wavekernel [OPTIONS]

Options:
  -h, --help     Print help
  -V, --version  Print version

Scoring and benchmarking are not yet available."
);

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    match (args.next().as_deref(), args.next()) {
        (None, None) => println!("{HELP}"),
        (Some(arg), None) if arg == "--help" || arg == "-h" => println!("{HELP}"),
        (Some(arg), None) if arg == "--version" || arg == "-V" => {
            println!("wavekernel {}", env!("CARGO_PKG_VERSION"));
        }
        _ => {
            eprintln!("Unexpected arguments. Run 'wavekernel --help' for usage.");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
