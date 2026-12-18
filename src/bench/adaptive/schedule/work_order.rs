//! Development-only comparison. Never schedule from an oracle or a saved timing.
use super::*;
use crate::{
    bench::TRIALS,
    cpu::{
        CpuScorer,
        diagnostic::{Trace, initial},
    },
    fallback,
    gpu::GpuScorer,
};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Copy, Serialize)]
struct Arm {
    bypass: bool,
    descending: bool,
    traced: bool,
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
    if arm.bypass {
        let d = fallback::route(
            batch,
            gpu.score_limit(),
            true,
            |recovery, b| {
                if recovery {
                    cpu.score(b)
                } else {
                    initial(cpu, b, arm.descending, trace, start)
                }
            },
            |b| gpu.score(b),
        )
        .map_err(|e| e.to_string())?;
        Ok(routed_call(d, gpu.score_limit(), start))
    } else {
        let before = Instant::now();
        let results =
            initial(cpu, batch, arm.descending, trace, start).map_err(|e| e.to_string())?;
        Ok(Call {
            cpu_assigned: results.len(),
            cpu_ns: before.elapsed().as_nanos(),
            results,
            elapsed_ns: start.elapsed().as_nanos(),
            ..Call::default()
        })
    }
}

/// In the diagnostic launch, pair traced and plain calls for the same 118 jobs
/// in isolation (pool) and inside the mixed batch (sequential bypass).
pub fn measure(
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
    emit(json!({"type":"workload", "checksum":checksum, "direct":direct, "optimal_costs":costs}));
    let isolated_truth: Vec<_> = direct.iter().map(|&i| oracle[i]).collect();
    for (name, batch, truth) in [
        ("isolated", &isolated, &isolated_truth),
        ("mixed", &mixed, &oracle),
    ] {
        let positions: HashMap<_, _> = batch
            .pairs
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id(), i))
            .collect();
        let mut arms = Vec::new();
        for bypass in [false, true] {
            if diagnostic && bypass != (name == "mixed") {
                continue;
            }
            for descending in [false, true] {
                arms.push(Arm {
                    bypass,
                    descending,
                    traced: false,
                });
                if diagnostic {
                    arms.push(Arm {
                        bypass,
                        descending,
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
                    let misses: Vec<_> = call
                        .stages
                        .iter()
                        .flat_map(|stage| &stage.raw)
                        .filter(|r| r.score == Score::OverLimit)
                        .map(|r| r.id)
                        .collect();
                    row["raw_miss_ids"] = json!(misses);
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
