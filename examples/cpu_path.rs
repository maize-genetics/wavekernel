//! Run with `cargo run --locked --release --features wfa2 --example cpu_path`.
use wavekernel::{Pair, cpu::CpuAligner};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut cpu = CpuAligner::new()?;
    let candidate = b"ACGT".repeat(24_999);
    let mut query = [&candidate[..70_000], b"TTTT", &candidate[70_000..]].concat();
    for i in (1_000..query.len()).step_by(10_000) {
        query[i] = b'C';
    }
    // Candidate is the reference. I consumes only query, D only candidate.
    let path = cpu.align(&Pair::new(42, &query, &candidate)?)?;
    println!(
        "id={} cost={} query=0..{} candidate=0..{}",
        path.id, path.cost, path.query_end, path.candidate_end
    );
    print!("CIGAR: ");
    for run in path.runs.iter().take(16) {
        print!("{run}");
    }
    if path.runs.len() > 16 {
        print!("…");
    }
    println!(" ({} runs)", path.runs.len());
    Ok(())
}
