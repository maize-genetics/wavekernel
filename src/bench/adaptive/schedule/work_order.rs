//! Development comparisons and the frozen P1C call used in regression.
use super::*;
use crate::{
    bench::TRIALS,
    cpu::{
        CpuScorer,
        diagnostic::{Trace, excess_eligible, excess_initial, initial},
    },
    fallback,
    gpu::GpuScorer,
};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Copy, Serialize)]
struct Arm {
    bypass: bool,
    #[serde(flatten)]
    comparison: Comparison,
    traced: bool,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Comparison {
    Descending(bool),
    Excess(bool),
}

#[test]
fn arm_schemas_keep_order_and_scorer_experiments_distinct() {
    let arm = |comparison| {
        json!(Arm {
            bypass: false,
            comparison,
            traced: true
        })
    };
    assert_eq!(
        arm(Comparison::Descending(false)),
        json!({"bypass":false,"descending":false,"traced":true})
    );
    assert_eq!(
        arm(Comparison::Excess(true)),
        json!({"bypass":false,"excess":true,"traced":true})
    );
}

fn run(
    arm: Arm,
    batch: &Batch<'_>,
    cpu: &mut CpuScorer,
    gpu: &mut GpuScorer,
    trace: Option<&Trace>,
    start: Instant,
) -> Result<Call, String> {
    admit(batch)?;
    let score = |cpu: &mut CpuScorer, b: &Batch<'_>| match arm.comparison {
        Comparison::Excess(true) => excess_initial(cpu, b, trace, start),
        policy => initial(
            cpu,
            b,
            matches!(policy, Comparison::Descending(true)),
            trace,
            start,
        ),
    };
    if arm.bypass {
        let d = fallback::route(
            batch,
            gpu.score_limit(),
            true,
            |recovery, b| {
                if recovery {
                    cpu.score(b)
                } else {
                    score(cpu, b)
                }
            },
            |b| gpu.score(b),
        )
        .map_err(|e| e.to_string())?;
        Ok(routed_call(d, gpu.score_limit(), start))
    } else {
        let before = Instant::now();
        let results = score(cpu, batch).map_err(|e| e.to_string())?;
        Ok(Call {
            cpu_assigned: results.len(),
            cpu_ns: before.elapsed().as_nanos(),
            results,
            elapsed_ns: start.elapsed().as_nanos(),
            ..Call::default()
        })
    }
}

pub(super) fn excess_call(
    bypass: bool,
    batch: &Batch<'_>,
    cpu: &mut CpuScorer,
    gpu: &mut GpuScorer,
) -> Result<Call, String> {
    let arm = Arm {
        bypass,
        comparison: Comparison::Excess(true),
        traced: false,
    };
    run(arm, batch, cpu, gpu, None, Instant::now())
}

/// In the diagnostic launch, pair traced and plain calls for the same 118 jobs
/// in isolation (pool) and inside the mixed batch (sequential bypass).
pub fn measure(
    diagnostic: bool,
    single: &mut CpuScorer,
    four: &mut CpuScorer,
    ten: &mut CpuScorer,
    gpu: &mut GpuScorer,
    emit: impl FnMut(Value),
) -> Result<(), String> {
    trials(false, diagnostic, single, four, ten, gpu, emit)
}

/// P1C changes only the scorer for the largest difference bin, never the order.
pub fn measure_excess(
    diagnostic: bool,
    single: &mut CpuScorer,
    four: &mut CpuScorer,
    ten: &mut CpuScorer,
    gpu: &mut GpuScorer,
    emit: impl FnMut(Value),
) -> Result<(), String> {
    trials(true, diagnostic, single, four, ten, gpu, emit)
}

