//! WK13: partition the same 64 lanes among short alignments at a common cap.
use super::{Engines, Metal, Metrics, Output, Source, Workload, sample_with, sweep};
use crate::{Batch, PairResult};
use serde_json::Value;
use std::time::Instant;

pub const PAIRS: [u32; 3] = [1, 2, 4];
pub const LIMIT: u32 = 32;

pub trait GroupEngines: Engines {
    fn select_pairs(&mut self, pairs: u32) -> Result<(), String>;
}

pub fn plan() -> Vec<Workload> {
    let mut workloads: Vec<_> = super::plan(Source::Synthetic, true)
        .into_iter()
        .filter(|w| w.pairs == 8192 && w.length == Some(150))
        .collect();
    workloads.push(Workload {
        source: Source::Synthetic,
        layout: "alternating",
        length: Some(150),
        edit_percent: None,
        pairs: 2048,
        mix: None,
    });
    for (source, pairs) in [(Source::Synthetic, 2048), (Source::MaizeDevelopment, 256)] {
        workloads.push(Workload {
            source,
            layout: "mixed",
            length: None,
            edit_percent: None,
            pairs,
            mix: None,
        });
    }
    workloads
}

// Group by observable input properties only, never by oracle cost. The
// permutation is positional: IDs need not be dense or sorted.
fn grouped_score(
    engines: &mut impl Engines,
    batch: &Batch<'_>,
    overhead: &mut u64,
) -> Result<Output, String> {
    let start = Instant::now();
    let mut order: Vec<_> = (0..batch.pairs.len()).collect();
    order.sort_by_cached_key(|&i| {
        let pair = batch.pairs[i];
        (pair.query().len(), pair.query() != pair.candidate())
    });
    let grouped = Batch {
        pairs: order.iter().map(|&i| batch.pairs[i]).collect(),
    };
    *overhead += start.elapsed().as_nanos() as u64;
    let mut output = engines.score(Metal, &grouped)?;
    let start = Instant::now();
    let raw = output.raw_gpu.as_mut().ok_or("missing raw scores")?;
    for results in [raw, &mut output.results] {
        if results.len() != order.len() {
            return Err("wrong grouped result count".into());
        }
        let sorted = results.clone();
        for (&i, result) in order.iter().zip(sorted) {
            results[i] = result;
        }
    }
    *overhead += start.elapsed().as_nanos() as u64;
    Ok(output)
}

pub(super) fn sample(
    engines: &mut impl Engines,
    batch: &Batch<'_>,
    oracle: &[PairResult],
    repeats: usize,
    grouped: bool,
) -> Metrics {
    let mut overhead = 0;
    let mut metrics = sample_with(engines, Metal, oracle, repeats, true, |e| {
        if grouped {
            grouped_score(e, batch, &mut overhead)
        } else {
            e.score(Metal, batch)
        }
    });
    metrics.grouping_ns = Some(overhead);
    metrics
}

pub fn measure(
    engines: &mut impl GroupEngines,
    work: Workload,
    pairs: &[u32],
    parity_verified_release: bool,
) -> Result<Vec<Value>, String> {
    sweep::measure(
        engines,
        work,
        pairs,
        sweep::Axis::Groups,
        parity_verified_release,
        |engines, pairs| {
            engines.select_pairs(pairs)?;
            if engines.score_limit() != LIMIT {
                return Err(format!("score limit changed at {pairs} pairs per group"));
            }
            Ok(())
        },
    )
}
