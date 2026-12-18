//! Benchmark-only instrumentation. The ordinary pool never reads a clock per pair.
use super::*;
use serde::Serialize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{cmp::Reverse, sync::Mutex, time::Instant};

#[cfg(all(test, feature = "gpu"))]
pub(crate) mod metal;

#[cfg(test)]
mod compare;

#[cfg(test)]
pub(crate) use super::excess::p3;
pub(crate) use super::excess::{eligible as excess_eligible, expanded as expanded_eligible};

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
    parallel(cpu, batch, trace, start, excess::score)
}

pub(crate) fn expanded_initial(
    cpu: &mut CpuScorer,
    batch: &Batch<'_>,
    trace: Option<&Trace>,
    start: Instant,
) -> Result<Vec<PairResult>, BatchError<CpuError>> {
    parallel(cpu, batch, trace, start, excess::score_expanded)
}

/// P2B and Epic 4 P1. P1 always runs uncapped.
#[derive(Clone, Copy, Serialize)]
pub(crate) struct GapRange {
    pub minimum: usize,
    pub cap_below_4000: Option<usize>,
}

#[derive(Default, Serialize)]
pub(crate) struct Attempts {
    excess: AtomicUsize,
    restarts: AtomicUsize,
}

impl GapRange {
    pub fn routes(self, pair: &Pair<'_>) -> bool {
        excess::in_range(pair, self.minimum)
    }

    pub fn score(
        self,
        cpu: &mut CpuScorer,
        batch: &Batch<'_>,
        trace: Option<&Trace>,
        start: Instant,
        counts: &Attempts,
    ) -> Result<Vec<PairResult>, BatchError<CpuError>> {
        parallel(cpu, batch, trace, start, |p| {
            if !self.routes(p) {
                return score_on_worker(p);
            }
            counts.excess.fetch_add(1, Ordering::Relaxed);
            let (a, b) = (p.query(), p.candidate());
            let cap = self
                .cap_below_4000
                .filter(|_| a.len().abs_diff(b.len()) < 4000);
            match excess::bounded_cost(a, b, cap.unwrap_or(usize::MAX)) {
                Some(cost) => Ok(PairResult {
                    id: p.id(),
                    score: Score::Complete(cost),
                }),
                None => {
                    assert!(
                        cap.is_some(),
                        "uncapped wavefront exhausted its proven bound"
                    );
                    counts.restarts.fetch_add(1, Ordering::Relaxed);
                    score_on_worker(p)
                }
            }
        })
    }
}

