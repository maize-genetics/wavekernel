//! Benchmark-only instrumentation. The ordinary pool never reads a clock per pair.
use super::*;
use serde::Serialize;
use std::{cmp::Reverse, sync::Mutex, time::Instant};

pub(crate) use super::excess::eligible as excess_eligible;

#[derive(Serialize)]
pub(crate) struct Task {
    pub id: u32,
    query_len: usize,
    candidate_len: usize,
    difference: usize,
    worker: usize,
    start_ns: u128,
    finish_ns: u128,
    cost: Option<u32>,
    outcome: &'static str,
}

pub(crate) struct Trace(Vec<Mutex<Vec<Task>>>);

pub(crate) fn workers(cpu: &CpuScorer) -> usize {
    match &cpu.0 {
        Execution::Serial(_) => 1,
        Execution::Parallel(pool) => pool.current_num_threads(),
    }
}

impl Trace {
    pub fn new(workers: usize) -> Self {
        Self((0..workers).map(|_| Mutex::default()).collect())
    }

    pub fn tasks(self) -> impl Iterator<Item = Task> {
        self.0.into_iter().flat_map(|v| v.into_inner().unwrap())
    }

    fn score(
        &self,
        cpu: &mut CpuScorer,
        batch: &Batch<'_>,
        start: Instant,
        align: impl Fn(&Pair<'_>) -> Result<PairResult, CpuError> + Sync,
    ) -> Result<Vec<PairResult>, BatchError<CpuError>> {
        let Execution::Parallel(pool) = &cpu.0 else {
            return Err(BatchError::Backend(CpuError::Workers(1)));
        };
        batch.score_with(|pairs| {
            pool.install(|| {
                pairs
                    .par_iter()
                    .map(|pair| {
                        let worker = rayon::current_thread_index().unwrap();
                        let start_ns = start.elapsed().as_nanos();
                        let result = align(pair);
                        let finish_ns = start.elapsed().as_nanos();
                        let cost = match &result {
                            Ok(PairResult {
                                score: Score::Complete(c),
                                ..
                            }) => Some(*c),
                            _ => None,
                        };
                        let (q, c) = (pair.query().len(), pair.candidate().len());
                        // Only this worker appends to its buffer; no shared log lock.
                        self.0[worker].lock().unwrap().push(Task {
                            id: pair.id(),
                            query_len: q,
                            candidate_len: c,
                            difference: q.abs_diff(c),
                            worker,
                            start_ns,
                            finish_ns,
                            cost,
                            outcome: if cost.is_some() { "complete" } else { "error" },
                        });
                        result
                    })
                    .collect()
            })
        })
    }
}

pub(crate) fn initial(
    cpu: &mut CpuScorer,
    batch: &Batch<'_>,
    descending: bool,
    trace: Option<&Trace>,
    start: Instant,
) -> Result<Vec<PairResult>, BatchError<CpuError>> {
    let mut score = |b: &Batch<'_>| match trace {
        Some(t) => t.score(cpu, b, start, score_on_worker),
        None => cpu.score(b),
    };
    if descending {
        reordered(batch, score)
    } else {
        score(batch)
    }
}

pub(crate) fn excess_initial(
    cpu: &mut CpuScorer,
    batch: &Batch<'_>,
    trace: Option<&Trace>,
    start: Instant,
) -> Result<Vec<PairResult>, BatchError<CpuError>> {
    if let Some(t) = trace {
        return t.score(cpu, batch, start, excess::score);
    }
    let Execution::Parallel(pool) = &cpu.0 else {
        return Err(BatchError::Backend(CpuError::Workers(1)));
    };
    batch.score_with(|pairs| pool.install(|| pairs.par_iter().map(excess::score).collect()))
}

fn reordered(
    batch: &Batch<'_>,
    score: impl FnOnce(&Batch<'_>) -> Result<Vec<PairResult>, BatchError<CpuError>>,
) -> Result<Vec<PairResult>, BatchError<CpuError>> {
    let mut order: Vec<_> = (0..batch.pairs.len()).collect();
    order.sort_unstable_by_key(|&i| {
        let p = batch.pairs[i];
        (Reverse(p.query().len().abs_diff(p.candidate().len())), i)
    });
    // A permutation of a validated batch retains unique IDs and borrows all bases.
    let sorted = Batch {
        pairs: order.iter().map(|&i| batch.pairs[i]).collect(),
    };
    let scores = score(&sorted)?;
    let mut restored = vec![
        PairResult {
            id: 0,
            score: Score::OverLimit
        };
        order.len()
    ];
    for (i, r) in order.into_iter().zip(scores) {
        restored[i] = r;
    }
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excess_and_wfa2_share_a_pool_in_input_order() {
        let mut cpu = CpuScorer::new(4).unwrap();
        assert_eq!(workers(&cpu), 4);
        let long = vec![b'A'; 6005];
        let b = Batch::new(vec![
            Pair::new(70, b"ACGT", &long).unwrap(),
            Pair::new(1, b"", b"").unwrap(),
            Pair::new(9, &long, b"ACGT").unwrap(),
        ])
        .unwrap();
        assert_eq!(b.pairs.iter().filter(|p| excess_eligible(p)).count(), 2);
        let trace = Trace::new(4);
        for t in [None, Some(&trace)] {
            assert_eq!(
                excess_initial(&mut cpu, &b, t, Instant::now()).unwrap(),
                cpu.score(&b).unwrap()
            );
        }
        assert_eq!(trace.tasks().count(), 3);
    }

    #[test]
    fn ordered_trace_and_failures() {
        let mut cpu = CpuScorer::new(4).unwrap();
        let mut pairs = vec![
            Pair::new(82, b"", b"").unwrap(),
            Pair::new(701, b"T", b"ACGT").unwrap(),
            Pair::new(3, b"ACG", b"").unwrap(),
            Pair::new(0, b"AC", b"T").unwrap(),
        ];
        for reverse in [false, true] {
            if reverse {
                pairs.reverse();
            }
            for n in [0, 1, pairs.len()] {
                let b = Batch::new(pairs[..n].to_vec()).unwrap();
                let truth = CpuScorer::new(1).unwrap().score(&b).unwrap();
                for descending in [false, true] {
                    let trace = Trace::new(4);
                    let got =
                        initial(&mut cpu, &b, descending, Some(&trace), Instant::now()).unwrap();
                    assert_eq!(got, truth);
                    assert_eq!(trace.tasks().count(), n);
                    assert_eq!(
                        initial(&mut cpu, &b, descending, None, Instant::now()).unwrap(),
                        truth
                    );
                }
            }
            let b = Batch::new(pairs.clone()).unwrap();
            let err = reordered(&b, |sorted| {
                let ids: Vec<_> = sorted.pairs.iter().map(Pair::id).collect();
                assert_eq!(
                    ids,
                    if reverse {
                        [3, 701, 0, 82]
                    } else {
                        [701, 3, 0, 82]
                    }
                );
                Err(BatchError::Backend(CpuError::Length { id: 701 }))
            });
            assert!(matches!(
                err,
                Err(BatchError::Backend(CpuError::Length { id: 701 }))
            ));
        }
    }
}
