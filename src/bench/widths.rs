//! WK10: paired end-to-end Metal latencies against the 64-lane control.
use super::{Engines, Metal, Source, TARGET_NS, TRIALS, Workload, oracle, sample, spread};
use serde_json::{Value, json};

pub const CONTROL: u32 = 64;
pub const LANES: [u32; 4] = [16, 32, CONTROL, 128];

pub trait WidthEngines: Engines {
    /// Select a precompiled pipeline outside the timed scoring call.
    fn select_width(&mut self, lanes: u32) -> Result<(), String>;
}

pub fn plan() -> Vec<Workload> {
    super::plan(Source::Synthetic, true)
        .into_iter()
        .filter(|w| {
            w.pairs == 8192
                && matches!(
                    (w.length, w.edit_percent),
                    (Some(150), _) | (Some(1000), Some(5))
                )
        })
        .chain(
            super::plan(Source::MaizeDevelopment, true)
                .into_iter()
                .filter(|w| matches!((w.pairs, w.length), (32, Some(150)) | (256, None))),
        )
        .collect()
}

fn comparison(ratios: [f64; TRIALS], eligible: bool) -> &'static str {
    super::paired_winner(&ratios, eligible, "control", "variant")
}

pub fn measure(
    engines: &mut impl WidthEngines,
    work: Workload,
    widths: &[u32],
    parity_verified_release: bool,
) -> Result<Vec<Value>, String> {
    let control = widths
        .iter()
        .position(|&n| n == CONTROL)
        .ok_or("missing 64-lane control")?;
    for (i, lanes) in widths.iter().enumerate() {
        if !LANES.contains(lanes) || widths[..i].contains(lanes) {
            return Err(format!("unexpected or duplicate workgroup size {lanes}"));
        }
    }
    let inputs = work.inputs()?;
    let (batch, checksum) = inputs.prepare()?;
    let (oracle, costs) = oracle(engines, &batch, work.pairs)?;
    let mock = engines.is_mock();
    let limit = engines.score_limit();
    let mut fastest = u64::MAX;
    for &lanes in widths {
        engines.select_width(lanes)?;
        if engines.score_limit() != limit {
            return Err(format!("score limit changed at {lanes} lanes"));
        }
        for _ in 0..2 {
            let warm = sample(engines, Metal, &batch, &oracle, 1);
            if !warm.valid() {
                return Err(format!("{lanes}-lane warmup failed: {}", json!(warm)));
            }
            fastest = fastest.min(warm.elapsed_ns);
        }
    }
    let repeats = TARGET_NS.div_ceil(fastest).clamp(1, 4096) as usize;
    let mut records = vec![
        json!({"type":"workload","workload":work,"checksum":checksum,
        "mock":mock,"optimal_costs":costs,"score_limit":limit}),
    ];
    let mut latency = [[0.0; LANES.len()]; TRIALS];
    let mut valid = true;
    let mut all_fallback = false;
    for (trial, times) in latency.iter_mut().enumerate() {
        // Reverse each rotation so each pair runs in both orders five times.
        let mut order: Vec<_> = (0..widths.len()).collect();
        order.rotate_left((trial / 2) % widths.len());
        if trial % 2 == 1 {
            order.reverse();
        }
        for (position, index) in order.into_iter().enumerate() {
            let lanes = widths[index];
            engines.select_width(lanes)?;
            let metrics = sample(engines, Metal, &batch, &oracle, repeats);
            valid &= metrics.valid();
            all_fallback |= metrics.valid() && metrics.gpu_completed == 0;
            let ns = metrics.elapsed_ns as f64 / metrics.repeats as f64;
            times[index] = ns;
            let mut row = json!(metrics);
            row["type"] = json!("trial");
            row["workload"] = json!(work);
            row["checksum"] = json!(checksum);
            row["mock"] = json!(mock);
            row["trial"] = json!(trial);
            row["position"] = json!(position);
            row["lanes"] = json!(lanes);
            row["latency_ns"] = json!(metrics.valid().then_some(ns));
            records.push(row);
        }
    }
    let eligible = valid && !all_fallback && !mock && parity_verified_release;
    let statistics = valid.then(|| {
        widths
            .iter()
            .enumerate()
            .map(|(i, &lanes)| {
                let times = latency.map(|row| row[i]);
                let ratios = latency.map(|row| row[control] / row[i]);
                json!({
                    "lanes": lanes, "latency_ns": spread(times),
                    "pairs_per_second": spread(times.map(|t| work.pairs as f64 * 1e9 / t)),
                    "control_over_variant": ratios, "ratio": spread(ratios),
                    "outcome": if i == control {"baseline"} else {comparison(ratios, eligible)}
                })
            })
            .collect::<Vec<_>>()
    });
    records.push(
        json!({"type":"summary","workload":work,"checksum":checksum,"mock":mock,
        "valid":valid, "eligible":eligible, "all_fallback":all_fallback, "statistics":statistics}),
    );
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_decisions_need_eight_paired_wins_and_parity() {
        let mut ratios = [1.05; TRIALS];
        ratios[..7].fill(1.2);
        assert_eq!(comparison(ratios, true), "inconclusive");
        ratios[7] = 1.2;
        assert_eq!(comparison(ratios, true), "variant");
        assert_eq!(comparison(ratios, false), "inconclusive");
        assert_eq!(comparison(ratios.map(|r| 1.0 / r), true), "control");
    }
}
