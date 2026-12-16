//! WK14: fixed-depth submission, with complete fill-to-drain host timing.
use super::{
    Engines, Metal, Metrics, Output, TRIALS, Workload, capacity, oracle, paired_winner, profile,
    spread,
};
use crate::{Batch, PairResult};
use serde::Serialize;
use serde_json::{Value, json};

pub const BATCHES: usize = 8;

#[derive(Default, Serialize)]
pub struct Stats {
    pub submissions: usize,
    pub peak_depth: usize,
    pub peak_buffer_bytes: u64,
    pub peak_upload_bytes: u64,
    pub packing_bytes: u64,
    pub batch_ns: Vec<u64>,
}

pub struct Run {
    pub stats: Stats,
    pub outputs: Vec<Output>,
}

/// Benchmark-only entry point. The ordinary scoring contract stays synchronous.
#[cfg(all(feature = "gpu", feature = "wfa2"))]
pub fn score(
    scorer: &mut crate::fallback::ExactScorer,
    batches: &[Batch<'_>],
    depth: usize,
) -> Result<Run, String> {
    if !(1..=BATCHES).contains(&batches.len()) {
        return Err(format!("expected 1..={BATCHES} benchmark batches"));
    }
    let mut outputs = Vec::with_capacity(batches.len());
    let stats = scorer.stream(batches, depth, |batch| {
        outputs.push(Output {
            raw_gpu: Some(batch.raw_gpu),
            results: batch.results,
            gpu_completed: batch.gpu_completed,
            fallback_count: batch.fallback_count,
            fallback_elapsed: batch.fallback_elapsed,
        });
    })?;
    Ok(Run { stats, outputs })
}

pub fn plan() -> Vec<Workload> {
    // Smallest first so a previous large allocation doesn't hide memory costs.
    let mut work = profile::plan();
    work.push(capacity::controlled(289, 64));
    work.sort_by_key(|w| w.pairs);
    work
}

pub trait StreamEngines: Engines {
    fn stream(&mut self, depth: usize, batches: &[Batch<'_>]) -> Result<Run, String>;
}

struct Sample {
    metrics: Metrics,
    stats: Stats,
}

fn trial(
    engines: &mut impl StreamEngines,
    depth: usize,
    batches: &[Batch<'_>],
    expected: &[Vec<PairResult>],
) -> Result<Sample, String> {
    let start = engines.now();
    let run = engines.stream(depth, batches);
    let elapsed_ns = engines.now().duration_since(start).as_nanos() as u64;
    let Run { stats, outputs } = run?;
    let n = batches.len();
    if outputs.len() != n
        || stats.batch_ns.len() != n
        || stats.submissions < n
        || stats.peak_depth != depth.min(stats.submissions)
        || stats.peak_buffer_bytes == 0
        || stats.peak_upload_bytes == 0
        || stats.packing_bytes == 0
        || stats.batch_ns.iter().any(|&ns| ns == 0 || ns > elapsed_ns)
    {
        return Err("incomplete or inconsistent stream accounting".into());
    }
    let mut metrics = Metrics {
        repeats: 1,
        elapsed_ns,
        ..Default::default()
    };
    for (output, truth) in outputs.into_iter().zip(expected) {
        metrics.check(Metal, output, truth, engines.score_limit())?;
    }
    Ok(Sample { metrics, stats })
}

fn distribution(mut samples: Vec<u64>) -> Value {
    samples.sort_unstable();
    let n = samples.len();
    json!({"median":(samples[(n-1)/2] as f64 + samples[n/2] as f64) / 2.0,
        "p95":samples[(95*n).div_ceil(100)-1],"max":samples[n-1]})
}

pub fn measure(
    engines: &mut impl StreamEngines,
    work: Workload,
    verified_release: bool,
) -> Result<Vec<Value>, String> {
    let inputs = work.inputs()?;
    let (batch, checksum) = inputs.prepare()?;
    let (truth, costs) = oracle(engines, &batch, work.pairs)?;
    if let Some(mix) = work.mix
        && costs
            .iter()
            .enumerate()
            .any(|(i, &cost)| cost as usize != mix.cost(i))
    {
        return Err("controlled costs differ from WFA2".into());
    }
    let mock = engines.is_mock();
    let mut records = vec![
        json!({"type":"workload","workload":work,"checksum":checksum,
        "mock":mock,"optimal_costs":costs,"score_limit":engines.score_limit()}),
    ];
    // Rotate pairs and their IDs together. Both paths receive exactly the
    // same eight batches; a stale read from a previous slot fails validation.
    let mut batches = Vec::new();
    let mut expected = Vec::new();
    for i in 0..BATCHES {
        let mut pairs = batch.pairs.clone();
        let mut reference = truth.clone();
        pairs.rotate_left(i * work.pairs / BATCHES);
        reference.rotate_left(i * work.pairs / BATCHES);
        batches.push(Batch { pairs });
        expected.push(reference);
    }
    let mut valid = true;
    for count in [1, BATCHES] {
        let pairs = work.pairs * count;
        let batches = &batches[..count];
        let mut run = |depth| trial(engines, depth, batches, &expected[..count]);
        for depth in [1, 2, 2, 1] {
            if !run(depth)?.metrics.valid() {
                return Err(format!("stream warmup disagreement at depth {depth}"));
            }
        }
        let mut all_miss = false;
        let mut times = [[0.0; 2]; TRIALS];
        let mut latency = [vec![], vec![]];
        let mut peaks = [0; 2];
        for (t, pair) in times.iter_mut().enumerate() {
            for position in 0..2 {
                let index = (t + position) % 2;
                let depth = index + 1;
                let Sample { metrics, stats } = run(depth)?;
                valid &= metrics.valid();
                all_miss |= metrics.gpu_completed == 0;
                let ns = metrics.elapsed_ns as f64;
                pair[index] = ns;
                latency[index].extend_from_slice(&stats.batch_ns);
                peaks[index] = peaks[index].max(stats.peak_buffer_bytes);
                let mut row = json!(metrics);
                row["type"] = json!("trial");
                row["workload"] = json!(work);
                row["checksum"] = json!(checksum);
                row["mock"] = json!(mock);
                row["trial"] = json!(t);
                row["position"] = json!(position);
                row["depth"] = json!(depth);
                row["batches"] = json!(count);
                row["pairs_per_second"] = json!(pairs as f64 * 1e9 / ns);
                row["stream"] = json!(stats);
                records.push(row);
            }
        }
        // One submission cannot demonstrate overlap, regardless of jitter.
        let eligible = count > 1 && verified_release && !mock && valid && !all_miss;
        let ratios = times.map(|[one, two]| one / two);
        let stats = valid.then(|| {
            let depths = [0, 1].map(|i| {
                json!({
                    "depth": i + 1, "elapsed_ns":spread(times.map(|pair| pair[i])),
                    "pairs_per_second":spread(times.map(|pair| pairs as f64 * 1e9 / pair[i])),
                    "batch_ns":distribution(std::mem::take(&mut latency[i])),
                    "peak_buffer_bytes":peaks[i]
                })
            });
            json!({"depths":depths,"one_over_two":ratios,"ratio":spread(ratios),
                "outcome":paired_winner(&ratios, eligible, "one", "two")})
        });
        records.push(json!({"type":"summary","workload":work,"checksum":checksum,
            "mock":mock,"batches":count,"valid":valid,"eligible":eligible,
            "all_fallback":all_miss,"statistics":stats}));
    }
    Ok(records)
}
