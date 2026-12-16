//! Paired trials of precompiled Metal pipelines, with WK10's common repeat count.
use super::{
    Engines, Metal, TARGET_NS, TRIALS, Workload, capacity, oracle, paired_winner, sample, spread,
    widths,
};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Axis {
    Width,
    Capacity,
}

fn comparison(ratios: &[f64; TRIALS], eligible: bool, all_miss: bool) -> &'static str {
    paired_winner(ratios, eligible && !all_miss, "control", "variant")
}

pub(super) fn measure<E: Engines>(
    engines: &mut E,
    work: Workload,
    settings: &[u32],
    axis: Axis,
    parity_verified_release: bool,
    select: impl Fn(&mut E, u32) -> Result<(), String>,
) -> Result<Vec<Value>, String> {
    let (key, allowed, baseline) = match axis {
        Axis::Width => ("lanes", widths::LANES, widths::CONTROL),
        Axis::Capacity => ("score_limit", capacity::LIMITS, capacity::CONTROL),
    };
    let control = settings
        .iter()
        .position(|&n| n == baseline)
        .ok_or_else(|| format!("missing control {key}={baseline}"))?;
    for (i, value) in settings.iter().enumerate() {
        if !allowed.contains(value) || settings[..i].contains(value) {
            return Err(format!("unexpected or duplicate {key}={value}"));
        }
    }
    let inputs = work.inputs()?;
    let (batch, checksum) = inputs.prepare()?;
    let (oracle, costs) = oracle(engines, &batch, work.pairs)?;
    if let Some(mix) = work.mix
        && costs
            .iter()
            .enumerate()
            .any(|(i, &cost)| cost as usize != mix.cost(i))
    {
        return Err("controlled costs differ from WFA2".into());
    }
    let mock = engines.is_mock();
    let limit = if axis == Axis::Width {
        engines.score_limit()
    } else {
        baseline
    };
    let mut fastest = u64::MAX;
    for &value in settings {
        select(engines, value)?;
        for _ in 0..2 {
            let warm = sample(engines, Metal, &batch, &oracle, 1);
            if !warm.valid() {
                return Err(format!("{key}={value} warmup failed: {}", json!(warm)));
            }
            fastest = fastest.min(warm.elapsed_ns);
        }
    }
    let repeats = TARGET_NS.div_ceil(fastest).clamp(1, 4096) as usize;
    let mut records = vec![
        json!({"type":"workload","workload":work,"checksum":checksum,
        "mock":mock,"optimal_costs":costs,"score_limit":limit}),
    ];
    let mut latency = vec![[0.0; TRIALS]; settings.len()];
    let mut recovery = vec![[0.0; TRIALS]; settings.len()];
    let mut valid = true;
    let mut all_miss = vec![false; settings.len()];
    for trial in 0..TRIALS {
        // Reverse each rotation so each pair runs in both orders five times.
        let mut order: Vec<_> = (0..settings.len()).collect();
        order.rotate_left((trial / 2) % settings.len());
        if trial % 2 == 1 {
            order.reverse();
        }
        for (position, index) in order.into_iter().enumerate() {
            let value = settings[index];
            select(engines, value)?;
            let metrics = sample(engines, Metal, &batch, &oracle, repeats);
            valid &= metrics.valid();
            all_miss[index] |= metrics.valid() && metrics.gpu_completed == 0;
            let ns = metrics.elapsed_ns as f64 / metrics.repeats as f64;
            latency[index][trial] = ns;
            recovery[index][trial] = metrics.fallback_ns as f64 / metrics.repeats as f64;
            let mut row = json!(metrics);
            row["type"] = json!("trial");
            row["workload"] = json!(work);
            row["checksum"] = json!(checksum);
            row["mock"] = json!(mock);
            row["trial"] = json!(trial);
            row["position"] = json!(position);
            row[key] = json!(value);
            row["latency_ns"] = json!(metrics.valid().then_some(ns));
            records.push(row);
        }
    }
    // An all-miss small bound must not veto a comparison of two larger bounds.
    let eligible = valid && !mock && parity_verified_release && !all_miss[control];
    let statistics = valid.then(|| {
        settings
            .iter()
            .enumerate()
            .map(|(i, &value)| {
                let times = latency[i];
                let ratios = std::array::from_fn(|t| latency[control][t] / times[t]);
                let outcome = if i == control {
                    "baseline"
                } else {
                    comparison(&ratios, eligible, all_miss[i])
                };
                let mut stats = json!({
                    (key): value, "latency_ns": spread(times),
                    "pairs_per_second": spread(times.map(|t| work.pairs as f64 * 1e9 / t)),
                    "control_over_variant": ratios, "ratio": spread(ratios),
                    "outcome": outcome
                });
                if axis == Axis::Capacity {
                    let completed = costs.iter().filter(|&&c| c <= value).count();
                    stats["eligible"] = json!(eligible && !all_miss[i]);
                    stats["gpu_completed"] = json!(completed);
                    stats["fallback_count"] = json!(work.pairs - completed);
                    stats["fallback_ns"] = spread(recovery[i]);
                }
                stats
            })
            .collect::<Vec<_>>()
    });
    records.push(
        json!({"type":"summary","workload":work,"checksum":checksum,"mock":mock,
        "valid":valid, "eligible":eligible, "all_fallback":all_miss[control], "statistics":statistics}),
    );
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions_need_eight_paired_wins_parity_and_gpu_completions() {
        let mut ratios = [1.05; TRIALS];
        ratios[..7].fill(1.2);
        assert_eq!(comparison(&ratios, true, false), "inconclusive");
        ratios[7] = 1.2;
        assert_eq!(comparison(&ratios, true, false), "variant");
        assert_eq!(comparison(&ratios, false, false), "inconclusive");
        assert_eq!(comparison(&ratios, true, true), "inconclusive");
        assert_eq!(comparison(&ratios.map(|r| 1.0 / r), true, false), "control");
    }
}
