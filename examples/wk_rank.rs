//! WK25/26 diagnostic launch. No caller-selected input files.
#[path = "wk_rank/groups.rs"]
mod groups;
#[path = "wk_rank/refine.rs"]
mod refine;

use refine::{Decision, predict};
use serde::Serialize;
use serde_json::json;
use std::{error::Error, time::Instant};
use wavekernel::{
    Batch, Pair, PairResult, Score,
    bench::{
        TRIALS,
        development::{self, WindowGroup},
    },
    cpu::CpuScorer,
    minimum_ids,
    rank::{Ranker, Work},
};
#[cfg(feature = "gpu")]
use wavekernel::{bench::extension::Extension, gpu::GpuScorer};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const LIMIT: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Method {
    Full,
    Short,
    Refine,
    Pool,
    Running,
    Fixed,
    #[cfg(feature = "gpu")]
    Metal,
}
use Method::*;

struct Engines {
    inline: CpuScorer,
    pool: CpuScorer,
    ranker: Ranker,
    #[cfg(feature = "gpu")]
    gpu: GpuScorer,
}

#[derive(Default, Serialize)]
struct Phases {
    materialize_ns: u64,
    short_ns: u64,
    full_ns: u64,
    assemble_ns: u64,
    elapsed_ns: u64,
}

#[derive(Serialize)]
struct Outcome {
    winners: Vec<String>,
    full_cost: Option<u32>,
    short: bool,
    work: Option<Work>,
}

fn ns(start: Instant) -> u64 {
    start.elapsed().as_nanos() as u64
}

fn batch(window: &WindowGroup) -> Result<Batch<'_>> {
    let mut pairs = Vec::new();
    for (i, (q, c)) in window.pairs.iter().enumerate() {
        pairs.push(Pair::new(i.try_into()?, q, c)?);
    }
    Ok(Batch::new(pairs)?)
}

fn costs(scores: &[PairResult]) -> Result<Vec<u32>> {
    scores
        .iter()
        .map(|r| match r.score {
            Score::Complete(c) => Ok(c),
            Score::OverLimit => Err("incomplete WFA2 reference".into()),
        })
        .collect()
}

struct Group {
    short: Option<WindowGroup>,
    full: WindowGroup,
}

impl Group {
    fn run(&self, engines: &mut Engines, method: Method) -> Result<(Outcome, Phases)> {
        let start = Instant::now();
        let mut phases = Phases::default();
        let mut work = None;
        let mut short = false;
        let decision = predict(method, self.short.is_some(), |nested| {
            short |= nested;
            let t = Instant::now();
            let window = if nested {
                self.short.as_ref().ok_or("missing short")?
            } else {
                &self.full
            };
            let input = batch(window)?;
            phases.materialize_ns += ns(t);
            let t = Instant::now();
            let best = match method {
                Full | Short | Refine | Pool => {
                    let cpu = if method == Pool {
                        &mut engines.pool
                    } else {
                        &mut engines.inline
                    };
                    let scores = cpu.score(&input)?;
                    if nested {
                        phases.short_ns = ns(t);
                    } else {
                        phases.full_ns = ns(t);
                    }
                    let t = Instant::now();
                    let ids = minimum_ids(&scores).ok_or("unresolved score")?;
                    let first = *ids.first().ok_or("empty group")?;
                    let Score::Complete(cost) = scores[first as usize].score else {
                        return Err("unresolved minimum".into());
                    };
                    phases.assemble_ns += ns(t);
                    return Ok((cost, ids));
                }
                Running => engines.ranker.running(&input)?,
                Fixed => engines.ranker.fixed(&input, LIMIT)?,
                #[cfg(feature = "gpu")]
                Metal => engines.ranker.metal(&input, &mut engines.gpu)?,
            };
            phases.full_ns = ns(t);
            work = Some(best.work);
            Ok((best.cost, best.ids))
        })?;
        let t = Instant::now();
        let Decision { ids, full_cost } =
            decision.ok_or("short-only abstention on locked panel")?;
        let winners = ids
            .iter()
            .map(|&i| self.full.ids[i as usize].clone())
            .collect();
        let out = Outcome {
            winners,
            full_cost,
            short,
            work,
        };
        phases.assemble_ns += ns(t);
        phases.elapsed_ns = ns(start);
        Ok((out, phases))
    }
}

fn maize(windows: Vec<WindowGroup>) -> Result<Vec<Group>> {
    let mut rows = windows.into_iter();
    let mut groups = Vec::new();
    while let Some(short) = rows.next() {
        let full = rows.next().ok_or("missing full reference")?;
        if short.bp != 150 || full.bp != 1000 || short.query != full.query || short.ids != full.ids
        {
            return Err("mismatched nested windows".into());
        }
        groups.push(Group {
            short: Some(short),
            full,
        });
    }
    Ok(groups)
}

