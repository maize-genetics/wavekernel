use super::{
    Case, METHODS,
    reduce::{Reduction, reduce},
};
use crate::{
    Batch, PairResult, Score,
    bench::{Engines, Metal, Metrics, Output, Pool, TRIALS, oracle},
};
use rayon::prelude::*;
use serde_json::{Value, json};

pub fn measure(
    engines: &mut impl Engines,
    workers: &rayon::ThreadPool,
    cell: Case,
    seed: u64,
) -> Result<Vec<Value>, String> {
    let inputs = cell.inputs(seed);
    let (batch, checksum) = inputs.prepare()?;
    let (truth, costs) = oracle(engines, &batch, cell.pairs)?;
    let mut records = vec![json!({
        "type":"workload", "cell":cell, "checksum":checksum, "optimal_costs":costs,
        "mock":engines.is_mock()
    })];
    let mut run = |method: &str| -> Result<Value, String> {
        let pre = method.starts_with("pre_");
        let engine = if method.ends_with("gpu") { Metal } else { Pool };
        let start = engines.now();
        let mut direct = 0;
        let mut certified = 0;
        let mut merged = Vec::new();
        let mut positions = Vec::new();
        let residual;
        let (work, preprocess_ns) = if pre {
            let reductions: Vec<_> =
                workers.install(|| batch.pairs.par_iter().copied().map(reduce).collect());
            merged.reserve(cell.pairs);
            let mut pairs = Vec::with_capacity(cell.pairs);
            for (i, reduction) in reductions.into_iter().enumerate() {
                let score = match reduction {
                    Reduction::Direct(cost) => {
                        direct += 1;
                        Score::Complete(cost)
                    }
                    Reduction::Certified(cost) => {
                        certified += 1;
                        Score::Complete(cost)
                    }
                    Reduction::Residual(p) => {
                        positions.push(i);
                        pairs.push(p);
                        Score::OverLimit
                    }
                };
                merged.push(PairResult {
                    id: batch.pairs[i].id(),
                    score,
                });
            }
            // Trimmed slices of validated inputs retain unique IDs and order.
            residual = Batch { pairs };
            (&residual, engines.now().duration_since(start).as_nanos())
        } else {
            (&batch, 0)
        };
        let output = if work.pairs.is_empty() {
            Output {
                raw_gpu: (engine == Metal).then(Vec::new),
                ..Output::cpu(Vec::new())
            }
        } else {
            engines.score(engine, work)?
        };
        if pre {
            for (&i, &result) in positions.iter().zip(&output.results) {
                merged[i] = result;
            }
        }
        let elapsed_ns = engines.now().duration_since(start).as_nanos() as u64;

        // Both end-to-end and raw bounded GPU validation are outside timing.
        let subset;
        let expected = if pre {
            if merged != truth {
                return Err(format!("{method}: reconstructed results differ from WFA2"));
            }
            subset = positions.iter().map(|&i| truth[i]).collect::<Vec<_>>();
            &subset
        } else {
            &truth
        };
        let mut metrics = Metrics {
            repeats: 1,
            elapsed_ns,
            ..Metrics::default()
        };
        metrics.check(engine, output, expected, engines.score_limit())?;
        if !metrics.valid() || elapsed_ns == 0 {
            return Err(format!("{method}: invalid observation: {}", json!(metrics)));
        }
        Ok(json!({
            "type":"trial", "method":method, "checksum":checksum,
            "metrics":metrics, "preprocess_ns":preprocess_ns,
            "direct":direct, "certified":certified, "submitted":work.pairs.len()
        }))
    };
    for method in METHODS {
        run(method)?;
        run(method)?;
    }
    for trial in 0..TRIALS {
        let mut order = METHODS;
        order.rotate_left((trial / 2) % METHODS.len());
        if trial % 2 == 1 {
            order.reverse();
        }
        for (position, method) in order.into_iter().enumerate() {
            let mut row = run(method)?;
            row["trial"] = json!(trial);
            row["position"] = json!(position);
            records.push(row);
        }
    }
    Ok(records)
}
