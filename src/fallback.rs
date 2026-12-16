//! Exact Metal scoring with WFA2 recovery only for explicit capacity misses.

use crate::bench::profile::Phases;
use crate::cpu::{CpuError, CpuScorer};
use crate::gpu::{GpuError, GpuScorer};
use crate::{Batch, BatchError, PairResult, Score};
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum ExactError {
    #[error("GPU: {0}")]
    Gpu(#[from] BatchError<GpuError>),
    #[error("WFA2 recovery: {0}")]
    Cpu(#[from] BatchError<CpuError>),
    #[error("pair {id}: GPU reported over limit {limit}, WFA2 returned {score:?}")]
    InconsistentMiss { id: u32, limit: u32, score: Score },
}

#[derive(Debug)]
pub struct ExactBatch {
    /// Original bounded scores, including every `OverLimit`.
    pub raw_gpu: Vec<PairResult>,
    /// Complete scores in the same order.
    pub results: Vec<PairResult>,
    pub gpu_completed: usize,
    pub fallback_count: usize,
    /// Host time for gathering, WFA2 and scattering; zero without misses.
    pub fallback_elapsed: Duration,
}

/// Reuse both the GPU pipeline and the configured WFA2 workers across calls.
pub struct ExactScorer {
    gpu: GpuScorer,
    cpu: CpuScorer,
}

impl ExactScorer {
    pub fn new(fallback_workers: usize) -> Result<Self, ExactError> {
        let gpu = GpuScorer::new().map_err(BatchError::Backend)?;
        Self::with_gpu(gpu, fallback_workers)
    }

    pub fn new_profiled(fallback_workers: usize) -> Result<Self, ExactError> {
        let gpu = GpuScorer::new_profiled().map_err(BatchError::Backend)?;
        Self::with_gpu(gpu, fallback_workers)
    }

    /// Pair a precompiled scoring pipeline with the usual exact recovery path.
    pub fn with_gpu(gpu: GpuScorer, fallback_workers: usize) -> Result<Self, ExactError> {
        let cpu = CpuScorer::new(fallback_workers).map_err(BatchError::Backend)?;
        Ok(Self { gpu, cpu })
    }

    pub fn score_limit(&self) -> u32 {
        self.gpu.score_limit()
    }

    pub fn gpu(&self) -> &GpuScorer {
        &self.gpu
    }

    pub fn adapter_info(&self) -> wgpu::AdapterInfo {
        self.gpu.adapter_info()
    }

    pub fn score(&mut self, batch: &Batch<'_>) -> Result<ExactBatch, ExactError> {
        recover(batch, self.score_limit(), self.gpu.score(batch), |subset| {
            self.cpu.score(subset)
        })
    }

    pub(crate) fn stream(
        &mut self,
        batches: &[Batch<'_>],
        depth: usize,
        mut deliver: impl FnMut(ExactBatch),
    ) -> Result<crate::bench::stream::Stats, String> {
        let limit = self.score_limit();
        self.gpu.stream(batches, depth, |batch, raw| {
            let scored = recover(batch, limit, Ok(raw), |subset| self.cpu.score(subset))
                .map_err(|e| e.to_string())?;
            deliver(scored);
            Ok(())
        })
    }

    pub fn timestamp_period_ns(&self) -> Option<f32> {
        self.gpu.timestamp_period_ns()
    }

    /// As in `score`, recovery is recorded separately in `fallback_elapsed`.
    pub fn score_profiled(
        &mut self,
        batch: &Batch<'_>,
        phases: &mut Phases,
    ) -> Result<ExactBatch, ExactError> {
        let raw = self.gpu.score_profiled(batch, phases);
        recover(batch, self.score_limit(), raw, |subset| {
            self.cpu.score(subset)
        })
    }
}

// Both scorers use Batch::score_with to validate result counts and IDs.
fn recover(
    batch: &Batch<'_>,
    limit: u32,
    gpu: Result<Vec<PairResult>, BatchError<GpuError>>,
    fallback: impl FnOnce(&Batch<'_>) -> Result<Vec<PairResult>, BatchError<CpuError>>,
) -> Result<ExactBatch, ExactError> {
    let raw_gpu = gpu?;
    let mut results = raw_gpu.clone();
    let start = Instant::now();
    let positions: Vec<_> = raw_gpu
        .iter()
        .enumerate()
        .filter_map(|(i, r)| (r.score == Score::OverLimit).then_some(i))
        .collect();
    let fallback_count = positions.len();
    let mut fallback_elapsed = Duration::ZERO;
    if fallback_count > 0 {
        // A subsequence of the validated input already has unique IDs.
        let subset = Batch {
            pairs: positions.iter().map(|&i| batch.pairs[i]).collect(),
        };
        for (i, recovered) in positions.into_iter().zip(fallback(&subset)?) {
            if !matches!(recovered.score, Score::Complete(cost) if cost > limit) {
                return Err(ExactError::InconsistentMiss {
                    id: recovered.id,
                    limit,
                    score: recovered.score,
                });
            }
            results[i] = recovered;
        }
        fallback_elapsed = start.elapsed();
    }
    Ok(ExactBatch {
        gpu_completed: raw_gpu.len() - fallback_count,
        raw_gpu,
        results,
        fallback_count,
        fallback_elapsed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pair;

    fn batch() -> Batch<'static> {
        Batch::new(vec![
            Pair::new(42, b"AC", b"").unwrap(),
            Pair::new(0, b"A", b"A").unwrap(),
            Pair::new(7, b"", b"GTA").unwrap(),
        ])
        .unwrap()
    }

    fn result(id: u32, score: Score) -> PairResult {
        PairResult { id, score }
    }

    #[test]
    fn a_complete_batch_never_calls_cpu() {
        let raw = vec![
            result(42, Score::Complete(3)),
            result(0, Score::Complete(0)),
            result(7, Score::Complete(4)),
        ];
        let report = recover(&batch(), 4, Ok(raw.clone()), |_| {
            panic!("unexpected fallback")
        })
        .unwrap();
        assert_eq!(report.results, raw);
        assert_eq!(
            (report.fallback_count, report.fallback_elapsed),
            (0, Duration::ZERO)
        );
    }

    #[test]
    fn only_misses_reach_cpu_and_completed_costs_are_never_repaired() {
        let raw = vec![
            result(42, Score::OverLimit),
            result(0, Score::Complete(1)), // deliberately wrong
            result(7, Score::OverLimit),
        ];
        let report = recover(&batch(), 2, Ok(raw.clone()), |subset| {
            assert_eq!(
                subset.pairs.iter().map(Pair::id).collect::<Vec<_>>(),
                [42, 7]
            );
            Ok(vec![
                result(42, Score::Complete(3)),
                result(7, Score::Complete(4)),
            ])
        })
        .unwrap();
        assert_eq!(report.raw_gpu, raw);
        assert_eq!(report.results[1], raw[1]);
        assert_eq!((report.gpu_completed, report.fallback_count), (1, 2));
    }

    #[test]
    fn gpu_and_contract_errors_never_call_cpu() {
        for error in [
            BatchError::Backend(GpuError::Device("injected loss".into())),
            BatchError::Backend(GpuError::TooLarge(42)),
            BatchError::ResultCount {
                expected: 3,
                actual: 0,
            },
            BatchError::UnexpectedId {
                index: 0,
                expected: 42,
                actual: 7,
            },
        ] {
            let outcome = recover(&batch(), 2, Err(error), |_| panic!("unexpected fallback"));
            assert!(matches!(outcome, Err(ExactError::Gpu(_))));
        }
    }

    #[test]
    fn failed_recovery_and_false_misses_abort() {
        let raw = || {
            Ok(vec![
                result(42, Score::Complete(3)),
                result(0, Score::Complete(0)),
                result(7, Score::OverLimit),
            ])
        };
        let failed = recover(&batch(), 3, raw(), |_| {
            Err(BatchError::Backend(CpuError::Allocation))
        });
        assert!(matches!(failed, Err(ExactError::Cpu(_))));
        for score in [Score::OverLimit, Score::Complete(3)] {
            let bad = recover(&batch(), 3, raw(), |_| Ok(vec![result(7, score)]));
            assert!(matches!(
                bad,
                Err(ExactError::InconsistentMiss { id: 7, .. })
            ));
        }
    }
}
