//! Opt-in all-score experiments. Only the workload driver sees seeds and labels.
mod prescreen;
mod schedule;

pub use prescreen::certified_gap;

use super::{
    TRIALS, capacity, controls,
    crossover::{Case, Cell},
    development,
    workload::Inputs,
};
use crate::{Batch, PairResult, Score};
use serde::Serialize;
use serde_json::{Value, json};
use std::time::Instant;

pub const MAX_PAIRS: usize = 8192;
pub const MAX_BASES: usize = 40 * 1024 * 1024;
pub const PROGRESSION: &[u32] = &[64, 128, capacity::CONTROL];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Study {
    Progressive,
    Similarity,
    Hybrid,
    Prescreen,
    PrescreenEvaluation,
    LengthMatched,
    LengthMatchedEvaluation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Single,
    Pool,
    Metal,
    Small,
    Restart,
    LengthMetal,
    SketchMetal,
    SketchRoute,
    Sequential,
    Concurrent,
    LengthBypass,
    Unmasked,
    Masked,
    CertifiedPool,
    CertifiedMetal,
    Pool4,
    Metal4,
    LengthBypass4,
}

impl Study {
    pub fn matched(self) -> bool {
        matches!(self, Self::LengthMatched | Self::LengthMatchedEvaluation)
    }

    fn gaps_split(self) -> Option<bool> {
        match self {
            Self::Prescreen | Self::LengthMatched => Some(false),
            Self::PrescreenEvaluation | Self::LengthMatchedEvaluation => Some(true),
            _ => None,
        }
    }

