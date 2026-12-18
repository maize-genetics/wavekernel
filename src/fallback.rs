//! Exact Metal scoring with WFA2 recovery and optional proven length bypass.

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

/// Exact scores in input order. Bypassed pairs never enter the GPU batch.
#[derive(Debug)]
pub struct RoutedBatch {
    pub results: Vec<PairResult>,
    pub bypassed: usize,
    pub submitted: usize,
    pub gpu_completed: usize,
    pub recovered: usize,
}

// Retained for the paired benchmark's untimed raw-capacity checks.
pub(crate) struct Dispatch {
    pub batch: RoutedBatch,
    pub indices: Vec<usize>,
    pub raw: Vec<PairResult>,
    pub grouping: Duration,
    pub copy: Duration,
    pub cpu: Duration,
    pub gpu: Duration,
    pub recovery: Duration,
    pub restore: Duration,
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

    /// Score proven misses first on the same pool used for subsequent recovery.
    /// Use `score` instead to observe raw capacity for every input.
    pub fn score_with_length_bypass(
        &mut self,
        batch: &Batch<'_>,
    ) -> Result<RoutedBatch, ExactError> {
        Ok(dispatch(batch, &mut self.cpu, &mut self.gpu, true)?.batch)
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

pub(crate) fn dispatch(
    batch: &Batch<'_>,
    cpu: &mut CpuScorer,
    gpu: &mut GpuScorer,
    bypass: bool,
) -> Result<Dispatch, ExactError> {
    route(
        batch,
        gpu.score_limit(),
        bypass,
        |_, b| cpu.score(b),
        |b| gpu.score(b),
    )
}

pub(crate) fn route(
    batch: &Batch<'_>,
    limit: u32,
    bypass: bool,
    mut cpu: impl FnMut(bool, &Batch<'_>) -> Result<Vec<PairResult>, BatchError<CpuError>>,
    gpu: impl FnOnce(&Batch<'_>) -> Result<Vec<PairResult>, BatchError<GpuError>>,
) -> Result<Dispatch, ExactError> {
    let start = Instant::now();
    let positions = 0..batch.pairs.len();
    let (assigned, indices): (Vec<_>, Vec<_>) = if bypass {
        positions.partition(|&i| crate::GLOBAL.exceeds_limit(&batch.pairs[i], limit))
    } else {
        (vec![], positions.collect())
    };
    let grouping = start.elapsed();
    let start = Instant::now();
    // Subsets of a validated batch retain unique IDs. Borrow the original
    // unchanged when nothing was routed away (including the control).
    let subset = |positions: &[usize]| Batch {
        pairs: positions.iter().map(|&i| batch.pairs[i]).collect(),
    };
    let left = subset(&assigned);
    let right = (!assigned.is_empty()).then(|| subset(&indices));
    let eligible = right.as_ref().unwrap_or(batch);
    let copy = start.elapsed();
    let start = Instant::now();
    let initial = if assigned.is_empty() {
        vec![]
    } else {
        cpu(false, &left)?
    };
    let cpu_time = start.elapsed();
    let start = Instant::now();
    let raw = if indices.is_empty() {
        vec![]
    } else {
        gpu(eligible)?
    };
    let gpu_time = start.elapsed();
    let exact = recover(eligible, limit, Ok(raw), |b| cpu(true, b))?;
    let start = Instant::now();
    let results = if assigned.is_empty() {
        exact.results
    } else if indices.is_empty() {
        initial
    } else {
        let mut merged = vec![
            PairResult {
                id: 0,
                score: Score::OverLimit
            };
            batch.pairs.len()
        ];
        for (&i, r) in assigned
            .iter()
            .zip(initial)
            .chain(indices.iter().zip(exact.results))
        {
            merged[i] = r;
        }
        merged
    };
    Ok(Dispatch {
        batch: RoutedBatch {
            results,
            bypassed: assigned.len(),
            submitted: indices.len(),
            gpu_completed: exact.gpu_completed,
            recovered: exact.fallback_count,
        },
        indices,
        raw: exact.raw_gpu,
        grouping,
        copy,
        cpu: if assigned.is_empty() {
            Duration::ZERO
        } else {
            cpu_time
        },
        gpu: gpu_time,
        recovery: exact.fallback_elapsed,
        restore: start.elapsed(),
    })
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
    fn bypass_and_recovery_are_distinct_ordered_jobs() {
        let b = Batch::new(vec![
            Pair::new(81, b"ACT", b"A").unwrap(),
            Pair::new(42, b"A", b"T").unwrap(),
            Pair::new(u32::MAX, b"AAA", b"TTT").unwrap(),
            Pair::new(0, b"", b"AA").unwrap(),
            Pair::new(5, b"AC", b"A").unwrap(),
        ])
        .unwrap();
        let mut pool = CpuScorer::new(2).unwrap();
        let mut jobs = vec![];
        let call = route(
            &b,
            2,
            true,
            |_, sub| {
                jobs.push(sub.pairs.iter().map(Pair::id).collect::<Vec<_>>());
                pool.score(sub)
            },
            |sub| {
                assert_eq!(sub.pairs, [b.pairs[1], b.pairs[2], b.pairs[4]]);
                Ok(vec![
                    result(42, Score::Complete(1)),
                    result(u32::MAX, Score::OverLimit),
                    result(5, Score::Complete(2)),
                ])
            },
        )
        .unwrap()
        .batch;
        assert_eq!(jobs, [vec![81, 0], vec![u32::MAX]]);
        assert_eq!(
            (
                call.bypassed,
                call.submitted,
                call.gpu_completed,
                call.recovered
            ),
            (2, 3, 2, 1)
        );
        assert_eq!(call.results, CpuScorer::new(1).unwrap().score(&b).unwrap());
    }

    #[test]
    fn descending_initial_keeps_boundaries_recovery_and_failures() {
        use crate::cpu::diagnostic::{Trace, initial};
        let mut cpu = CpuScorer::new(4).unwrap();
        let mut single = CpuScorer::new(1).unwrap();
        let a = [b'A'; 289];
        let t = [b'T'; 289];
        for limit in [64, 288] {
            let n = limit as usize;
            let mut pairs = [
                Pair::new(100, &a[..n], b"").unwrap(),
                Pair::new(1, &a[..n - 1], b"").unwrap(),
                Pair::new(799, b"", &a[..n + 1]).unwrap(),
                Pair::new(2, &a, &t).unwrap(),
                Pair::new(10, b"", &a[..n]).unwrap(),
            ];
            for _ in 0..2 {
                let b = Batch::new(pairs.to_vec()).unwrap();
                let truth = single.score(&b).unwrap();
                let trace = Trace::new(4);
                let d = route(
                    &b,
                    limit,
                    true,
                    |recovery, sub| {
                        if recovery {
                            assert_eq!(sub.pairs.len(), 1);
                            assert_eq!(sub.pairs[0].id(), 2);
                            cpu.score(sub)
                        } else {
                            initial(&mut cpu, sub, true, Some(&trace), Instant::now())
                        }
                    },
                    |sub| {
                        let mut raw = single.score(sub).unwrap();
                        for r in &mut raw {
                            if matches!(r.score, Score::Complete(c) if c > limit) {
                                r.score = Score::OverLimit;
                            }
                        }
                        Ok(raw)
                    },
                )
                .unwrap();
                assert_eq!(d.batch.results, truth);
                assert_eq!(
                    (d.batch.bypassed, d.batch.gpu_completed, d.batch.recovered),
                    (3, 1, 1)
                );
                assert_eq!(trace.tasks().count(), 3);
                let err = route(
                    &b,
                    limit,
                    true,
                    |recovery, sub| {
                        assert!(!recovery);
                        initial(&mut cpu, sub, true, None, Instant::now())
                    },
                    |_| Err(BatchError::Backend(GpuError::Device("injected".into()))),
                );
                assert!(matches!(err, Err(ExactError::Gpu(_))));
                pairs.reverse();
            }
        }
    }

    #[test]
    fn descending_skips_empty_owners_and_never_masks_recovery_errors() {
        use crate::cpu::diagnostic::initial;
        let mut pool = CpuScorer::new(4).unwrap();
        let only_cpu = Batch::new(vec![Pair::new(10, b"", b"AC").unwrap()]).unwrap();
        let call = route(
            &only_cpu,
            2,
            true,
            |recovery, sub| {
                assert!(!recovery);
                initial(&mut pool, sub, true, None, Instant::now())
            },
            |_| panic!("no GPU jobs"),
        )
        .unwrap();
        assert_eq!(call.batch.results, [result(10, Score::Complete(3))]);
        let no_bypass = Batch::new(vec![Pair::new(6, b"AAA", b"TTT").unwrap()]).unwrap();
        let err = route(
            &no_bypass,
            2,
            true,
            |recovery, _| {
                assert!(recovery);
                Err(BatchError::Backend(CpuError::Allocation))
            },
            |_| Ok(vec![result(6, Score::OverLimit)]),
        );
        assert!(matches!(
            err,
            Err(ExactError::Cpu(BatchError::Backend(CpuError::Allocation)))
        ));
    }

    #[test]
    fn no_empty_jobs_and_no_recovery_on_errors() {
        let empty = Batch::new(vec![]).unwrap();
        let call = route(&empty, 288, true, |_, _| panic!(), |_| panic!()).unwrap();
        assert!(call.batch.results.is_empty());
        let all = Batch::new(vec![Pair::new(7, b"", b"AC").unwrap()]).unwrap();
        let mut cpu = CpuScorer::new(1).unwrap();
        let call = route(&all, 2, true, |_, b| cpu.score(b), |_| panic!()).unwrap();
        assert_eq!(call.batch.results, cpu.score(&all).unwrap());
        assert_eq!((call.batch.bypassed, call.batch.submitted), (1, 0));
        let failed = route(
            &all,
            2,
            true,
            |_, _| Err(BatchError::Backend(CpuError::Allocation)),
            |_| panic!(),
        );
        assert!(matches!(failed, Err(ExactError::Cpu(_))));
        let failed = route(
            &all,
            3,
            true,
            |_, _| panic!(),
            |_| Err(BatchError::Backend(GpuError::TooLarge(7))),
        );
        assert!(matches!(failed, Err(ExactError::Gpu(_))));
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
