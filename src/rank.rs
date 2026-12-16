//! Experimental exact, minimum-only ranking. A batch must be nonempty
//! and contain one common query. IDs need not be dense or sorted.

use crate::{Batch, Pair, PairResult, Score, cpu::Aligner};
use serde::Serialize;
use std::error::Error;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Work {
    pub length_skips: usize,
    pub attempts: usize,
    pub misses: usize,
    pub recovered: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Minimum {
    pub cost: u32,
    pub ids: Vec<u32>,
    pub work: Work,
}

impl Minimum {
    fn include(&mut self, id: u32, cost: u32) {
        if cost < self.cost {
            self.cost = cost;
            self.ids.clear();
        }
        if cost == self.cost {
            self.ids.push(id);
        }
    }
}

// A nonzero imbalance forces at least one gap open and d gap bases.
fn loses(pair: &Pair, best: u32) -> bool {
    let d = pair.query().len().abs_diff(pair.candidate().len());
    d > 0 && d + 1 > best as usize
}

fn exact(cpu: &mut Aligner, pair: &Pair) -> Result<u32> {
    match cpu.align(pair)?.score {
        Score::Complete(cost) => Ok(cost),
        Score::OverLimit => Err("unresolved exact WFA2 call".into()),
    }
}

/// Reusable inline WFA2 for seeding, bounded CPU attempts and recovery.
pub struct Ranker(Aligner);

impl Ranker {
    pub fn new() -> Result<Self> {
        Ok(Self(Aligner::new()?))
    }

    fn seed(&mut self, group: &Batch) -> Result<Minimum> {
        let first = group.pairs.first().ok_or("empty ranking group")?;
        if group.pairs.iter().any(|p| p.query() != first.query()) {
            return Err("mixed queries in ranking group".into());
        }
        Ok(Minimum {
            cost: exact(&mut self.0, first)?,
            ids: vec![first.id()],
            work: Work::default(),
        })
    }

    /// Tighten the inclusive WFA2 limit after every improvement.
    pub fn running(&mut self, group: &Batch) -> Result<Minimum> {
        let mut best = self.seed(group)?;
        for pair in &group.pairs[1..] {
            if loses(pair, best.cost) {
                best.work.length_skips += 1;
                continue;
            }
            best.work.attempts += 1;
            match self.0.bounded(pair, best.cost)?.score {
                Score::Complete(cost) => best.include(pair.id(), cost),
                Score::OverLimit => best.work.misses += 1,
            }
        }
        Ok(best)
    }

    /// Same fixed-bound schedule as Metal, with native WFA2 attempts.
    pub fn fixed(&mut self, group: &Batch, limit: u32) -> Result<Minimum> {
        self.batch(group, limit, |cpu, batch| {
            Ok(batch.score_with(|pairs| pairs.iter().map(|p| cpu.bounded(p, limit)).collect())?)
        })
    }

    #[cfg(feature = "gpu")]
    pub fn metal(&mut self, group: &Batch, gpu: &mut crate::gpu::GpuScorer) -> Result<Minimum> {
        self.batch(group, gpu.score_limit(), |_, batch| Ok(gpu.score(batch)?))
    }

    fn batch(
        &mut self,
        group: &Batch,
        limit: u32,
        score: impl FnOnce(&mut Aligner, &Batch) -> Result<Vec<PairResult>>,
    ) -> Result<Minimum> {
        let mut best = self.seed(group)?;
        let pending = Batch::new(
            group.pairs[1..]
                .iter()
                .copied()
                .filter(|p| !loses(p, best.cost))
                .collect(),
        )?;
        best.work.attempts = pending.pairs.len();
        best.work.length_skips = group.pairs.len() - 1 - best.work.attempts;
        if pending.pairs.is_empty() {
            return Ok(best);
        }
        // Both backends validate count and IDs via Batch::score_with.
        let results = score(&mut self.0, &pending)?;
        // If any attempt completed, its cost is <= S. No miss can tie
        // it, even if that miss came earlier in input order.
        for result in results {
            match result.score {
                Score::Complete(cost) if cost <= limit => best.include(result.id, cost),
                Score::Complete(_) => return Err("completion above inclusive bound".into()),
                Score::OverLimit => best.work.misses += 1,
            }
        }
        if best.cost > limit {
            // Seed > S and ALL attempts missed. S+1 could still tie.
            for pair in &pending.pairs {
                best.include(pair.id(), exact(&mut self.0, pair)?);
                best.work.recovered += 1;
            }
        }
        Ok(best)
    }
}

#[cfg(test)]
mod tests;
