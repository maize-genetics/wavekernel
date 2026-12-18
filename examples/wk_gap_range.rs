//! CPU-only P2 development and Epic 4 P1 launches. Traces are separate.
use wavekernel::bench::adaptive::{measure_gap_crossover, measure_gap_range, measure_p1};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1).peekable();
    let emit = |row| println!("{row}");
    if args.next_if(|s| s == "--p1").is_some() {
        let (Some(plan), Some(round), None) = (args.next(), args.next(), args.next()) else {
            return Err("expected --p1 PLAN ROUND".into());
        };
        return measure_p1(&plan, &round, emit);
    }
    let crossover = args.next_if(|s| s == "--p2b").is_some();
    let traced = args.next_if(|s| s == "--trace").is_some();
    if args.next().is_some() {
        return Err("expected [--p2b] [--trace]".into());
    }
    if crossover {
        measure_gap_crossover(traced, emit)
    } else {
        measure_gap_range(traced, emit)
    }
}
