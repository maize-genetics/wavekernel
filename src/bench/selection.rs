//! WK19: time a frozen routing hypothesis, not a public scoring mode.
use super::{
    Batch, Engine, Engines, Metal, Pool, Single, TARGET_NS, TRIALS,
    crossover::{Case, Cell},
    oracle, sample, sample_with,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::hint::black_box;

pub const WORKERS: usize = 10;

#[derive(Clone, Copy, Serialize)]
pub struct Evaluation {
    round: usize,
    seed: u64,
    workload: Cell,
}

pub fn plan() -> Vec<Evaluation> {
    let grouped = |length, edit_bps| Case::Grouped { length, edit_bps };
    let cases = [
        (1, grouped(150, 500)),
        (32, grouped(150, 500)),
        (256, grouped(150, 10)),
        (256, Case::FallbackHeavy),
        (8192, Case::Mixed),
        (8192, grouped(1000, 500)),
        (32768, grouped(1000, 500)),
        (2048, grouped(2000, 500)),
        (8192, grouped(2000, 500)),
        (8192, grouped(2000, 100)),
        (8192, grouped(2000, 1300)),
    ];
    let mut plan = Vec::new();
    for round in 0..2 {
        for (i, (pairs, case)) in cases.into_iter().enumerate() {
            plan.push(Evaluation {
                round,
                seed: 0x1900 + (round * 0x100 + i) as u64,
                workload: Cell { pairs, case },
            });
        }
    }
    plan
}

// WK15's two closest median comparisons with ten workers. Deliberately
// blind to edit rates: equal query shapes must take the same route.
fn route(batch: &Batch<'_>, adapter: Option<&str>) -> (Engine, &'static str) {
    let n = batch.pairs.len();
    if n <= 1 {
        return (Single, "no_parallel_work");
    }
    match adapter {
        None => return (Pool, "no_device"),
        Some("Apple M5") => {}
        Some(_) => return (Pool, "unclassified_device"),
    }
    if n >= 8192 {
        let length = batch.pairs[0].query().len();
        if (length == 2000 || (length == 1000 && n >= 32768))
            && batch.pairs.iter().all(|p| p.query().len() == length)
        {
            return (Metal, "m5_large_uniform");
        }
    }
    (Pool, "outside_m5_window")
}

pub fn measure(
    engines: &mut impl Engines,
    evaluation: Evaluation,
    adapter: &str,
) -> Result<Vec<Value>, String> {
    let inputs = evaluation.workload.inputs(evaluation.seed)?;
    let (batch, checksum) = inputs.prepare()?;
    let device = Some(adapter);
    let (selected, reason) = route(&batch, device);
    let (truth, costs) = oracle(engines, &batch, evaluation.workload.pairs)?;
    let mut records = vec![json!({
        "type":"workload", "evaluation":evaluation, "checksum":checksum,
        "mock":engines.is_mock(), "optimal_costs":costs, "route":selected, "reason":reason
    })];
    let methods = [
        ("single", Single),
        ("pool", Pool),
        ("metal", Metal),
        ("policy", selected),
    ];
    let mut run = |i: usize, repeats| {
        let (method, engine) = methods[i];
        let metrics = if method == "policy" {
            // Recompute inside every timed call, including the shape scan.
            // A device failure propagates; never retry the batch on CPU.
            sample_with(engines, engine, &truth, repeats, false, |e| {
                let (actual, _) = route(black_box(&batch), black_box(device));
                e.score(actual, &batch)
            })
        } else {
            sample(engines, engine, &batch, &truth, repeats)
        };
        if !metrics.valid() {
            return Err(format!("{method}/{engine:?} failed: {}", json!(metrics)));
        }
        Ok(metrics)
    };
    let mut repeats = [0; 4];
    for (i, count) in repeats.iter_mut().enumerate() {
        let fastest = run(i, 1)?.elapsed_ns.min(run(i, 1)?.elapsed_ns);
        *count = TARGET_NS.div_ceil(fastest).clamp(1, 4096) as usize;
    }
    for trial in 0..TRIALS {
        let mut order = [0, 1, 2, 3];
        order.rotate_left((trial / 2) % methods.len());
        if trial % 2 == 1 {
            order.reverse();
        }
        for (position, i) in order.into_iter().enumerate() {
            let (method, engine) = methods[i];
            let metrics = run(i, repeats[i])?;
            records.push(json!({
                "type":"trial", "trial":trial, "position":position, "checksum":checksum,
                "method":method, "engine":engine, "metrics":metrics
            }));
        }
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pair;

    #[test]
    fn routing_uses_only_preflight_shape_and_device() {
        fn uniform(n: u32, pair: Pair<'_>) -> Batch<'_> {
            Batch::new((0..n).map(|id| Pair { id, ..pair }).collect()).unwrap()
        }
        let query = [b'A'; 2000];
        let m5 = Some("Apple M5");
        let mut batch = uniform(32768, Pair::new(0, &query[..1000], &query).unwrap());
        assert_eq!(route(&batch, m5).0, Metal);
        batch.pairs.pop();
        assert_eq!(route(&batch, m5).0, Pool);
        let mut batch = uniform(8192, Pair::new(0, &query, b"").unwrap());
        assert_eq!(route(&batch, None), (Pool, "no_device"));
        assert_eq!(route(&batch, Some("other")), (Pool, "unclassified_device"));
        assert_eq!(route(&batch, m5).0, Metal);
        batch.pairs[8191] = Pair::new(8191, b"A", b"A").unwrap();
        assert_eq!(route(&batch, m5).0, Pool);
        batch.pairs.pop();
        assert_eq!(route(&batch, m5).0, Pool);
        batch.pairs.truncate(1);
        assert_eq!(route(&batch, m5).0, Single);
    }
}
