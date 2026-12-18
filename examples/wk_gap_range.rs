//! CPU-only P2 development launches. Keep traces out of the primary process.
use wavekernel::bench::adaptive::{measure_gap_crossover, measure_gap_range};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1).peekable();
    let crossover = args.next_if(|s| s == "--p2b").is_some();
    let traced = args.next_if(|s| s == "--trace").is_some();
    if args.next().is_some() {
        return Err("expected [--p2b] [--trace]".into());
    }
    let emit = |row| println!("{row}");
    if crossover {
        measure_gap_crossover(traced, emit)
    } else {
        measure_gap_range(traced, emit)
    }
}
