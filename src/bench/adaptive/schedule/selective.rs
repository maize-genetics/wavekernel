//! CPU-only routing pilot. Only the subsequent exact scorer uses Metal.
use super::{Batch, Instant, Method, Partition, Serialize, capacity, prescreen, sketch_hits};

pub(super) fn policy(method: Method) -> Option<(usize, bool)> {
    use Method::*;
    Some(match method {
        LengthSketch => (0, false),
        Select1 => (1, false),
        Select1Masked => (1, true),
        Select5 => (5, false),
        Select5Masked => (5, true),
        Select10 => (10, false),
        Select10Masked => (10, true),
        Select25 => (25, false),
        Select25Masked => (25, true),
        _ => return None,
    })
}

#[derive(Default, Serialize)]
pub(super) struct Profile {
    eligible: usize,
    weak: usize,
    sketch_cpu: usize,
    uncertain: usize,
    easy: usize,
    budget: usize,
    sketch_ns: u128,
    selection_ns: u128,
    chain_ns: u128,
}

pub(super) fn partition(batch: &Batch<'_>, percent: usize, masked: bool) -> Partition {
    let mut p = Profile::default();
    let mut cpu = vec![false; batch.pairs.len()];
    let mut candidates = Vec::new();
    let start = Instant::now();
    for (i, pair) in batch.pairs.iter().enumerate() {
        if crate::GLOBAL.exceeds_limit(pair, capacity::CONTROL) {
            cpu[i] = true;
            continue;
        }
        p.eligible += 1;
        // Keep WK23's buckets but require at least six local matches.
        // Too little evidence must never trigger a heuristic diversion.
        match sketch_hits(pair) {
            None | Some(0..=5) => p.weak += 1,
            Some(6..=9) => {
                p.sketch_cpu += 1;
                cpu[i] = true;
            }
            Some(hits @ 10..=24) => {
                p.uncertain += 1;
                if percent != 0 {
                    candidates.push((hits, i));
                }
            }
            Some(_) => p.easy += 1,
        }
    }
    p.sketch_ns = start.elapsed().as_nanos();
    let mut stats = prescreen::Stats::default();
    p.budget = p.eligible * percent / 100;
    if p.budget != 0 && !candidates.is_empty() {
        let start = Instant::now();
        // Fewest hits first; input position breaks ties, never the pair ID.
        candidates.sort_unstable();
        candidates.truncate(p.budget);
        p.selection_ns = start.elapsed().as_nanos();
        let start = Instant::now();
        for &(_, i) in &candidates {
            cpu[i] = prescreen::route_cpu(&batch.pairs[i], masked, &mut stats);
        }
        p.chain_ns = start.elapsed().as_nanos();
    }
    let mut plan = Partition {
        selective: Some(p),
        screen: Some(stats),
        ..Partition::default()
    };
    for (i, on_cpu) in cpu.into_iter().enumerate() {
        if on_cpu {
            plan.cpu.push(i);
        } else {
            plan.gpu.push(i);
        }
    }
    plan
}
