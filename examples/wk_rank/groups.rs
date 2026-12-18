//! P3A: one task per full-window query. Never schedule individual candidates.
use super::*;
use rayon::prelude::*;
use std::cell::RefCell;

#[cfg(feature = "gpu")]
#[path = "groups/metal.rs"]
pub(super) mod metal;

const WORKERS: [usize; 3] = [1, 4, 10];
const BATCHES: [usize; 4] = [1, 4, 16, 48];
const METHODS: [Method; 3] = [Full, Running, Fixed];

enum Scheduler {
    Inline(Ranker),
    Parallel(rayon::ThreadPool),
}

thread_local! {
    // Each private pool owns its threads for the entire launch. Only the
    // borrowed inputs and owned answers travel between threads.
    static LOCAL: RefCell<Option<Ranker>> = const { RefCell::new(None) };
}

#[derive(Serialize)]
struct Answer<'a> {
    query: &'a str,
    outcome: Outcome,
    ready_ns: Option<u64>,
}

fn assemble(
    window: &WindowGroup,
    best: wavekernel::rank::Minimum,
    method: Method,
    trace: Option<Instant>,
) -> Answer<'_> {
    let outcome = Outcome {
        winners: best
            .ids
            .iter()
            .map(|&i| window.ids[i as usize].clone())
            .collect(),
        full_cost: Some(best.cost),
        short: false,
        work: (method != Full).then_some(best.work),
    };
    Answer {
        query: &window.query,
        outcome,
        ready_ns: trace.map(ns),
    }
}

#[derive(Serialize)]
struct Call<'a> {
    elapsed_ns: u64,
    answers: Vec<Answer<'a>>,
}

impl Scheduler {
    fn new(workers: usize) -> Result<Self> {
        if workers == 1 {
            return Ok(Self::Inline(Ranker::new()?));
        }
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .build()?;
        // Include native handle construction in cold setup, not first use.
        for result in pool.broadcast(|_| {
            Ranker::new()
                .map(|ranker| LOCAL.set(Some(ranker)))
                .map_err(|e| e.to_string())
        }) {
            result?;
        }
        Ok(Self::Parallel(pool))
    }

    fn call<'a>(&mut self, groups: &'a [Group], method: Method, trace: bool) -> Result<Call<'a>> {
        let start = Instant::now();
        let rank = |ranker: &mut Ranker, group: &'a Group| -> Result<Answer<'a>> {
            let window = &group.full;
            let input = batch(window)?;
            let best = match method {
                Full => ranker.exhaustive(&input)?,
                Running => ranker.running(&input)?,
                Fixed => ranker.fixed(&input, LIMIT)?,
                _ => return Err("unsupported group method".into()),
            };
            Ok(assemble(window, best, method, trace.then_some(start)))
        };
        let answers = match self {
            Self::Inline(cpu) => groups.iter().map(|g| rank(cpu, g)).collect::<Result<_>>()?,
            Self::Parallel(pool) => pool.install(|| {
                // Indexed collection restores query order, not completion order.
                groups
                    .par_iter()
                    .map(|g| {
                        LOCAL.with_borrow_mut(|slot| {
                            let cpu = slot.as_mut().ok_or("missing worker ranker")?;
                            rank(cpu, g).map_err(|e| format!("{}: {e}", g.full.query))
                        })
                    })
                    .collect::<std::result::Result<Vec<_>, String>>()
            })?,
        };
        Ok(Call {
            elapsed_ns: ns(start),
            answers,
        })
    }
}

#[derive(Serialize)]
struct Reference<'a> {
    query: &'a str,
    ids: &'a [String],
    full: Vec<u32>,
}

fn references(groups: &[Group]) -> Result<Vec<Reference<'_>>> {
    let mut oracle = CpuScorer::new(1)?;
    groups
        .iter()
        .map(|g| {
            Ok(Reference {
                query: &g.full.query,
                ids: &g.full.ids,
                full: costs(&oracle.score(&batch(&g.full)?)?)?,
            })
        })
        .collect()
}

fn verify(calls: &[Call], refs: &[Reference]) -> Result<()> {
    let mut answers = calls.iter().flat_map(|c| &c.answers);
    for r in refs {
        let answer = answers.next().ok_or("missing query")?;
        let cost = *r.full.iter().min().ok_or("empty reference")?;
        let ids = r
            .ids
            .iter()
            .zip(&r.full)
            .filter_map(|(id, &c)| (c == cost).then_some(id));
        if answer.query != r.query
            || answer.outcome.full_cost != Some(cost)
            || !ids.eq(&answer.outcome.winners)
        {
            return Err(format!("group parity failure at {}", r.query).into());
        }
    }
    if answers.next().is_some() {
        return Err("extra query".into());
    }
    Ok(())
}

