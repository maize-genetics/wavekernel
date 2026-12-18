//! Frozen WK29 ranking. No probes, traces, short windows or policy selection.
use rayon::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, fs, time::Instant};
use wavekernel::{
    Batch, Pair, PairResult, Score,
    bench::{
        TRIALS,
        development::{self, WindowGroup},
        extension::Extension,
    },
    cpu::CpuScorer,
    gpu::GpuScorer,
    rank::{Minimum, Ranker, Work},
};

const LIMIT: u32 = 64;
const BATCHES: [usize; 4] = [1, 4, 16, 24];
const WORKERS: [usize; 3] = [1, 4, 10];
const WARMUPS: usize = 2;
type Fallible<T> = Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Method {
    Full,
    Running,
    Fixed,
    PerQuery,
    Batched,
}
use Method::*;

fn arms() -> Vec<(Method, usize)> {
    [Full, Running, Fixed]
        .into_iter()
        .flat_map(|m| WORKERS.map(|w| (m, w)))
        .chain([(PerQuery, 1), (Batched, 1)])
        .collect()
}

fn input(group: &WindowGroup) -> Fallible<Batch<'_>> {
    let mut pairs = Vec::with_capacity(group.pairs.len());
    for (i, (q, c)) in group.pairs.iter().enumerate() {
        pairs.push(Pair::new(i.try_into()?, q, c)?);
    }
    Ok(Batch::new(pairs)?)
}

#[derive(Serialize)]
struct Reference<'a> {
    query: &'a str,
    ids: &'a [String],
    full: Vec<u32>,
}

fn references(groups: &[WindowGroup]) -> Fallible<Vec<Reference<'_>>> {
    let mut oracle = CpuScorer::new(1)?;
    let mut refs = Vec::new();
    for g in groups {
        let mut full = Vec::new();
        for result in oracle.score(&input(g)?)? {
            let Score::Complete(cost) = result.score else {
                return Err("incomplete inline ranking oracle".into());
            };
            full.push(cost);
        }
        refs.push(Reference {
            query: &g.query,
            ids: &g.ids,
            full,
        });
    }
    Ok(refs)
}

#[derive(Serialize)]
struct Answer<'a> {
    query: &'a str,
    full_cost: u32,
    winners: Vec<String>,
    work: Work,
}

fn assemble(group: &WindowGroup, minimum: Minimum) -> Answer<'_> {
    Answer {
        query: &group.query,
        full_cost: minimum.cost,
        winners: minimum
            .ids
            .into_iter()
            .map(|i| group.ids[i as usize].clone())
            .collect(),
        work: minimum.work,
    }
}

// As in P3A, schedule whole queries and initialize each private pool's
// non-Send native handles once, during cold setup.
thread_local! {
    static LOCAL: RefCell<Option<Ranker>> = const { RefCell::new(None) };
}

enum Cpu {
    Inline(Ranker),
    Pool(rayon::ThreadPool),
}

impl Cpu {
    fn new(workers: usize) -> Fallible<Self> {
        if workers == 1 {
            return Ok(Self::Inline(Ranker::new()?));
        }
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .build()?;
        for result in pool.broadcast(|_| {
            Ranker::new()
                .map(|ranker| LOCAL.set(Some(ranker)))
                .map_err(|e| e.to_string())
        }) {
            result?;
        }
        Ok(Self::Pool(pool))
    }

    fn call<'a>(&mut self, groups: &'a [WindowGroup], method: Method) -> Fallible<Vec<Answer<'a>>> {
        let rank = |cpu: &mut Ranker, g: &'a WindowGroup| -> Fallible<Answer<'a>> {
            let batch = input(g)?;
            let best = match method {
                Full => cpu.exhaustive(&batch)?,
                Running => cpu.running(&batch)?,
                Fixed => cpu.fixed(&batch, LIMIT)?,
                _ => return Err("expected CPU method".into()),
            };
            Ok(assemble(g, best))
        };
        match self {
            Self::Inline(cpu) => groups.iter().map(|g| rank(cpu, g)).collect(),
            Self::Pool(pool) => Ok(pool.install(|| {
                groups
                    .par_iter()
                    .map(|g| {
                        LOCAL.with_borrow_mut(|slot| {
                            let cpu = slot.as_mut().ok_or("missing worker ranker")?;
                            rank(cpu, g).map_err(|e| format!("{}: {e}", g.query))
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()
            })?),
        }
    }
}

#[derive(Serialize)]
struct Call<'a> {
    elapsed_ns: u64,
    answers: Vec<Answer<'a>>,
}

fn metal_call<'a>(
    ranker: &mut Ranker,
    gpu: &mut GpuScorer,
    groups: &'a [WindowGroup],
    method: Method,
    raw: &mut Vec<Vec<PairResult>>,
) -> Fallible<Vec<Answer<'a>>> {
    let mut answers = Vec::with_capacity(groups.len());
    let size = if method == PerQuery { 1 } else { groups.len() };
    for part in groups.chunks(size) {
        let inputs = part.iter().map(input).collect::<Fallible<Vec<_>>>()?;
        let result = ranker.metal_groups(&inputs, gpu)?;
        if result.minima.len() != part.len() {
            return Err("wrong Metal ranking count".into());
        }
        raw.push(result.raw_gpu);
        for (g, minimum) in part.iter().zip(result.minima) {
            answers.push(assemble(g, minimum));
        }
    }
    Ok(answers)
}

