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

/// Exact minima in query order, plus bounded diagnostic results for the
/// flattened attempts only. Raw IDs are temporary positions, not caller IDs.
#[cfg(any(feature = "gpu", test))]
#[derive(Debug)]
pub struct GroupRanking {
    pub minima: Vec<Minimum>,
    pub raw_gpu: Vec<PairResult>,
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

    /// Score every candidate inline, without length exclusions or a step limit.
    pub fn exhaustive(&mut self, group: &Batch) -> Result<Minimum> {
        let mut best = self.seed(group)?;
        for pair in &group.pairs[1..] {
            best.include(pair.id(), exact(&mut self.0, pair)?);
        }
        Ok(best)
    }

    /// Tighten the inclusive WFA2 limit after every improvement.
    pub fn running(&mut self, group: &Batch) -> Result<Minimum> {
        let mut best = self.seed(group)?;
        for pair in &group.pairs[1..] {
            if pair.length_exceeds(best.cost) {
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

    /// Return the exact minimum and all tied IDs in input order, not every
    /// score. Requires a nonempty group with identical query bytes. `limit`
    /// is inclusive for WFA2 attempts; unresolved contenders are recovered
    /// when the minimum could be above the limit.
    ///
    /// ```
    /// use wavekernel::{Batch, Pair, rank::Ranker};
    ///
    /// let group = Batch::new(vec![
    ///     Pair::new(90, b"AC", b"AT")?,
    ///     Pair::new(7, b"AC", b"GC")?,
    /// ])?;
    /// let best = Ranker::new()?.fixed(&group, 0)?;
    /// assert_eq!(best.cost, 1);
    /// assert_eq!(best.ids, [90, 7]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn fixed(&mut self, group: &Batch, limit: u32) -> Result<Minimum> {
        self.batch(group, limit, |cpu, batch| {
            Ok(batch.score_with(|pairs| pairs.iter().map(|p| cpu.bounded(p, limit)).collect())?)
        })
    }

    #[cfg(feature = "gpu")]
    pub fn metal(&mut self, group: &Batch, gpu: &mut crate::gpu::GpuScorer) -> Result<Minimum> {
        self.batch(group, gpu.score_limit(), |_, batch| Ok(gpu.score(batch)?))
    }

    /// Seed independent queries inline, then share a single bounded Metal
    /// batch. IDs need only be unique within each nonempty query group.
    #[cfg(feature = "gpu")]
    pub fn metal_groups(
        &mut self,
        groups: &[Batch],
        gpu: &mut crate::gpu::GpuScorer,
    ) -> Result<GroupRanking> {
        self.grouped(groups, gpu.score_limit(), |batch| Ok(gpu.score(batch)?))
    }

    #[cfg(any(feature = "gpu", test))]
    fn grouped(
        &mut self,
        groups: &[Batch],
        limit: u32,
        score: impl FnOnce(&Batch) -> Result<Vec<PairResult>>,
    ) -> Result<GroupRanking> {
        let mut minima = Vec::with_capacity(groups.len());
        let mut pending = Vec::new();
        let mut origins = Vec::new();
        for (g, group) in groups.iter().enumerate() {
            let mut best = self.seed(group)?;
            for (i, pair) in group.pairs.iter().enumerate().skip(1) {
                if pair.length_exceeds(best.cost) {
                    best.work.length_skips += 1;
                    continue;
                }
                // Reuse the validated, borrowed sequences. Temporary IDs
                // are dense across groups; preserve the original pair for
                // both tie assembly and any exact recovery.
                let id = u32::try_from(pending.len())?;
                pending.push(Pair { id, ..*pair });
                origins.push((g, i));
                best.work.attempts += 1;
            }
            minima.push(best);
        }
        let pending = Batch::new(pending)?;
        let raw_gpu = if origins.is_empty() {
            Vec::new()
        } else {
            score(&pending)?
        };
        if raw_gpu.len() != origins.len() {
            return Err("wrong grouped result count".into());
        }
        for (id, (&(g, i), result)) in origins.iter().zip(&raw_gpu).enumerate() {
            if result.id as usize != id {
                return Err("wrong grouped result ID".into());
            }
            let best = &mut minima[g];
            match result.score {
                Score::Complete(c) if c <= limit => best.include(groups[g].pairs[i].id(), c),
                Score::Complete(_) => return Err("completion above inclusive bound".into()),
                Score::OverLimit => best.work.misses += 1,
            }
        }
        // Decide independently, after seeing every completion. If best > S
        // all this group's attempts missed, and even S+1 can still tie.
        let mut offset = 0;
        for (group, best) in groups.iter().zip(&mut minima) {
            let end = offset + best.work.attempts;
            if best.cost > limit {
                for &(_, i) in &origins[offset..end] {
                    let pair = &group.pairs[i];
                    best.include(pair.id(), exact(&mut self.0, pair)?);
                    best.work.recovered += 1;
                }
            }
            offset = end;
        }
        Ok(GroupRanking { minima, raw_gpu })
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
                .filter(|p| !p.length_exceeds(best.cost))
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