#[derive(Serialize)]
struct Trial<'a> {
    trace: bool,
    batch: usize,
    trial: usize,
    position: usize,
    method: Method,
    workers: usize,
    calls: Vec<Call<'a>>,
}

pub(super) fn run() -> Result<()> {
    let groups = maize(development::groups()?)?;
    let refs = references(&groups)?;
    let mut schedulers = Vec::new();
    let mut setup = Vec::new();
    for workers in WORKERS {
        let start = Instant::now();
        schedulers.push(Scheduler::new(workers)?);
        setup.push(ns(start));
    }
    println!(
        "{}",
        json!({
            "schema":"wk-rank-groups-v1", "split":"development", "bp":1000,
            "manifest":development::DEVELOPMENT, "references":refs,
            "limit":LIMIT, "workers":WORKERS, "setup_ns":setup,
            "methods":METHODS, "batches":BATCHES, "warmups":2, "trials":TRIALS,
            "profile":env!("WK_PROFILE"), "rustc":env!("WK_RUSTC"),
            "wfa2":env!("WK_WFA2"), "metal":false
        })
    );
    let arms: Vec<_> = METHODS
        .into_iter()
        .flat_map(|m| (0..WORKERS.len()).map(move |i| (m, i)))
        .collect();
    for trace in [false, true] {
        for batch in BATCHES {
            let mut records = Vec::new();
            for round in 0..TRIALS + 2 {
                let trial = round.saturating_sub(2);
                let mut order = arms.clone();
                order.rotate_left((trial / 2) % arms.len());
                if round % 2 == 1 {
                    order.reverse();
                }
                for (position, (method, i)) in order.into_iter().enumerate() {
                    let calls = groups
                        .chunks(batch)
                        .map(|chunk| schedulers[i].call(chunk, method, trace))
                        .collect::<Result<Vec<_>>>()?;
                    verify(&calls, &refs)?;
                    if round >= 2 {
                        records.push(Trial {
                            trace,
                            batch,
                            trial,
                            position,
                            method,
                            workers: WORKERS[i],
                            calls,
                        });
                    }
                }
            }
            for record in records {
                println!("{}", serde_json::to_string(&record)?);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_queries_ties_and_recovery() {
        let mut groups = synthetic();
        let mut singleton = synthetic().remove(2);
        singleton.full.query = "singleton".into();
        singleton.full.ids.truncate(1);
        singleton.full.pairs.truncate(1);
        groups.push(singleton);
        let mut tied = synthetic().remove(0);
        tied.full.query = "all_tied".into();
        tied.full.pairs.fill((vec![], vec![]));
        groups.push(tied);
        let refs = references(&groups).unwrap();
        for workers in WORKERS {
            let mut scheduler = Scheduler::new(workers).unwrap();
            for method in METHODS {
                for batch in [1, 4, 6] {
                    let calls: Vec<_> = groups
                        .chunks(batch)
                        .map(|c| scheduler.call(c, method, true).unwrap())
                        .collect();
                    verify(&calls, &refs).unwrap();
                    if method == Fixed {
                        let miss = &calls
                            .iter()
                            .flat_map(|c| &c.answers)
                            .nth(1)
                            .unwrap()
                            .outcome;
                        assert_eq!(miss.winners, ["2", "4"]);
                        assert_eq!(miss.work.as_ref().unwrap().recovered, 4);
                    }
                }
            }
        }
    }

    #[test]
    fn worker_errors_abort_and_pool_is_reusable() {
        let mut pool = Scheduler::new(4).unwrap();
        let mut groups = synthetic();
        groups[1].full.pairs[1].0[0] = b'C';
        for method in METHODS {
            assert!(pool.call(&groups, method, false).is_err());
            assert!(pool.call(&groups[2..], method, false).is_ok());
        }
    }

    #[test]
    fn full_window_reversal() {
        let groups = maize(development::groups().unwrap()).unwrap();
        let g = &groups[0];
        assert_eq!(g.full.query, "B73v5:1:297140800:1000");
        let mut cpu = CpuScorer::new(1).unwrap();
        let short = batch(g.short.as_ref().unwrap()).unwrap();
        assert_eq!(
            costs(&cpu.score(&short).unwrap()).unwrap(),
            [13, 13, 14, 12]
        );
        let mut pool = Scheduler::new(4).unwrap();
        let refs = references(&groups).unwrap();
        for method in METHODS {
            let call = pool.call(&groups, method, false).unwrap();
            let out = &call.answers[0].outcome;
            assert_eq!(out.full_cost, Some(21));
            assert_eq!(out.winners, ["B97@B73v5:1:297140800:1000"]);
            verify(&[call], &refs).unwrap();
        }
    }
}