type Raw = Vec<Vec<(u32, Option<u32>)>>;

// Independent replay outside both timers. Preserve the temporary ID space
// of each submission, including an empty vector when all attempts skip.
fn verify(
    groups: &[WindowGroup],
    refs: &[Reference],
    method: Method,
    calls: &[Call],
    raw: Vec<Vec<PairResult>>,
) -> Fallible<Raw> {
    let mut expected = Raw::new();
    let mut i = 0;
    for call in calls {
        if method == Batched {
            expected.push(Vec::new());
        }
        for answer in &call.answers {
            if method == PerQuery {
                expected.push(Vec::new());
            }
            let r = refs.get(i).ok_or("extra ranking answer")?;
            let cost = *r.full.iter().min().ok_or("empty ranking group")?;
            let winners = r
                .ids
                .iter()
                .zip(&r.full)
                .filter_map(|(id, &c)| (c == cost).then_some(id));
            let mut work = Work::default();
            if method != Full {
                let mut best = r.full[0];
                for ((q, c), &score) in groups[i].pairs.iter().zip(&r.full).skip(1) {
                    let delta = q.len().abs_diff(c.len());
                    if delta > 0 && delta + 1 > best as usize {
                        work.length_skips += 1;
                        continue;
                    }
                    work.attempts += 1;
                    let bound = if method == Running { best } else { LIMIT };
                    work.misses += usize::from(score > bound);
                    if method == Running {
                        best = best.min(score);
                    } else if let Some(batch) = expected.last_mut() {
                        batch.push((batch.len().try_into()?, (score <= LIMIT).then_some(score)));
                    }
                }
                if method != Running && cost > LIMIT {
                    work.recovered = work.attempts;
                }
            }
            if answer.query != r.query
                || answer.full_cost != cost
                || !winners.eq(&answer.winners)
                || answer.work != work
            {
                return Err(format!("{method:?} ranking disagreement at {}", r.query).into());
            }
            i += 1;
        }
    }
    let actual: Raw = raw
        .into_iter()
        .map(|batch| {
            batch
                .into_iter()
                .map(|r| {
                    let cost = match r.score {
                        Score::Complete(c) => Some(c),
                        Score::OverLimit => None,
                    };
                    (r.id, cost)
                })
                .collect()
        })
        .collect();
    if i != refs.len() || actual != expected {
        return Err(format!("{method:?} missing query or invalid raw Metal results").into());
    }
    Ok(actual)
}

fn ns(start: Instant) -> u64 {
    start.elapsed().as_nanos() as u64
}

pub(super) fn run(confirmation: bool, header: &mut Value) -> Result<Vec<Value>, String> {
    measure(confirmation, header).map_err(|e| e.to_string())
}

