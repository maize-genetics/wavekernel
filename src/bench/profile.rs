//! Paired Metal diagnostics only. These trials never select a winner.
use super::{Engines, Metal, Metrics, Output, Source, TARGET_NS, TRIALS, Workload, oracle, spread};
use crate::Batch;
use serde::Serialize;
use serde_json::{Value, json};

/// Actual copy lengths, including per-dispatch padding, not buffer capacities.
#[derive(Default, Serialize)]
pub struct Transfers {
    pub input_bytes: u64,
    pub base_bytes: u64,
    pub score_bytes: u64,
    pub timestamp_bytes: u64,
}

/// Totals across all scoring calls in a trial. The compute pass overlaps
/// host time and is not another host phase. Recovery is in `fallback_ns`.
#[derive(Default, Serialize)]
pub struct Phases {
    pub dispatches: usize,
    pub packing_ns: u64,
    pub staging_ns: u64,
    pub encoding_ns: u64,
    pub submission_ns: u64,
    pub waiting_ns: u64,
    pub readback_ns: u64,
    pub decoding_ns: u64,
    pub invalid_timestamp_count: usize,
    pub gpu_compute_ns: Option<u64>,
    // WK12 emits these separately. Keep the WK09 phase schema unchanged.
    #[serde(skip)]
    pub transfers: Transfers,
}

pub fn plan() -> Vec<Workload> {
    super::plan(Source::Synthetic, true)
        .into_iter()
        .filter(|w| w.length == Some(1000) && w.pairs == 8192)
        .chain(
            super::plan(Source::MaizeDevelopment, true)
                .into_iter()
                .filter(|w| w.layout == "mixed" && w.pairs == 256),
        )
        .collect()
}

pub(super) fn sample(
    engines: &mut impl Engines,
    batch: &Batch<'_>,
    oracle: &[crate::PairResult],
    repeats: usize,
    on: bool,
    mut profiled: impl FnMut(&Batch<'_>, &mut Phases) -> Result<Output, String>,
) -> Result<(Metrics, Option<Phases>), String> {
    let limit = engines.score_limit();
    let mut metrics = Metrics::default();
    let mut phases = Phases::default();
    for _ in 0..repeats {
        let start = engines.now();
        let output = if on {
            profiled(batch, &mut phases)
        } else {
            engines.score(Metal, batch)
        };
        metrics.elapsed_ns += engines.now().duration_since(start).as_nanos() as u64;
        metrics.repeats += 1;
        metrics.check(Metal, output?, oracle, limit)?;
    }
    if metrics.elapsed_ns == 0 {
        return Err("clock resolution insufficient".into());
    }
    Ok((metrics, on.then_some(phases)))
}

/// Use the ordinary Metal engine as the control. Both paths see the same
/// validated inputs, WFA2 oracle and number of repeats per paired trial.
pub fn measure(
    engines: &mut impl Engines,
    work: Workload,
    mut profiled: impl FnMut(&Batch<'_>, &mut Phases) -> Result<Output, String>,
) -> Result<Vec<Value>, String> {
    let inputs = work.inputs()?;
    let (batch, checksum) = inputs.prepare()?;
    let (oracle, costs) = oracle(engines, &batch, work.pairs)?;
    let limit = engines.score_limit();
    let mock = engines.is_mock();
    let mut records = vec![
        json!({"type":"workload","workload":work,"checksum":checksum,
        "mock":mock,"optimal_costs":costs,"score_limit":limit}),
    ];

    let mut sample =
        |on: bool, repeats: usize| sample(engines, &batch, &oracle, repeats, on, &mut profiled);
    let mut fastest = u64::MAX;
    for on in [false, true, true, false] {
        let (warm, _) = sample(on, 1)?;
        if !warm.valid() {
            return Err(format!("Metal warmup disagreement (profiling={on})"));
        }
        fastest = fastest.min(warm.elapsed_ns);
    }
    let repeats = TARGET_NS.div_ceil(fastest).clamp(1, 4096) as usize;
    let mut latency = [[0.0; 2]; TRIALS];
    let mut valid = true;
    for (trial, pair) in latency.iter_mut().enumerate() {
        for position in 0..2 {
            let on = (trial + position) % 2 == 1;
            let (metrics, phases) = sample(on, repeats)?;
            valid &= metrics.valid();
            let ns = metrics.elapsed_ns as f64 / repeats as f64;
            pair[on as usize] = ns;
            let mut row = json!(metrics);
            row["type"] = json!("trial");
            row["workload"] = json!(work);
            row["checksum"] = json!(checksum);
            row["mock"] = json!(mock);
            row["trial"] = json!(trial);
            row["position"] = json!(position);
            row["profiling"] = json!(on);
            row["latency_ns"] = json!(ns);
            row["phases"] = json!(phases);
            records.push(row);
        }
    }
    let statistics = valid.then(|| {
        json!({
            "control_ns":spread(latency.map(|p|p[0])),
            "profiled_ns":spread(latency.map(|p|p[1])),
            "overhead_ns":spread(latency.map(|p|p[1]-p[0])),
            "overhead_percent":spread(latency.map(|p|100.0*(p[1]/p[0]-1.0)))
        })
    });
    records.push(
        json!({"type":"summary","workload":work,"checksum":checksum,"mock":mock,
        "valid":valid,"eligible":false,"statistics":statistics}),
    );
    Ok(records)
}
