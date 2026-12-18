//! Opt-in all-score experiments. Only the workload driver sees seeds and labels.
#[cfg(feature = "wfa2")]
mod p1;
#[cfg(all(test, feature = "wfa2"))]
mod p3;
mod prescreen;
mod schedule;

#[cfg(feature = "wfa2")]
pub use p1::measure_p1;
pub use prescreen::certified_gap;
#[cfg(all(test, feature = "wfa2"))]
pub(crate) use prescreen::reuse::long as long_screen;
use prescreen::{reuse, sparse};
#[cfg(feature = "wfa2")]
pub use schedule::gap_range::{measure_gap_crossover, measure_gap_range};
#[cfg(all(feature = "gpu", feature = "wfa2"))]
pub use schedule::work_order::{measure as measure_work_order, measure_excess};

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
    Overlap,
    ExcessOverlap,
    OverlapConfirmation,
    Prescreen,
    PrescreenEvaluation,
    LengthMatched,
    LengthMatchedEvaluation,
    ExcessEvaluation,
    ExcessConfirmation,
    IndexReuse,
    IndexReuseEvaluation,
    SparseScreen,
    SparseScreenEvaluation,
    SelectiveScreen,
    SelectiveScreenEvaluation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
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
    LengthConcurrent,
    Unmasked,
    Masked,
    CertifiedPool,
    CertifiedMetal,
    Pool4,
    Metal4,
    LengthBypass4,
    ExcessPool4,
    ExcessBypass4,
    ExcessPool,
    ExcessBypass,
    ExcessConcurrent,
    CrossoverPool,
    CrossoverBypass,
    CrossoverConcurrent,
    ColdUnmasked,
    ColdMasked,
    WarmUnmasked,
    WarmMasked,
    ReplayUnmasked,
    ReplayMasked,
    OracleMisses,
    Chain32,
    Chain32Masked,
    Containment32,
    Containment32Masked,
    Chain64,
    Chain64Masked,
    Containment64,
    Containment64Masked,
    LengthSketch,
    Select1,
    Select1Masked,
    Select5,
    Select5Masked,
    Select10,
    Select10Masked,
    Select25,
    Select25Masked,
    ReplaySketch,
    ReplaySelect10,
    ReplaySelect10Masked,
}

impl Study {
    pub fn selective(self) -> bool {
        matches!(
            self,
            Self::SelectiveScreen | Self::SelectiveScreenEvaluation
        )
    }