fn trials(
    excess: bool,
    diagnostic: bool,
    single: &mut CpuScorer,
    four: &mut CpuScorer,
    ten: &mut CpuScorer,
    gpu: &mut GpuScorer,
    mut emit: impl FnMut(Value),
) -> Result<(), String> {
    if [&*single, &*four, &*ten].map(crate::cpu::diagnostic::workers) != [1, 4, 10] {
        return Err("expected inline, four and ten workers".into());
    }
    let inputs = prescreen::inputs(false, "mixed")?;
    let (mixed, checksum) = inputs.prepare()?;
    let direct: Vec<_> = mixed
        .pairs
        .iter()
        .enumerate()
        .filter(|(_, p)| crate::GLOBAL.exceeds_limit(p, capacity::CONTROL))
        .map(|(i, _)| i)
        .collect();
    if mixed.pairs.len() != 2048 || direct.len() != 118 || gpu.score_limit() != capacity::CONTROL {
        return Err("unexpected mixed development panel or score limit".into());
    }
    let isolated = subset(&mixed, &direct);
    let oracle = single.score(&mixed).map_err(|e| e.to_string())?;
    let costs = oracle
        .iter()
        .map(|r| match r.score {
            Score::Complete(c) => Ok(c),
            Score::OverLimit => Err("incomplete inline oracle"),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut panel =
        json!({"type":"workload", "checksum":checksum, "direct":direct, "optimal_costs":costs});
    let isolated_truth: Vec<_> = direct.iter().map(|&i| oracle[i]).collect();
    let mut workloads = vec![
        ("isolated", &isolated, &isolated_truth),
        ("mixed", &mixed, &oracle),
    ];
    let (long, long_truth);
    if excess {
        let target: Vec<_> = direct
            .iter()
            .copied()
            .filter(|&i| excess_eligible(&mixed.pairs[i]))
            .collect();
        if target.len() != 35 {
            return Err("unexpected excess-wavefront subset".into());
        }
        panel["target"] = json!(target);
        long = subset(&mixed, &target);
        long_truth = target.iter().map(|&i| oracle[i]).collect();
        workloads.insert(0, ("long", &long, &long_truth));
    }
    emit(panel);
    for (name, batch, truth) in workloads {
        let positions: HashMap<_, _> = batch
            .pairs
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id(), i))
            .collect();
        let mut arms = Vec::new();
        for bypass in [false, true] {
            if (diagnostic && bypass != (name == "mixed")) || (excess && bypass && name != "mixed")
            {
                continue;
            }
            for candidate in [false, true] {
                let comparison = if excess {
                    Comparison::Excess(candidate)
                } else {
                    Comparison::Descending(candidate)
                };
                arms.push(Arm {
                    bypass,
                    comparison,
                    traced: false,
                });
                if diagnostic {
                    arms.push(Arm {
                        bypass,
                        comparison,
                        traced: true,
                    });
                }
            }
        }
        for (workers, cpu) in [(4, &mut *four), (10, &mut *ten)] {
            let mut invoke = |arm: Arm, trial: Option<usize>, position: usize| {
                let trace = arm.traced.then(|| Trace::new(workers));
                let start = Instant::now();
                let call = run(arm, batch, cpu, gpu, trace.as_ref(), start);
                let elapsed = start.elapsed().as_nanos();
                let mut row = json!({"type":"trial", "work":name, "workers":workers,
                    "trial":trial, "position":position, "arm":arm, "checksum":checksum});
                if let Some(trace) = trace {
                    let tasks: Vec<_> = trace
                        .tasks()
                        .map(|task| {
                            let mut entry = json!(task);
                            entry["input_index"] = json!(positions[&task.id]);
                            entry
                        })
                        .collect();
                    row["tasks"] = Value::Array(tasks);
                }
                let call = match call {
                    Ok(call) => call,
                    Err(reason) => {
                        row["type"] = json!("error");
                        row["reason"] = json!(reason);
                        emit(row);
                        return Err(reason);
                    }
                };
                call.verify(truth)?;
                if trial.is_some() {
                    row["raw_miss_ids"] = json!(call.raw_miss_ids());
                    row["elapsed_ns"] = json!(elapsed);
                    row["call"] = json!(call);
                    row["verified"] = json!(true);
                    emit(row);
                }
                Ok::<_, String>(())
            };
            for &arm in &arms {
                invoke(arm, None, 0)?;
                invoke(arm, None, 0)?;
            }
            for trial in 0..TRIALS {
                let mut order = arms.clone();
                order.rotate_left((trial / 2) % arms.len());
                if trial % 2 == 1 {
                    order.reverse();
                }
                for (position, arm) in order.into_iter().enumerate() {
                    invoke(arm, Some(trial), position)?;
                }
            }
        }
    }
    Ok(())
}
