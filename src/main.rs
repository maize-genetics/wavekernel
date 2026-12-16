mod benchmark;

use std::{env, process::ExitCode};

const HELP: &str = concat!(
    env!("CARGO_PKG_DESCRIPTION"),
    "\n\nUsage: wavekernel [OPTIONS]
       wavekernel bench (--smoke | --full) [--workers N] [--maize] [--parity-verified]

Options:
  -h, --help     Print help
  -V, --version  Print version

Benchmarks require --features gpu,wfa2 and write JSON Lines to stdout.
  --smoke            Check the runner on three small workloads
  --full             Enumerate all batch sizes and workloads
  --workers N        CPU pool and recovery workers (default 4, minimum 2)
  --maize            Frozen development inputs instead of synthetic inputs
  --parity-verified  Enable decisions for a release --full run after WK06 parity"
);

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let first = args.next();
    if first.as_deref().is_some_and(|arg| arg == "bench") {
        return benchmark::run(args);
    }
    match (first.as_deref(), args.next()) {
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
