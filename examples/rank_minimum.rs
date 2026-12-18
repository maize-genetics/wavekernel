//! Run with `cargo run --locked --release --features wfa2 --example rank_minimum`.
use std::error::Error;
use wavekernel::{Batch, Pair, rank::Ranker};

fn main() -> Result<(), Box<dyn Error>> {
    // One nonempty group, one common query, caller-chosen IDs.
    let query = b"ACGT";
    let group = Batch::new(vec![
        Pair::new(9, query, b"TTTT")?,
        Pair::new(81, query, b"ACAT")?,
        Pair::new(5, query, b"ACGA")?,
    ])?;
    let mut ranker = Ranker::new()?;
    // The inclusive limit bounds attempts, not the final minimum. The ranker
    // recovers ambiguous misses and keeps ties in the original candidate order.
    let best = ranker.fixed(&group, 64)?;
    assert_eq!(best.cost, 1);
    assert_eq!(best.ids, [81, 5]);
    println!("minimum {}: {:?}", best.cost, best.ids);
    Ok(())
}