    pub fn methods(self) -> &'static [Method] {
        use Method::*;
        match self {
            Self::Progressive => &[Pool, Metal, Small, Restart],
            Self::Similarity => &[Single, Pool, Metal, LengthMetal, SketchMetal, SketchRoute],
            Self::Hybrid => &[Single, Pool, Metal, Sequential, Concurrent],
            Self::LengthMatched | Self::LengthMatchedEvaluation => &[
                Single,
                Pool4,
                Metal4,
                LengthBypass4,
                Pool,
                Metal,
                LengthBypass,
            ],
            Self::Prescreen | Self::PrescreenEvaluation => &[
                Single,
                Pool,
                Metal,
                SketchRoute,
                LengthBypass,
                Unmasked,
                Masked,
                CertifiedPool,
                CertifiedMetal,
            ],
        }
    }

    pub fn limits(self) -> &'static [u32] {
        match self {
            Self::Progressive => PROGRESSION,
            _ => &[capacity::CONTROL],
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Work {
    Control(controls::Control),
    Repeats,
    Development(usize),
    Gaps {
        evaluation: bool,
        cell: &'static str,
    },
}

pub fn plan(study: Study) -> Vec<Work> {
    if let Some(evaluation) = study.gaps_split() {
        return prescreen::CELLS
            .iter()
            .map(|&cell| Work::Gaps { evaluation, cell })
            .collect();
    }
    if study == Study::Progressive {
        let mut plan: Vec<_> = controls::plan(false)
            .into_iter()
            .map(Work::Control)
            .collect();
        for &limit in PROGRESSION {
            for every in [64, 1] {
                let workload = capacity::controlled(limit as usize + 1, every);
                plan.push(Work::Control(controls::Control {
                    cell: Cell {
                        pairs: workload.pairs,
                        case: Case::Control { workload },
                    },
                    seed: super::SEED,
                }));
            }
        }
        return plan;
    }
    let grouped = |length, edit_bps| Case::Grouped { length, edit_bps };
    let mut plan = vec![];
    for (i, (pairs, case)) in [
        (1, grouped(150, 500)),
        (256, grouped(150, 10)),
        (8192, grouped(2000, 100)),
        (8192, grouped(2000, 500)),
        (8192, grouped(2000, 1300)),
        (8192, Case::Mixed),
        (2048, Case::FallbackHeavy),
    ]
    .into_iter()
    .enumerate()
    {
        plan.push(Work::Control(controls::Control {
            cell: Cell { pairs, case },
            seed: 0x2300 + i as u64,
        }));
    }
    plan.extend([
        Work::Repeats,
        Work::Development(150),
        Work::Development(1000),
    ]);
    plan
}

impl Work {
    fn inputs(self) -> Result<Inputs, String> {
        match self {
            Self::Control(c) => c.cell.inputs(c.seed),
            Self::Gaps { evaluation, cell } => prescreen::inputs(evaluation, cell),
            Self::Repeats => Ok(Inputs(
                (0..256)
                    .map(|i| {
                        let a = b"ACGT".repeat(250);
                        let mut b = a.clone();
                        b.rotate_left(i % 4);
                        b[i] = b'T';
                        (a, b)
                    })
                    .collect(),
            )),
            Self::Development(bp) => {
                let groups = development::groups().map_err(|e| e.to_string())?;
                let rows: Vec<_> = groups
                    .into_iter()
                    .filter(|g| g.bp == bp)
                    .flat_map(|g| g.pairs)
                    .collect();
                if rows.is_empty() {
                    return Err("missing WK24 development length".into());
                }
                Ok(Inputs(rows))
            }
        }
    }
}

type Scores = Result<Vec<PairResult>, String>;

#[cfg(all(feature = "gpu", feature = "wfa2"))]
pub fn measure_hardware(
    study: Study,
    work: Work,
    single: &mut crate::cpu::CpuScorer,
    pool: &mut crate::cpu::CpuScorer,
    recovery: &mut crate::cpu::CpuScorer,
    pipelines: &mut [crate::gpu::GpuScorer],
) -> Result<Vec<Value>, String> {
    if study.matched() {
        let gpu = pipelines
            .iter_mut()
            .find(|p| p.score_limit() == capacity::CONTROL)
            .ok_or("missing Metal pipeline")?;
        return trials(study, work, |method, batch| {
            let workers = match method {
                Method::Single => &mut *single,
                Method::Pool4 | Method::Metal4 | Method::LengthBypass4 => &mut *recovery,
                _ => &mut *pool,
            };
            schedule::matched(method, batch, workers, gpu)
        });
    }
    measure(
        study,
        work,
        |method, recovering, batch| {
            let cpu = match method {
                Method::Single => &mut *single,
                Method::Sequential | Method::Concurrent => &mut *pool,
                _ if recovering => &mut *recovery,
                _ => &mut *pool,
            };
            cpu.score(batch).map_err(|e| e.to_string())
        },
        |limit, batch| {
            pipelines
                .iter_mut()
                .find(|p| p.score_limit() == limit)
                .ok_or("missing Metal pipeline")?
                .score(batch)
                .map_err(|e| e.to_string())
        },
    )
}

/// Run one cell. CPU jobs and GPU jobs borrow independent resources; split
/// recovery uses the scheduled CPU pool only after its initial job drains.
pub fn measure(
    study: Study,
    work: Work,
    mut cpu: impl FnMut(Method, bool, &Batch<'_>) -> Scores,
    mut gpu: impl FnMut(u32, &Batch<'_>) -> Scores + Send,
) -> Result<Vec<Value>, String> {
    if study.matched() {
        return Err("matched study requires the exact hardware dispatch".into());
    }
    trials(study, work, |method, batch| {
        schedule::score(
            method,
            batch,
            |recovery, b| cpu(method, recovery, b),
            &mut gpu,
        )
    })
}

fn trials(
    study: Study,
    work: Work,
    mut score: impl FnMut(Method, &Batch<'_>) -> Result<schedule::Call, String>,
) -> Result<Vec<Value>, String> {
    if let Work::Gaps { evaluation, .. } = work
        && study.gaps_split() != Some(evaluation)
    {
        return Err("wrong study for maize-gaps split".into());
    }
    let inputs = work.inputs()?;
    let (batch, checksum) = inputs.prepare()?;
    let truth = score(Method::Single, &batch)?.results;
    let costs = truth
        .iter()
        .enumerate()
        .map(|(i, r)| match r.score {
            Score::Complete(c) if r.id as usize == i => Ok(c),
            _ => Err("unordered or incomplete oracle"),
        })
        .collect::<Result<Vec<_>, _>>()?;
    if costs.len() != batch.pairs.len() || costs.is_empty() {
        return Err("invalid oracle size".into());
    }
    let mut records = vec![json!({
        "type":"workload", "work":work, "checksum":checksum, "optimal_costs":costs
    })];
    let mut run = |method, count| {
        let mut calls = Vec::with_capacity(count);
        let start = Instant::now();
        for _ in 0..count {
            calls.push(score(method, &batch)?);
        }
        let elapsed_ns = start.elapsed().as_nanos();
        for call in &calls {
            call.verify(&truth)?;
        }
        Ok::<_, String>((elapsed_ns, calls))
    };
    let methods = study.methods();
    for &method in methods {
        run(method, 1)?;
        run(method, 1)?;
    }
    // WK28 uses a bounded, closed-loop stream of four identical calls.
    let count = if study == Study::Hybrid { 4 } else { 1 };
    for trial in 0..TRIALS {
        let mut order = methods.to_vec();
        order.rotate_left((trial / 2) % methods.len());
        if trial % 2 == 1 {
            order.reverse();
        }
        for (position, method) in order.into_iter().enumerate() {
            let (elapsed_ns, calls) = run(method, count)?;
            records.push(json!({
                "type":"trial", "checksum":checksum, "method":method, "trial":trial,
                "position":position, "elapsed_ns":elapsed_ns, "calls":calls
            }));
        }
    }
    if matches!(work, Work::Gaps { .. }) && !study.matched() {
        let mut diagnostic =
            prescreen::diagnostic(&batch, &costs, |b| Ok(score(Method::Single, b)?.results))?;
        diagnostic["checksum"] = json!(checksum);
        records.push(diagnostic);
    }
    Ok(records)
}