    pub fn offline_methods(self) -> &'static [Method] {
        use Method::*;
        if self.selective() {
            &[
                ReplayUnmasked,
                ReplayMasked,
                OracleMisses,
                ReplaySketch,
                ReplaySelect10,
                ReplaySelect10Masked,
            ]
        } else if self.sparse() {
            &[ReplayUnmasked, ReplayMasked, OracleMisses]
        } else {
            &[]
        }
    }

    pub fn sparse(self) -> bool {
        matches!(self, Self::SparseScreen | Self::SparseScreenEvaluation)
    }

    pub fn reuse(self) -> bool {
        matches!(self, Self::IndexReuse | Self::IndexReuseEvaluation)
    }

    pub fn matched(self) -> bool {
        self.excess() || matches!(self, Self::LengthMatched | Self::LengthMatchedEvaluation)
    }

    pub fn excess(self) -> bool {
        matches!(self, Self::ExcessEvaluation | Self::ExcessConfirmation)
    }

    fn overlap(self) -> bool {
        matches!(
            self,
            Self::Overlap | Self::ExcessOverlap | Self::OverlapConfirmation
        )
    }

    pub fn shared_recovery(self) -> bool {
        self.overlap() || self.reuse() || self.sparse() || self.selective()
    }

    fn gaps_split(self) -> Option<bool> {
        match self {
            Self::Prescreen
            | Self::LengthMatched
            | Self::IndexReuse
            | Self::SparseScreen
            | Self::SelectiveScreen => Some(false),
            Self::PrescreenEvaluation
            | Self::LengthMatchedEvaluation
            | Self::ExcessEvaluation
            | Self::IndexReuseEvaluation
            | Self::SparseScreenEvaluation
            | Self::SelectiveScreenEvaluation => Some(true),
            _ => None,
        }
    }

    pub fn methods(self) -> &'static [Method] {
        use Method::*;
        match self {
            Self::Progressive => &[Pool, Metal, Small, Restart],
            Self::Similarity => &[Single, Pool, Metal, LengthMetal, SketchMetal, SketchRoute],
            Self::Hybrid => &[Single, Pool, Metal, Sequential, Concurrent],
            Self::ExcessOverlap => &[
                Pool,
                Metal,
                Sequential,
                Concurrent,
                LengthBypass,
                LengthConcurrent,
                ExcessPool,
                ExcessBypass,
                ExcessConcurrent,
                CrossoverPool,
                CrossoverBypass,
                CrossoverConcurrent,
            ],
            Self::Overlap | Self::OverlapConfirmation => &[
                Single,
                Pool,
                Metal,
                Sequential,
                Concurrent,
                LengthBypass,
                LengthConcurrent,
            ],
            Self::SelectiveScreen | Self::SelectiveScreenEvaluation => &[
                Single,
                Pool,
                LengthBypass,
                LengthSketch,
                Select1,
                Select1Masked,
                Select5,
                Select5Masked,
                Select10,
                Select10Masked,
                Select25,
                Select25Masked,
                Unmasked,
                Masked,
                ReplayUnmasked,
                ReplayMasked,
                OracleMisses,
                ReplaySketch,
                ReplaySelect10,
                ReplaySelect10Masked,
            ],
            Self::SparseScreen | Self::SparseScreenEvaluation => &[
                Single,
                Pool,
                LengthBypass,
                SketchRoute,
                ReplayUnmasked,
                ReplayMasked,
                OracleMisses,
                Chain32,
                Chain32Masked,
                Containment32,
                Containment32Masked,
                Chain64,
                Chain64Masked,
                Containment64,
                Containment64Masked,
            ],
            Self::IndexReuse | Self::IndexReuseEvaluation => &[
                Single,
                Pool,
                LengthBypass,
                Unmasked,
                Masked,
                ColdUnmasked,
                ColdMasked,
                WarmUnmasked,
                WarmMasked,
            ],
            Self::ExcessEvaluation | Self::ExcessConfirmation => &[
                Single,
                Pool4,
                Metal4,
                LengthBypass4,
                ExcessPool4,
                ExcessBypass4,
                Pool,
                Metal,
                LengthBypass,
                ExcessPool,
                ExcessBypass,
            ],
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
    SyntheticGaps,
    OverlapConfirmation {
        edit_bps: usize,
        seed: u64,
        insertion: bool,
    },
    Development(usize),
    FounderPrefix {
        bp: usize,
        comparisons: usize,
    },
    SyntheticReuse(usize),
    Confirmation(&'static str),
    Gaps {
        evaluation: bool,
        cell: &'static str,
    },
}

const OVERLAP_CONFIRMATION: [(usize, u64, bool); 4] = [
    (100, 0x2901, false),
    (500, 0x2905, false),
    (1300, 0x2913, false),
    (500, 0x2905, true),
];
const EXCESS_CONFIRMATION: [&str; 2] = ["mixed", "gap_6001_10000"];

pub fn plan(study: Study) -> Vec<Work> {
    if study == Study::ExcessConfirmation {
        return EXCESS_CONFIRMATION.map(Work::Confirmation).into();
    }
    if study == Study::OverlapConfirmation {
        return OVERLAP_CONFIRMATION
            .map(|(edit_bps, seed, insertion)| Work::OverlapConfirmation {
                edit_bps,
                seed,
                insertion,
            })
            .into();
    }
    if study == Study::ExcessEvaluation {
        return vec![Work::Gaps {
            evaluation: true,
            cell: "mixed",
        }];
    }
    if let Some(evaluation) = study.gaps_split() {
        let mut plan: Vec<_> = prescreen::CELLS
            .iter()
            .map(|&cell| Work::Gaps { evaluation, cell })
            .collect();
        if study == Study::IndexReuse {
            for bp in [150, 1000] {
                plan.push(Work::Development(bp));
                for comparisons in [1, 2, 4, 8] {
                    plan.push(Work::FounderPrefix { bp, comparisons });
                }
            }
            plan.extend([1, 2, 4, 8, 16, 32].map(Work::SyntheticReuse));
        }
        return plan;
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
    if study == Study::ExcessOverlap {
        // Same three 2 kb development cells and seeds as the original overlap pilot.
        let mut cells = vec![Work::Gaps {
            evaluation: false,
            cell: "mixed",
        }];
        cells.extend_from_slice(&plan[2..=4]);
        return cells;
    }
    plan.extend([
        Work::Repeats,
        Work::Development(150),
        Work::Development(1000),
    ]);
    if study == Study::Overlap {
        plan.extend([
            Work::SyntheticGaps,
            Work::Gaps {
                evaluation: false,
                cell: "mixed",
            },
        ]);
    }
    plan
}

fn synthetic_overlap(edit_bps: usize, seed: u64, insertion: bool) -> Result<Inputs, String> {
    let mut inputs = Cell {
        pairs: 8192,
        case: Case::Grouped {
            length: 2000,
            edit_bps,
        },
    }
    .inputs(seed)?;
    if insertion {
        // P2 distribution shift: replace every sixteenth candidate, starting at zero.
        for (q, c) in inputs.0.iter_mut().step_by(16) {
            *c = [&q[..1000], &q[..448], &q[1000..]].concat();
        }
    }
    Ok(inputs)
}

impl Work {
    pub(crate) fn inputs(self) -> Result<Inputs, String> {
        match self {
            Self::Control(c) => c.cell.inputs(c.seed),
            Self::Confirmation(cell) => prescreen::confirmation_inputs(cell),
            Self::Gaps { evaluation, cell } => prescreen::inputs(evaluation, cell),
            Self::SyntheticGaps => synthetic_overlap(500, 0x2303, true),
            Self::OverlapConfirmation {
                edit_bps,
                seed,
                insertion,
            } => synthetic_overlap(edit_bps, seed, insertion),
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
            Self::SyntheticReuse(comparisons) => {
                // Fixed 32 queries, nested candidate prefixes, 1% substitutions.
                use super::workload::splitmix64;
                if ![1, 2, 4, 8, 16, 32].contains(&comparisons) {
                    return Err("invalid synthetic reuse count".into());
                }
                let mut rows = Vec::new();
                for group in 0..32 {
                    let q: Vec<_> = std::iter::repeat_with(splitmix64(0x2000 + group))
                        .take(4000)
                        .map(|r| b"ACGT"[r as usize % 4])
                        .collect();
                    for j in 0..comparisons {
                        let mut c = q.clone();
                        let mut random = splitmix64(0x4000 + group * 32 + j as u64);
                        for chunk in c.chunks_mut(100) {
                            let b = &mut chunk[random() as usize % 100];
                            *b = if *b == b'A' { b'C' } else { b'A' };
                        }
                        rows.push((q.clone(), c));
                    }
                }
                Ok(Inputs(rows))
            }
            Self::Development(bp) | Self::FounderPrefix { bp, .. } => {
                let groups = development::groups().map_err(|e| e.to_string())?;
                // Hold the same twelve eight-way WK24 groups across the curve.
                let prefix = match self {
                    Self::FounderPrefix { comparisons, .. } => Some(comparisons),
                    _ => None,
                };
                let rows: Vec<_> = groups
                    .into_iter()
                    .filter(|g| g.bp == bp && (prefix.is_none() || g.pairs.len() == 8))
                    .flat_map(|g| g.pairs.into_iter().take(prefix.unwrap_or(usize::MAX)))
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
    if matches!(study, Study::OverlapConfirmation | Study::ExcessOverlap)
        && [&*single, &*pool].map(crate::cpu::diagnostic::workers) != [1, 10]
    {
        return Err("overlap requires inline and ten workers".into());
    }
    if study == Study::ExcessOverlap {
        let gpu = pipelines
            .iter_mut()
            .find(|p| p.score_limit() == capacity::CONTROL)
            .ok_or("missing Metal pipeline")?;
        return trials(study, work, |method, batch, prepared| {
            let cpu = if method == Method::Single {
                &mut *single
            } else {
                &mut *pool
            };
            schedule::excess_overlap(method, batch, prepared, cpu, gpu)
        });
    }
    if study.matched() {
        if study.excess()
            && [&*single, &*recovery, &*pool].map(crate::cpu::diagnostic::workers) != [1, 4, 10]
        {
            return Err("expected inline, four and ten workers".into());
        }
        let gpu = pipelines
            .iter_mut()
            .find(|p| p.score_limit() == capacity::CONTROL)
            .ok_or("missing Metal pipeline")?;
        return trials(study, work, |method, batch, _| {
            let workers = match method {
                Method::Single => &mut *single,
                Method::Pool4
                | Method::Metal4
                | Method::LengthBypass4
                | Method::ExcessPool4
                | Method::ExcessBypass4 => &mut *recovery,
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
                _ if study.shared_recovery() => &mut *pool,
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
    if study.matched() || study == Study::ExcessOverlap {
        return Err("matched study requires the exact hardware dispatch".into());
    }
    trials(study, work, |method, batch, prepared| {
        schedule::score_prepared(
            method,
            batch,
            prepared,
            |recovery, b| cpu(method, recovery, b),
            &mut gpu,
        )
    })
}

fn validate_work(study: Study, work: Work) -> Result<(), String> {
    match (study, work) {
        (Study::ExcessConfirmation, Work::Confirmation(cell))
            if EXCESS_CONFIRMATION.contains(&cell) => {}
        (Study::ExcessConfirmation, _) | (_, Work::Confirmation(_)) => {
            return Err("wrong workload for excess confirmation".into());
        }
        (
            Study::OverlapConfirmation,
            Work::OverlapConfirmation {
                edit_bps,
                seed,
                insertion,
            },
        ) if OVERLAP_CONFIRMATION.contains(&(edit_bps, seed, insertion)) => {}
        (Study::OverlapConfirmation, _) | (_, Work::OverlapConfirmation { .. }) => {
            return Err("wrong workload for overlap confirmation".into());
        }
        _ => {}
    }
    if study == Study::ExcessEvaluation
        && !matches!(
            work,
            Work::Gaps {
                evaluation: true,
                cell: "mixed"
            }
        )
    {
        return Err("excess regression requires the mixed evaluation panel".into());
    }
    if let Work::Gaps { evaluation, cell } = work
        && study.gaps_split() != Some(evaluation)
        && !(matches!(study, Study::Overlap | Study::ExcessOverlap)
            && !evaluation
            && cell == "mixed")
    {
        return Err("wrong study for maize-gaps split".into());
    }
    Ok(())
}

fn trials(
    study: Study,
    work: Work,
    mut score: impl FnMut(Method, &Batch<'_>, schedule::Prepared<'_>) -> Result<schedule::Call, String>,
) -> Result<Vec<Value>, String> {
    validate_work(study, work)?;
    let inputs = work.inputs()?;
    let (batch, checksum) = inputs.prepare()?;
    let truth = score(Method::Single, &batch, schedule::Prepared::None)?.results;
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
    #[cfg(all(feature = "gpu", feature = "wfa2"))]
    if study.excess() {
        let target: Vec<_> = batch
            .pairs
            .iter()
            .filter(|p| crate::cpu::diagnostic::excess_eligible(p))
            .map(|p| p.id())
            .collect();
        records[0]["target"] = json!(target);
    }
    if study.reuse() {
        reuse::verify(&batch)?;
    }
    // Only diagnostic arms can see frozen decisions or WFA2 labels.
    let offline = schedule::offline(study, &batch, &costs);
    let mut run = |method, count| {
        // Warm is a diagnostic with this exact batch pre-indexed. Never
        // retain an index across calls or charge it to a different arm.
        use schedule::Prepared;
        let warm;
        let prepared = match method {
            _ if study.overlap() => Prepared::Overlap,
            Method::WarmMasked | Method::WarmUnmasked => {
                warm = reuse::Indexes::build(&batch, method == Method::WarmMasked);
                Prepared::Index(&warm)
            }
            _ => offline
                .get(&method)
                .map_or(Prepared::None, |v| Prepared::Offline(v)),
        };
        let mut calls = Vec::with_capacity(count);
        let start = Instant::now();
        for _ in 0..count {
            calls.push(score(method, &batch, prepared)?);
        }
        let elapsed_ns = start.elapsed().as_nanos();
        for call in &calls {
            call.verify(&truth)?;
            if study.overlap() || study.excess() {
                let route = if study == Study::ExcessOverlap {
                    schedule::overlap_route(method).0
                } else {
                    method
                };
                call.verify_partition(route, &batch)?;
            }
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
            let mut row = json!({
                "type":"trial", "checksum":checksum, "method":method, "trial":trial,
                "position":position, "elapsed_ns":elapsed_ns, "calls":calls
            });
            if study.overlap() || study.excess() || study == Study::SelectiveScreenEvaluation {
                row["verified"] = json!(true);
            }
            if matches!(
                study,
                Study::OverlapConfirmation
                    | Study::ExcessOverlap
                    | Study::SelectiveScreenEvaluation
            ) || study.excess()
            {
                row["raw_miss_ids"] = json!(calls[0].raw_miss_ids());
            }
            records.push(row);
        }
    }
    if matches!(study, Study::Prescreen | Study::PrescreenEvaluation)
        && matches!(work, Work::Gaps { .. })
    {
        let mut diagnostic = prescreen::diagnostic(&batch, &costs, |b| {
            Ok(score(Method::Single, b, schedule::Prepared::None)?.results)
        })?;
        diagnostic["checksum"] = json!(checksum);
        records.push(diagnostic);
    }
    Ok(records)
}

#[test]
fn confirmation_work_is_exclusive() {
    use Study::{ExcessConfirmation, ExcessEvaluation, Overlap, OverlapConfirmation};
    assert_eq!(ExcessConfirmation.methods(), ExcessEvaluation.methods());
    assert_eq!(OverlapConfirmation.methods(), Overlap.methods());
    assert!(ExcessConfirmation.matched() && OverlapConfirmation.shared_recovery());
    assert_eq!(
        json!(plan(ExcessConfirmation)),
        json!([{"confirmation":"mixed"}, {"confirmation":"gap_6001_10000"}])
    );
    let studies = [
        OverlapConfirmation,
        ExcessConfirmation,
        Overlap,
        ExcessEvaluation,
    ];
    for study in studies {
        for work in plan(study) {
            assert!(validate_work(study, work).is_ok());
            for other in studies {
                if other != study {
                    assert!(validate_work(other, work).is_err());
                }
            }
        }
    }
    assert!(validate_work(ExcessConfirmation, Work::Confirmation("ordinary")).is_err());
    let stale = Work::OverlapConfirmation {
        edit_bps: 500,
        seed: 0x2303,
        insertion: true,
    };
    assert!(validate_work(OverlapConfirmation, stale).is_err());
}

/// Emit synthetic oracle fixtures for tools/test_wk29_overlap.py. No benchmark
/// runner, GPU, clocks, or external inputs.
#[cfg(all(test, feature = "wfa2"))]
#[test]
#[ignore = "regenerate the four WK29 synthetic oracle fixtures"]
fn overlap_confirmation_oracles() {
    let mut cpu = crate::cpu::CpuScorer::new(1).unwrap();
    for work in plan(Study::OverlapConfirmation) {
        let inputs = work.inputs().unwrap();
        let (batch, checksum) = inputs.prepare().unwrap();
        let gaps = matches!(
            work,
            Work::OverlapConfirmation {
                insertion: true,
                ..
            }
        );
        let results = cpu.score(&batch).unwrap();
        assert_eq!(results.len(), 8192);
        let costs: Vec<_> = results
            .iter()
            .enumerate()
            .map(|(i, r)| {
                assert_eq!(r.id as usize, i);
                let Score::Complete(cost) = r.score else {
                    panic!("incomplete oracle")
                };
                let bypass = gaps && i % 16 == 0;
                assert_eq!(batch.pairs[i].length_exceeds(capacity::CONTROL), bypass);
                if bypass {
                    assert_eq!(cost, 449);
                }
                cost
            })
            .collect();
        println!(
            "{}",
            json!({
                "type":"workload", "work":work, "checksum":checksum, "optimal_costs":costs
            })
        );
    }
}

#[cfg(all(test, feature = "wfa2"))]
#[test]
#[ignore = "untimed WK29 oracle; requires independent external TSVs and the frozen protocol"]
fn wk29_gap_oracles() {
    use crate::cpu::{CpuScorer, diagnostic::excess_initial};
    let mut single = CpuScorer::new(1).unwrap();
    let mut pool = CpuScorer::new(10).unwrap();
    for work in plan(Study::ExcessConfirmation) {
        let inputs = work.inputs().unwrap();
        let (batch, checksum) = inputs.prepare().unwrap();
        let reference = single.score(&batch).unwrap();
        assert_eq!(
            reference,
            excess_initial(&mut pool, &batch, None, Instant::now()).unwrap()
        );
        let costs: Vec<_> = reference
            .iter()
            .enumerate()
            .map(|(i, r)| {
                assert_eq!(r.id as usize, i);
                let Score::Complete(c) = r.score else {
                    panic!("incomplete inline oracle")
                };
                c
            })
            .collect();
        println!(
            "{}",
            json!({"work":work, "checksum":checksum, "optimal_costs":costs})
        );
    }
}

#[cfg(all(test, feature = "wfa2"))]
#[test]
#[ignore = "requires the locked external mixed development TSV"]
fn excess_development_parity() {
    use crate::cpu::{
        CpuScorer,
        diagnostic::{excess_eligible, excess_initial},
    };
    let inputs = prescreen::inputs(false, "mixed").unwrap();
    let (batch, _) = inputs.prepare().unwrap();
    assert_eq!(
        batch.pairs.iter().filter(|p| excess_eligible(p)).count(),
        35
    );
    let truth = CpuScorer::new(1).unwrap().score(&batch).unwrap();
    let mut pool = CpuScorer::new(4).unwrap();
    assert_eq!(
        excess_initial(&mut pool, &batch, None, Instant::now()).unwrap(),
        truth
    );
}