pub(crate) fn parallel(
    cpu: &mut CpuScorer,
    batch: &Batch<'_>,
    trace: Option<&Trace>,
    start: Instant,
    align: impl Fn(&Pair<'_>) -> Result<PairResult, CpuError> + Sync + Send,
) -> Result<Vec<PairResult>, BatchError<CpuError>> {
    if let Some(t) = trace {
        return t.score(cpu, batch, start, align);
    }
    let Execution::Parallel(pool) = &cpu.0 else {
        return Err(BatchError::Backend(CpuError::Workers(1)));
    };
    batch.score_with(|pairs| pool.install(|| pairs.par_iter().map(align).collect()))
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

    // tools/wk_long_workers.py supplies only the strict development rows.
    // Keep the instrumented pass out of ordinary CpuScorer timings.
    #[test]
    #[ignore = "Epic 6 P1 development worker; requires ordered TSV on stdin"]
    fn strict_loci() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        use sha2::{Digest, Sha256};
        use std::io::{Read, stdin};

        let mut input = String::new();
        stdin().read_to_string(&mut input)?;
        let (config, data) = input.split_once('\n').ok_or("missing configuration")?;
        let (count, mode) = config.split_once(' ').ok_or("missing mode")?;
        let count = count.parse::<usize>()?;
        assert!(matches!(count, 1 | 4 | 10) && matches!(mode, "score" | "trace"));
        let mut pairs = Vec::new();
        for (i, line) in data.lines().enumerate() {
            let mut fields = line.split('\t');
            let id = fields.next().unwrap().parse::<u32>()?;
            let q = fields.next().ok_or("missing query")?.as_bytes();
            let c = fields.next().ok_or("missing candidate")?.as_bytes();
            assert!(fields.next().is_none() && id as usize == i);
            assert!(q.len() == 100_000 && c.len() <= 100_000);
            pairs.push(Pair::new(id, q, c)?);
        }
        assert_eq!(pairs.len(), 16);
        let batch = Batch::new(pairs)?;
        let setup = Instant::now();
        let mut cpu = CpuScorer::new(count)?;
        let setup_ns = setup.elapsed().as_nanos();
        let trace = (mode == "trace").then(|| Trace::new(count));
        let start = Instant::now();
        let scores = initial(&mut cpu, &batch, false, trace.as_ref(), start)?;
        let elapsed_ns = start.elapsed().as_nanos();
        let results: Vec<_> = scores
            .iter()
            .map(|r| match r.score {
                Score::Complete(cost) => (r.id, cost),
                _ => panic!("unresolved score"),
            })
            .collect();
        let tasks: Vec<_> = trace.into_iter().flat_map(Trace::tasks).collect();
        let mut digest = String::new();
        for byte in Sha256::digest(data.as_bytes()) {
            use std::fmt::Write;
            write!(digest, "{byte:02x}")?;
        }
        let row = json!({
            "workers": count, "mode": mode, "unit": "ns", "setup": setup_ns,
            "elapsed": elapsed_ns, "results": results, "tasks": tasks,
            "input_sha256": digest
        });
        println!("P1 {row}");
        Ok(())
    }

    #[test]
    fn excess_caps_are_inclusive_and_restart_only_the_intact_new_jobs() {
        let mut cpu = CpuScorer::new(4).unwrap();
        for cap in [64, 128, 256] {
            let range = GapRange {
                minimum: 1000,
                cap_below_4000: Some(cap),
            };
            for e in [cap - 1, cap, cap + 1] {
                // Completely divergent strings require m substitutions and one gap.
                let a = vec![b'A'; e - 1];
                let b = vec![b'C'; a.len() + 1000];
                let c = vec![b'C'; a.len() + 4000];
                let batch = Batch::new(vec![
                    Pair::new(42, &a, &b).unwrap(),
                    Pair::new(7, &b, &a).unwrap(),
                    Pair::new(0, &a, &c).unwrap(),
                    Pair::new(3, &a, &b[1..]).unwrap(),
                ])
                .unwrap();
                let truth = cpu.score(&batch).unwrap();
                assert_eq!(truth[0].score, Score::Complete((1000 + e) as u32));
                let counts = Attempts::default();
                assert_eq!(
                    range
                        .score(&mut cpu, &batch, None, Instant::now(), &counts)
                        .unwrap(),
                    truth
                );
                assert_eq!(counts.excess.into_inner(), 3);
                assert_eq!(counts.restarts.into_inner(), if e > cap { 2 } else { 0 });
            }
        }
    }

    #[test]
    fn excess_and_wfa2_share_a_pool_in_input_order() {
        let mut cpu = CpuScorer::new(4).unwrap();
        assert_eq!(workers(&cpu), 4);
        let long = vec![b'A'; 6005];
        let b = Batch::new(vec![
            Pair::new(70, b"ACGT", &long).unwrap(),
            Pair::new(1, b"", b"").unwrap(),
            Pair::new(44, b"ACGT", &long[..4004]).unwrap(),
            Pair::new(9, &long, b"ACGT").unwrap(),
        ])
        .unwrap();
        assert_eq!(b.pairs.iter().filter(|p| excess_eligible(p)).count(), 2);
        assert_eq!(b.pairs.iter().filter(|p| expanded_eligible(p)).count(), 3);
        let truth = cpu.score(&b).unwrap();
        for score in [excess_initial, expanded_initial] {
            let trace = Trace::new(4);
            for t in [None, Some(&trace)] {
                assert_eq!(score(&mut cpu, &b, t, Instant::now()).unwrap(), truth);
            }
            assert_eq!(trace.tasks().count(), 4);
        }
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