fn measure(confirmation: bool, header: &mut Value) -> Fallible<Vec<Value>> {
    let (split, manifest, quota) = if confirmation {
        ("confirmation", development::CONFIRMATION, 6)
    } else {
        ("development", development::DEVELOPMENT, 12)
    };
    let mut cpus = Vec::new();
    let mut setup = json!({});
    for workers in WORKERS {
        let start = Instant::now();
        cpus.push(Cpu::new(workers)?);
        setup[format!("cpu_{workers}")] = json!(ns(start));
    }
    let start = Instant::now();
    let mut ranker = Ranker::new()?;
    setup["ranker"] = json!(ns(start));
    let start = Instant::now();
    let mut gpu = GpuScorer::with_extension_limit(Extension::TwoBit, LIMIT)?;
    setup["metal"] = json!(ns(start));
    let adapter = gpu.adapter_info();
    if gpu.workgroup_size() != 64
        || gpu.pairs_per_group() != 1
        || gpu.score_limit() != LIMIT
        || gpu.extension() != Extension::TwoBit
        || adapter.backend != wgpu::Backend::Metal
        || adapter.name != "Apple M5"
    {
        return Err("unexpected WK29 ranking pipeline or device".into());
    }
    super::record_pipeline(&gpu, header);
    header["adapter"] = json!(adapter.name);
    header["backend"] = json!("Metal");
    header["cold_ns"] = setup.clone();
    let text = fs::read_to_string(format!("testdata/golden/maize-v3/panel/{split}.jsonl"))?;
    let groups = development::wk29_windows(&text, confirmation)?;
    if groups.len() != 4 * quota
        || [4, 5, 6, 8]
            .iter()
            .any(|&n| groups.iter().filter(|g| g.ids.len() == n).count() != quota)
    {
        return Err("wrong WK29 group counts".into());
    }
    let refs = references(&groups)?;
    let arms = arms();
    let mut rows = vec![json!({
        "type":"rank_plan", "split":split, "manifest":manifest, "bp":1000, "oracle":refs,
        "arms":arms, "batches":BATCHES, "warmups":WARMUPS, "trials":TRIALS, "setup_ns":setup,
        "limit":gpu.score_limit(), "lanes":gpu.workgroup_size(), "pairs_per_group":gpu.pairs_per_group(),
        "extension":gpu.extension(), "adapter":adapter.name, "backend":format!("{:?}",adapter.backend)
    })];
    for batch in BATCHES {
        for round in 0..WARMUPS + TRIALS {
            let warmup = round < WARMUPS;
            let trial = if warmup { round } else { round - WARMUPS };
            let mut order = arms.clone();
            order.rotate_left(trial / 2 % arms.len());
            if trial % 2 == 1 {
                order.reverse();
            }
            for (position, (method, workers)) in order.into_iter().enumerate() {
                let index = WORKERS.iter().position(|&n| n == workers).unwrap();
                let start = Instant::now();
                let mut calls = Vec::new();
                let mut raw = Vec::new();
                for chunk in groups.chunks(batch) {
                    let call = Instant::now();
                    let answers = if matches!(method, PerQuery | Batched) {
                        metal_call(&mut ranker, &mut gpu, chunk, method, &mut raw)?
                    } else {
                        cpus[index].call(chunk, method)?
                    };
                    calls.push(Call {
                        elapsed_ns: ns(call),
                        answers,
                    });
                }
                let elapsed = ns(start);
                let raw = verify(&groups, &refs, method, &calls, raw)?;
                rows.push(json!({
                    "type":"trial", "batch":batch, "warmup":warmup, "trial":trial, "position":position,
                    "method":method, "workers":workers, "elapsed_ns":elapsed, "calls":calls,
                    "raw":raw, "verified":true
                }));
            }
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_development_and_cpu_schedules() -> Fallible<()> {
        let text = fs::read_to_string("testdata/golden/maize-v3/panel/development.jsonl")?;
        assert!(development::wk29_windows(&text, true).is_err());
        let groups = development::wk29_windows(&text, false)?;
        assert_eq!(groups.len(), 48);
        assert!(groups.iter().all(|g| g.bp == 1000));
        let refs = references(&groups)?;
        assert_eq!(refs[0].full, [21, 29, 25, 25]);
        for workers in WORKERS {
            let mut cpu = Cpu::new(workers)?;
            for method in [Full, Running, Fixed] {
                let mut calls = Vec::new();
                for batch in groups[..24].chunks(16) {
                    calls.push(Call {
                        elapsed_ns: 1,
                        answers: cpu.call(batch, method)?,
                    });
                }
                verify(&groups[..24], &refs[..24], method, &calls, vec![])?;
            }
        }
        Ok(())
    }

    #[test]
    fn bounded_receipts_and_late_ties() -> Fallible<()> {
        let groups = [[65, 64, 64], [70, 65, 65]].map(|costs| WindowGroup {
            query: costs[0].to_string(),
            bp: 100,
            ids: vec!["seed".into(), "a".into(), "b".into()],
            pairs: costs
                .map(|n| {
                    let mut candidate = vec![b'A'; 100];
                    candidate[..n].fill(b'T');
                    (vec![b'A'; 100], candidate)
                })
                .to_vec(),
        });
        let refs = references(&groups)?;
        let mut calls = [Call {
            elapsed_ns: 1,
            answers: Cpu::new(1)?.call(&groups, Fixed)?,
        }];
        assert_eq!(calls[0].answers[1].work.recovered, 2);
        let mut raw: Vec<_> = (0..4)
            .map(|id| PairResult {
                id,
                score: if id < 2 {
                    Score::Complete(64)
                } else {
                    Score::OverLimit
                },
            })
            .collect();
        verify(&groups, &refs, Batched, &calls, vec![raw.clone()])?;
        raw.swap(0, 1);
        assert!(verify(&groups, &refs, Batched, &calls, vec![raw.clone()]).is_err());
        raw.swap(0, 1);
        calls[0].answers[1].winners.reverse();
        assert!(verify(&groups, &refs, Batched, &calls, vec![raw]).is_err());
        Ok(())
    }
}
