//! Paired host-latency trials. Generation, validation and reporting are untimed.
pub mod adaptive;
pub mod capacity;
pub mod controls;
pub mod crossover;
pub mod development;
pub mod extension;
pub mod groups;
pub mod preprocess;
pub mod profile;
pub mod selection;
pub mod stream;
pub mod structural;
mod sweep;
pub mod sweet_spot;
pub mod widths;
mod workload;

use crate::{Batch, PairResult, Score};
use serde::Serialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
pub use workload::{SEED, Source, Workload, plan};

pub const TRIALS: usize = 10;
const TARGET_NS: u64 = 2_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    Single,
    Pool,
    Metal,
}
use Engine::{Metal, Pool, Single};
const ENGINES: [Engine; 3] = [Single, Pool, Metal];

pub struct Output {
    pub results: Vec<PairResult>,
    pub raw_gpu: Option<Vec<PairResult>>,
    pub gpu_completed: usize,
    pub fallback_count: usize,
    pub fallback_elapsed: Duration,
}

impl Output {
    pub fn cpu(results: Vec<PairResult>) -> Self {
        Self {
            results,
            raw_gpu: None,
            gpu_completed: 0,
            fallback_count: 0,
            fallback_elapsed: Duration::ZERO,
        }
    }
}

pub trait Engines {
    fn score(&mut self, engine: Engine, batch: &Batch<'_>) -> Result<Output, String>;
    fn score_limit(&self) -> u32;
    fn is_mock(&self) -> bool {
        true
    }
    fn now(&self) -> Instant {
        Instant::now()
    }
}

// Each order is followed by its reverse. Pool precedes Metal on even
// trials, Metal precedes pool on odd trials. Every pair goes first five times.
fn order(trial: usize) -> [Engine; 3] {
    let mut sequence = match (trial / 2) % 3 {
        0 => [Single, Pool, Metal],
        1 => [Pool, Single, Metal],
        _ => [Pool, Metal, Single],
    };
    if trial % 2 == 1 {
        sequence.reverse();
    }
    sequence
}

#[derive(Default, Serialize)]
struct Metrics {
    repeats: usize,
    elapsed_ns: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    batch_ns: Vec<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    grouping_ns: Option<u64>,
    gpu_completed: usize,
    fallback_count: usize,
    fallback_ns: u64,
    raw_disagreements: usize,
    disagreements: usize,
    error: Option<String>,
}

impl Metrics {
    fn valid(&self) -> bool {
        self.error.is_none() && self.raw_disagreements == 0 && self.disagreements == 0
    }

    fn check(
        &mut self,
        engine: Engine,
        output: Output,
        oracle: &[PairResult],
        limit: u32,
    ) -> Result<(), String> {
        if output.results.len() != oracle.len() {
            return Err("wrong result count".into());
        }
        self.disagreements += output
            .results
            .iter()
            .zip(oracle)
            .filter(|(a, b)| a != b)
            .count();
        if engine == Metal {
            let raw = output.raw_gpu.ok_or("missing raw GPU output")?;
            let completed = raw
                .iter()
                .filter(|r| matches!(r.score, Score::Complete(_)))
                .count();
            if raw.len() != oracle.len()
                || completed != output.gpu_completed
                || raw.len() - completed != output.fallback_count
            {
                return Err("inconsistent GPU counts".into());
            }
            for (r, expected) in raw.iter().zip(oracle) {
                let bounded = match expected.score {
                    Score::Complete(c) if c <= limit => expected.score,
                    _ => Score::OverLimit,
                };
                self.raw_disagreements += usize::from(r.id != expected.id || r.score != bounded);
            }
            self.gpu_completed += completed;
            self.fallback_count += output.fallback_count;
            self.fallback_ns += output.fallback_elapsed.as_nanos() as u64;
        }
        Ok(())
    }
}

fn sample(
    engines: &mut impl Engines,
    engine: Engine,
    batch: &Batch<'_>,
    oracle: &[PairResult],
    repeats: usize,
) -> Metrics {
    sample_with(engines, engine, oracle, repeats, false, |e| {
        e.score(engine, batch)
    })
}

fn sample_with<E: Engines>(
    engines: &mut E,
    engine: Engine,
    oracle: &[PairResult],
    repeats: usize,
    record_batches: bool,
    mut score: impl FnMut(&mut E) -> Result<Output, String>,
) -> Metrics {
    let mut metrics = Metrics::default();
    for _ in 0..repeats {
        let start = engines.now();
        let output = score(engines);
        let elapsed = engines.now().duration_since(start).as_nanos() as u64;
        metrics.elapsed_ns += elapsed;
        if record_batches {
            metrics.batch_ns.push(elapsed);
        }
        metrics.repeats += 1;
        if let Err(error) =
            output.and_then(|o| metrics.check(engine, o, oracle, engines.score_limit()))
        {
            metrics.error = Some(error);
            break;
        }
    }
    if metrics.elapsed_ns == 0 && metrics.error.is_none() {
        metrics.error = Some("clock resolution insufficient".into());
    }
    metrics
}

fn spread(mut values: [f64; TRIALS]) -> Value {
    values.sort_by(f64::total_cmp);
    json!({"q1":values[2], "median":(values[4]+values[5])/2.0, "q3":values[7]})
}

// Ratios are numerator latency / denominator latency; lower latency wins.
fn paired_winner(
    ratios: &[f64; TRIALS],
    eligible: bool,
    numerator: &'static str,
    denominator: &'static str,
) -> &'static str {
    if !eligible {
        "inconclusive"
    } else if ratios.iter().filter(|&&r| r > 1.05).count() >= 8 {
        denominator
    } else if ratios.iter().filter(|&&r| r < 1.0 / 1.05).count() >= 8 {
        numerator
    } else {
        "inconclusive"
    }
}

