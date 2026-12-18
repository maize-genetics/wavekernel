mod align;
mod benchmark;
#[cfg(all(feature = "gpu", feature = "wfa2"))]
mod demo;

use std::{env, process::ExitCode};

const HELP: &str = concat!(
    env!("CARGO_PKG_DESCRIPTION"),
    "\n\nUsage: wavekernel [OPTIONS]
       wavekernel align --reference FILE --query FILE [OPTIONS]
       wavekernel demo
       wavekernel bench (--smoke | --full) [--workers N] [--maize] [--parity-verified]
       wavekernel bench --profile-metal [--workers N]
       wavekernel bench --workgroup-sizes [--workers N] [--parity-verified]
       wavekernel bench --score-limits [--workers N] [--parity-verified]
       wavekernel bench --extensions [--workers N] [--parity-verified]
       wavekernel bench --pairs-per-group [--workers N] [--parity-verified]
       wavekernel bench --async-batches [--workers N] [--parity-verified]
       wavekernel bench --crossover-plan
       wavekernel bench --crossover [--parity-verified]
       wavekernel bench --selection [--parity-verified]
       wavekernel bench --packed-limits [--parity-verified]
       wavekernel bench --metal-variance [--parity-verified]
       wavekernel bench (--wk29-check | --wk29) --parity-verified
       wavekernel bench (--sweet-spot | --sweet-spot-full) (1 | 2) [--parity-verified]
       wavekernel bench (--structural | --structural-50k) (1 | 2) [--parity-verified]
       wavekernel bench (--preprocess | --preprocess-50k) (1 | 2) [--parity-verified]
       wavekernel bench (--progressive | --similarity | --hybrid) [--parity-verified]
       wavekernel bench (--work-order | --work-order-trace | --overlap | --excess-overlap) --parity-verified
       wavekernel bench --excess --parity-verified [--evaluation]
       wavekernel bench --excess-trace --parity-verified
       wavekernel bench (--prescreen | --length-matched | --index-reuse | --sparse-screen | --selective-screen) [--parity-verified [--evaluation]]

Options:
  -h, --help     Print help
  -V, --version  Print version

  align          Align corresponding FASTA records on CPU (--features wfa2; see align --help)

Demo and timed benchmarks require --features gpu,wfa2.
  demo               Rank fixed maize candidates and show all minimum-cost ties

Benchmarks write JSON Lines to stdout.
  --smoke            Check the runner on three small workloads
  --full             Enumerate all batch sizes and workloads
  --profile-metal    Pair control and instrumented Metal on three fixed workloads
  --workgroup-sizes  Compare 16, 32, 64 and 128 lanes against the 64-lane control
  --score-limits     Compare inclusive costs 32, 64, 128 and 288 with recovery
  --extensions       Compare byte, word-wise byte and two-bit match extension
  --pairs-per-group  Compare 1, 2 and 4 pairs per 64 lanes at score limit 32
  --async-batches    Compare queue depths 1 and 2 for isolated and streamed batches
  --crossover-plan   Print the WK15 screen and replay plan without hardware
  --crossover        Screen CPU pools vs two-bit Metal, then replay on fresh inputs
  --selection        Evaluate frozen routing against three fixed backends on M5
  --packed-limits    Compare bytes and two-bit DNA at four bounds vs ten workers
  --metal-variance   Pair initial and sustained controls with 60 s of Metal load
  --wk29-check       Check ranking on development and the synthetic block only
  --wk29             Run the frozen five-block M5 evaluation (rested launches only)
  --sweet-spot       Screen 138 synthetic workloads, round 1 or 2, CPU vs Metal
  --sweet-spot-full  Include all 196 workloads (very high runtime and memory use)
  --structural R     Measure long insertions and deletions, pilot round 1 or 2
  --structural-50k R Test seven insertion sizes at 1% background, 50,000 pairs each
  --preprocess       Pilot exact structural shortcuts on CPU and Metal, round 1 or 2
  --preprocess-50k   Repeat the seven 50,000-pair Experiment 2 cells with shortcuts
  --progressive      Compare 64/128/288 restarts against fixed bounds and WFA2
  --similarity       Compare length and sampled-match grouping before scoring
  --hybrid           Compare sequential and concurrent CPU/Metal splits
  --overlap          Pair static and length splits with matched ten-worker recovery
  --excess-overlap   Compare ten-worker excess scoring with sequential and concurrent Metal
  --prescreen        Compare length bypass and 21-mer masking on long maize windows
  --length-matched   Compare Metal-first and length bypass with 4 and 10 workers
  --work-order       Compare Rayon input and descending length-difference order
  --work-order-trace Pair traced and plain initial CPU phases on mixed development
  --excess           Compare WFA2 and excess-cost scoring (mixed regression with --evaluation)
  --excess-trace     Pair traced and plain initial CPU phases for both scorers
  --index-reuse      Compare one-off and grouped forward query indexes
  --sparse-screen    Compare sparse chains and containment with length and WK23
  --selective-screen Compare CPU sketch and capped chaining before bounded Metal
  --evaluation       Use frozen maize-gaps evaluation only after release parity
  --workers N        CPU pool and recovery workers (default 4, minimum 2)
  --maize            Frozen development inputs instead of synthetic inputs
  --parity-verified  Enable release decisions after parity (full or kernel comparisons)"
);

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let first = args.next();
    if first.as_deref().is_some_and(|arg| arg == "align") {
        return align::run(args);
    }
    if first.as_deref().is_some_and(|arg| arg == "bench") {
        return benchmark::run(args);
    }
    match (first.as_deref(), args.next()) {
        (None, None) => println!("{HELP}"),
        (Some(arg), None) if arg == "demo" => {
            #[cfg(all(feature = "gpu", feature = "wfa2"))]
            if let Err(error) = demo::run() {
                eprintln!("Demo failed: {error}");
                return ExitCode::FAILURE;
            }
            #[cfg(not(all(feature = "gpu", feature = "wfa2")))]
            {
                eprintln!("demo requires a Metal device and --features gpu,wfa2");
                return ExitCode::FAILURE;
            }
        }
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
