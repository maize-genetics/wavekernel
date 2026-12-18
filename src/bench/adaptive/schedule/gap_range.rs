//! M5 P2: CPU-only, development-only comparisons. No WK29 methods or panels.
use super::{Batch, MAX_BASES, MAX_PAIRS, PairResult, Score, admit, prescreen, subset};
use crate::{
    bench::{TRIALS, workload::Inputs},
    cpu::{CpuScorer, diagnostic as diag},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Policy {
    Wfa2,
    Current,
    Expanded,
    #[serde(untagged)]
    Range(diag::GapRange),
}

const ARMS: [Policy; 3] = [Policy::Wfa2, Policy::Current, Policy::Expanded];
const WARMUPS: usize = 2;

/// The isolated subset keeps its original mixed IDs. Only lengths decide routing,
/// both here for accounting and inside each timed worker for actual scoring.
fn targets(batch: &Batch<'_>) -> (Vec<usize>, Vec<usize>) {
    let mut current = Vec::new();
    let mut changed = Vec::new();
    for (i, pair) in batch.pairs.iter().enumerate() {
        if diag::excess_eligible(pair) {
            current.push(i);
        } else if diag::expanded_eligible(pair) {
            changed.push(i);
        }
    }
    (current, changed)
}

fn trials(
    cpu: &mut CpuScorer,
    arms: &[Policy],
    work: &str,
    batch: &Batch<'_>,
    truth: &[PairResult],
    traced: bool,
    emit: &mut impl FnMut(Value),
) -> Result<(), String> {
    let workers = diag::workers(cpu);
    for repeat in 0..WARMUPS + TRIALS {
        let trial = repeat.checked_sub(WARMUPS);
        let mut order = arms.to_vec();
        order.rotate_left((repeat / 2) % arms.len());
        if repeat % 2 == 1 {
            order.reverse();
        }
        for (position, policy) in order.into_iter().enumerate() {
            let trace = traced.then(|| diag::Trace::new(workers));
            let counts = diag::Attempts::default();
            let start = Instant::now();
            admit(batch)?;
            let scores = match policy {
                Policy::Wfa2 => diag::initial(cpu, batch, false, trace.as_ref(), start),
                Policy::Current => diag::excess_initial(cpu, batch, trace.as_ref(), start),
                Policy::Expanded => diag::expanded_initial(cpu, batch, trace.as_ref(), start),
                Policy::Range(range) => range.score(cpu, batch, trace.as_ref(), start, &counts),
            };
            let elapsed_ns = start.elapsed().as_nanos();
            if scores.map_err(|e| e.to_string())? != truth {
                return Err(format!(
                    "ordered WFA2 discrepancy: {work}, {workers}, {repeat}"
                ));
            }
            let mut row = json!({"type":"trial", "work":work, "workers":workers, "trial":trial,
                "position":position, "policy":policy, "elapsed_ns":elapsed_ns, "verified":true});
            if matches!(policy, Policy::Range(_)) {
                row["attempts"] = json!(counts);
            }
            if let Some(trace) = trace.filter(|_| trial.is_some()) {
                row["tasks"] = json!(trace.tasks().collect::<Vec<_>>());
            }
            emit(row);
        }
    }
    Ok(())
}

/// Compare three exact policies with one reusable Rayon pool per worker budget.
pub fn measure_gap_range(traced: bool, mut emit: impl FnMut(Value)) -> Result<(), String> {
    emit(
        json!({"type":"run", "schema":"wavekernel-gap-range-v1", "traced":traced,
        "session":SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),
        "profile":env!("WK_PROFILE"), "rustc":env!("WK_RUSTC"), "wfa2":env!("WK_WFA2"),
        "workers":[4,10], "arms":ARMS, "warmups":WARMUPS, "trials":TRIALS,
        "max_pairs":MAX_PAIRS, "max_bases":MAX_BASES, "max_length":14000,
        "current":[6001,10000], "expanded":[4000,10000]}),
    );
    let start = Instant::now();
    let mut single = CpuScorer::new(1).map_err(|e| e.to_string())?;
    emit(json!({"type":"setup", "workers":1, "cold_ns":start.elapsed().as_nanos()}));
    let mixed = prescreen::inputs(false, "mixed")?;
    let stratum = prescreen::inputs(false, "gap_4000_6000")?;
    let (mixed, mixed_hash) = mixed.prepare()?;
    let (stratum, stratum_hash) = stratum.prepare()?;
    let mut prepare = |name: &str, batch: &Batch<'_>, checksum: String, expected| {
        let (current, changed) = targets(batch);
        if (batch.pairs.len(), current.len(), changed.len()) != expected {
            return Err(format!("unexpected development assignments: {name}"));
        }
        let truth = single.score(batch).map_err(|e| e.to_string())?;
        let costs = truth
            .iter()
            .map(|r| match r.score {
                Score::Complete(c) => Ok(c),
                Score::OverLimit => Err("incomplete WFA2 oracle"),
            })
            .collect::<Result<Vec<_>, _>>()?;
        emit(json!({"type":"workload", "work":name, "checksum":checksum,
            "current":current, "changed":changed, "optimal_costs":costs}));
        Ok::<_, String>((truth, changed))
    };
    let (mixed_truth, changed) = prepare("mixed", &mixed, mixed_hash, (2048, 35, 7))?;
    let (stratum_truth, _) = prepare("gap_4000_6000", &stratum, stratum_hash, (64, 0, 64))?;
    let isolated = subset(&mixed, &changed);
    let isolated_truth: Vec<_> = changed.iter().map(|&i| mixed_truth[i]).collect();
    for workers in [4, 10] {
        let start = Instant::now();
        let mut cpu = CpuScorer::new(workers).map_err(|e| e.to_string())?;
        emit(json!({"type":"setup", "workers":workers, "cold_ns":start.elapsed().as_nanos()}));
        for (name, batch, truth) in [
            ("mixed", &mixed, &mixed_truth),
            ("changed", &isolated, &isolated_truth),
            ("gap_4000_6000", &stratum, &stratum_truth),
        ] {
            trials(&mut cpu, &ARMS, name, batch, truth, traced, &mut emit)?;
        }
    }
    Ok(())
}