fn summary(latency: [[f64; 3]; TRIALS], eligible: bool, pairs: usize) -> Value {
    let stats = ENGINES.map(|engine| {
        let times = latency.map(|row| row[engine as usize]);
        json!({"engine":engine, "latency_ns":spread(times),
            "pairs_per_second":spread(times.map(|ns| pairs as f64 * 1e9 / ns))})
    });
    let comparisons = [Single, Pool].map(|cpu| {
        let ratios = latency.map(|row| row[cpu as usize] / row[Metal as usize]);
        let outcome = paired_winner(&ratios, eligible, "cpu", "metal");
        json!({"cpu":cpu, "cpu_over_metal":ratios, "ratio":spread(ratios), "outcome":outcome})
    });
    json!({"engines":stats,"comparisons":comparisons})
}

fn oracle(
    engines: &mut impl Engines,
    batch: &Batch<'_>,
    pairs: usize,
) -> Result<(Vec<PairResult>, Vec<u32>), String> {
    let oracle = engines.score(Single, batch)?.results;
    if oracle.len() != pairs {
        return Err("incomplete oracle".into());
    }
    let costs = oracle
        .iter()
        .enumerate()
        .map(|(i, r)| match r.score {
            Score::Complete(c) if r.id as usize == i => Ok(c),
            _ => Err("unordered or unresolved oracle"),
        })
        .collect::<Result<_, _>>()?;
    Ok((oracle, costs))
}

/// Run one workload using a single validated batch. A mock can never qualify
/// for a decision, even when the caller requests a full comparison.
pub fn measure(
    engines: &mut impl Engines,
    work: Workload,
    parity_verified_full_run: bool,
) -> Result<Vec<Value>, String> {
    if let Some(reason) = work.unavailable() {
        return Ok(vec![
            json!({"type":"unavailable","workload":work,"reason":reason,"mock":engines.is_mock()}),
        ]);
    }
    let inputs = work.inputs()?;
    let (batch, checksum) = inputs.prepare()?;
    let mock = engines.is_mock();
    let mut all_fallback = false;
    let (oracle, costs) = oracle(engines, &batch, work.pairs)?;

    let mut repeats = [1; 3];
    for engine in ENGINES {
        let mut fastest = u64::MAX;
        for _ in 0..2 {
            let warm = sample(engines, engine, &batch, &oracle, 1);
            if !warm.valid() {
                return Err(format!(
                    "{engine:?} warmup failed: {}",
                    serde_json::to_string(&warm).unwrap()
                ));
            }
            fastest = fastest.min(warm.elapsed_ns);
        }
        repeats[engine as usize] = TARGET_NS.div_ceil(fastest).clamp(1, 4096) as usize;
    }

    let mut records = vec![
        json!({"type":"workload","workload":work,"checksum":checksum,
        "mock":mock,"optimal_costs":costs,"score_limit":engines.score_limit()}),
    ];
    let mut latency = [[0.0; 3]; TRIALS];
    let mut valid = true;
    for (trial, times) in latency.iter_mut().enumerate() {
        for (position, engine) in order(trial).into_iter().enumerate() {
            let metrics = sample(engines, engine, &batch, &oracle, repeats[engine as usize]);
            let ns = metrics.elapsed_ns as f64 / metrics.repeats as f64;
            times[engine as usize] = ns;
            valid &= metrics.valid();
            all_fallback |= engine == Metal && metrics.valid() && metrics.gpu_completed == 0;
            let ok = metrics.error.is_none();
            let mut row = json!(metrics);
            row["type"] = json!("trial");
            row["workload"] = json!(work);
            row["checksum"] = json!(checksum);
            row["mock"] = json!(mock);
            row["trial"] = json!(trial);
            row["position"] = json!(position);
            row["engine"] = json!(engine);
            row["latency_ns"] = json!(ok.then_some(ns));
            row["pairs_per_second"] = json!(ok.then(|| work.pairs as f64 * 1e9 / ns));
            row["gpu_completion_fraction"] = json!(
                (ok && engine == Metal)
                    .then(|| metrics.gpu_completed as f64 / (work.pairs * metrics.repeats) as f64)
            );
            records.push(row);
        }
    }
    let eligible = parity_verified_full_run && !mock && valid && !all_fallback;
    records.push(
        json!({"type":"summary","workload":work,"checksum":checksum,"mock":mock,
        "valid":valid,"eligible":eligible,"all_fallback":all_fallback,
        "statistics":valid.then(|| summary(latency,eligible,work.pairs))}),
    );
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions_require_eight_paired_wins_outside_the_noise_band() {
        let mut times = [[105.0, 100.0, 100.0]; TRIALS];
        let outcome =
            |times, eligible| summary(times, eligible, 1)["comparisons"][0]["outcome"].clone();
        assert_eq!(outcome(times, true), "inconclusive");
        for row in &mut times[..7] {
            row[0] = 110.0;
        }
        assert_eq!(outcome(times, true), "inconclusive");
        times[7][0] = 110.0;
        assert_eq!(outcome(times, true), "metal");
        assert_eq!(outcome(times, false), "inconclusive");
        for row in &mut times[..8] {
            row[0] = 90.0;
        }
        assert_eq!(outcome(times, true), "cpu");
    }
}
