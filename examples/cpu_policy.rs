//! Run with `cargo run --locked --release --features wfa2 --example cpu_policy`.
use std::error::Error;
use wavekernel::{
    Batch, Pair, Score,
    cpu::{CpuPolicy, CpuScorer},
};

fn main() -> Result<(), Box<dyn Error>> {
    // Construct the private pool once. Validation and scoring errors propagate
    // to the caller; a failed call never returns a partial result vector.
    let mut cpu = CpuScorer::new(4)?;
    let policy = CpuPolicy::Excess2000;
    let long = [b"AC".as_slice(), &[b'T'; 2000], b"GT"].concat();
    let first = Batch::new(vec![
        Pair::new(91, b"ACGT", &long)?,
        Pair::new(3, b"ACGT", b"ACCT")?,
    ])?;
    let second = Batch::new(vec![
        Pair::new(3, b"", b"")?, // IDs can repeat across batches.
        Pair::new(18, &long, b"ACGT")?,
    ])?;

    for batch in [&first, &second] {
        for result in cpu.score_with_policy(batch, policy)? {
            let Score::Complete(cost) = result.score else {
                return Err("unexpected unresolved CPU score".into());
            };
            println!("{}: {cost}", result.id);
        }
    }
    Ok(())
}