// Synthetic diagnostics, not mixed-batch votes. Pair each example with its swap.
fn synthetic() -> Inputs {
    let mut rows = Vec::new();
    for (m, d, pos, edits, second_gap) in [
        (256, 999, 0, 0, 0),
        (512, 1000, 512, 0, 0),
        (768, 1200, 0, 24, 0),
        (1024, 1500, 200, 320, 17),
        (384, 1999, 120, 64, 0),
        (512, 2000, 300, 128, 11),
        (1024, 2800, 400, 256, 0),
        (768, 3999, 40, 500, 31),
        (384, 4000, 300, 64, 0),
    ] {
        let a = b"ACGT".repeat(m / 4);
        let mut b = a.clone();
        for i in 0..edits {
            b[i * m / edits] = b'T';
        }
        b.splice(m - 32..m - 32, std::iter::repeat_n(b'G', second_gap));
        b.splice(pos..pos, std::iter::repeat_n(b'C', d - second_gap));
        rows.push((a.clone(), b.clone()));
        rows.push((b, a));
    }
    Inputs(rows)
}

/// Time only adjacent threshold changes and bounded restarts, in one paired series.
pub fn measure_gap_crossover(traced: bool, mut emit: impl FnMut(Value)) -> Result<(), String> {
    let rule = |minimum, cap_below_4000| {
        Policy::Range(diag::GapRange {
            minimum,
            cap_below_4000,
        })
    };
    let arms = [
        rule(6001, None),
        rule(4000, None),
        rule(2000, None),
        rule(1000, None),
        rule(1000, Some(64)),
        rule(1000, Some(128)),
        rule(1000, Some(256)),
    ];
    emit(
        json!({"type":"run", "schema":"wavekernel-gap-crossover-v1", "traced":traced,
        "session":SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),
        "profile":env!("WK_PROFILE"), "rustc":env!("WK_RUSTC"), "wfa2":env!("WK_WFA2"),
        "workers":[4,10], "arms":arms, "warmups":WARMUPS, "trials":TRIALS,
        "max_pairs":MAX_PAIRS, "max_bases":MAX_BASES, "max_length":14000, "max_difference":10000}),
    );
    let start = Instant::now();
    let mut single = CpuScorer::new(1).map_err(|e| e.to_string())?;
    emit(json!({"type":"setup", "workers":1, "cold_ns":start.elapsed().as_nanos()}));
    let mixed = prescreen::inputs(false, "mixed")?;
    let swapped = Inputs(
        mixed
            .0
            .iter()
            .map(|(a, b)| (b.clone(), a.clone()))
            .collect(),
    );
    let synthetic = synthetic();
    let mut panels = Vec::new();
    for (name, inputs) in [
        ("mixed", &mixed),
        ("swapped", &swapped),
        ("synthetic", &synthetic),
    ] {
        let (batch, checksum) = inputs.prepare()?;
        let truth = single.score(&batch).map_err(|e| e.to_string())?;
        let costs = truth
            .iter()
            .map(|r| match r.score {
                Score::Complete(c) => Ok(c),
                Score::OverLimit => Err("incomplete WFA2 oracle"),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let lengths: Vec<_> = batch
            .pairs
            .iter()
            .map(|p| (p.query().len(), p.candidate().len()))
            .collect();
        emit(json!({"type":"workload", "work":name, "checksum":checksum,
            "lengths":lengths, "optimal_costs":costs}));
        panels.push((name, batch, truth));
    }
    if panels[0].2 != panels[1].2
        || panels[2]
            .2
            .chunks_exact(2)
            .any(|r| r[0].score != r[1].score)
    {
        return Err("WFA2 orientation mismatch".into());
    }
    for workers in [4, 10] {
        let start = Instant::now();
        let mut cpu = CpuScorer::new(workers).map_err(|e| e.to_string())?;
        emit(json!({"type":"setup", "workers":workers, "cold_ns":start.elapsed().as_nanos()}));
        for (name, batch, truth) in &panels {
            trials(&mut cpu, &arms, name, batch, truth, traced, &mut emit)?;
        }
    }
    Ok(())
}