fn synthetic() -> Vec<Group> {
    // All A query vs T prefixes: each change needs at least one edit.
    let cases = [
        ("boundary", vec![65, 65, 64, 63, 63]),
        ("all_miss", vec![70, 69, 65, 66, 65]),
        ("zero", vec![0, 65, 0, 1]),
        ("length", vec![2, 1, 2, 3]),
    ];
    cases
        .into_iter()
        .map(|(name, costs)| {
            let pairs = costs
                .iter()
                .enumerate()
                .map(|(i, &n)| {
                    let mut candidate = vec![b'A'; 128];
                    if name == "length" && i > 0 {
                        candidate.truncate(128 - n);
                    } else {
                        candidate[..n].fill(b'T');
                    }
                    (vec![b'A'; 128], candidate)
                })
                .collect();
            Group {
                short: None,
                full: WindowGroup {
                    query: name.into(),
                    bp: 128,
                    pairs,
                    ids: (0..costs.len()).map(|i| i.to_string()).collect(),
                },
            }
        })
        .collect()
}

fn measure(engines: &mut Engines, split: &str, groups: Vec<Group>) -> Result<()> {
    let mut methods = vec![Full, Pool, Running, Fixed];
    #[cfg(feature = "gpu")]
    methods.push(Metal);
    if split != "synthetic" {
        methods.extend([Short, Refine]);
    }
    let mut references = Vec::new();
    for group in &groups {
        let mut oracle = |w: &WindowGroup| costs(&engines.inline.score(&batch(w)?)?);
        let full = oracle(&group.full)?;
        let short = group.short.as_ref().map(oracle).transpose()?;
        println!(
            "{}",
            json!({"split":split, "query":group.full.query, "ids":group.full.ids,
            "full":full, "short":short})
        );
        references.push((full, short));
    }
    let mut records = Vec::new();
    for round in 0..TRIALS + 2 {
        let mut order = methods.clone();
        order.rotate_left((round.saturating_sub(2) / 2) % methods.len());
        if round % 2 == 1 {
            order.reverse();
        }
        for (position, method) in order.into_iter().enumerate() {
            let calls = groups
                .iter()
                .map(|g| g.run(engines, method))
                .collect::<Result<Vec<_>>>()?;
            for ((g, (full, short)), (out, _)) in groups.iter().zip(&references).zip(&calls) {
                let reference = if out.full_cost.is_some() {
                    full
                } else {
                    if !matches!(method, Short | Refine) {
                        return Err("missing full cost".into());
                    }
                    short.as_ref().ok_or("missing short oracle")?
                };
                let best = *reference.iter().min().ok_or("empty reference")?;
                let ids = g
                    .full
                    .ids
                    .iter()
                    .zip(reference)
                    .filter_map(|(id, &c)| (c == best).then_some(id));
                if out.full_cost.is_some_and(|c| c != best) || !ids.eq(&out.winners) {
                    return Err(format!("{method:?}: parity failure at {}", g.full.query).into());
                }
            }
            if round >= 2 {
                records.push((round - 2, position, method, calls));
            }
        }
    }
    for (trial, position, method, calls) in records {
        println!(
            "{}",
            json!({"split":split,"trial":trial,"position":position,
            "method":method,"calls":calls})
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let evaluation = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [flag] if flag == "--evaluation" => true,
        [flag] if flag == "--groups" => return groups::run(),
        #[cfg(feature = "gpu")]
        [flag] if flag == "--metal-dispatch" => return groups::metal::run(false),
        #[cfg(feature = "gpu")]
        [flag] if flag == "--metal-groups" => return groups::metal::run(true),
        #[cfg(feature = "gpu")]
        _ => {
            return Err(
                "usage: wk_rank [--evaluation | --groups | --metal-dispatch | --metal-groups]"
                    .into(),
            );
        }
        #[cfg(not(feature = "gpu"))]
        _ => return Err("usage: wk_rank [--evaluation | --groups]".into()),
    };
    let start = Instant::now();
    let mut engines = Engines {
        inline: CpuScorer::new(1)?,
        pool: CpuScorer::new(10)?,
        ranker: Ranker::new()?,
        #[cfg(feature = "gpu")]
        gpu: GpuScorer::with_extension_limit(Extension::TwoBit, LIMIT)?,
    };
    println!(
        "{}",
        json!({"setup_ns":ns(start),"limit":LIMIT,"workers":10,
        "metal":cfg!(feature="gpu"),"evaluation":evaluation})
    );
    measure(&mut engines, "synthetic", synthetic())?;
    measure(&mut engines, "development", maize(development::groups()?)?)?;
    if evaluation {
        measure(
            &mut engines,
            "evaluation",
            maize(development::evaluation_groups()?)?,
        )?;
    }
    Ok(())
}
