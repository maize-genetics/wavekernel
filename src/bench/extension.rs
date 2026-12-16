//! WK12: compare match extension without changing the wavefront or score bound.
use super::{Engines, Output, TARGET_NS, TRIALS, Workload, oracle, paired_winner, profile, spread};
use crate::Batch;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Extension {
    #[default]
    Byte,
    Word,
    TwoBit,
}

pub const VARIANTS: [Extension; 3] = [Extension::Byte, Extension::Word, Extension::TwoBit];

pub trait ExtensionEngines: Engines {
    fn select_extension(&mut self, extension: Extension) -> Result<(), String>;
}

pub fn plan() -> Vec<Workload> {
    let mut work = profile::plan();
    work.insert(
        0,
        Workload {
            layout: "identical",
            edit_percent: Some(0),
            ..work[0]
        },
    );
    work
}

/// Pair ordinary and diagnostic calls for each variant. Only ordinary
/// latency enters the comparison; both must pass the same WFA2 oracle.
pub fn measure(
    engines: &mut impl ExtensionEngines,
    work: Workload,
    parity_verified_release: bool,
    mut profiled: impl FnMut(Extension, &Batch<'_>, &mut profile::Phases) -> Result<Output, String>,
) -> Result<Vec<Value>, String> {
    let inputs = work.inputs()?;
    let (batch, checksum) = inputs.prepare()?;
    let (oracle, costs) = oracle(engines, &batch, work.pairs)?;
    let limit = engines.score_limit();
    let mock = engines.is_mock();
    let mut sample = |variant, on, repeats| {
        engines.select_extension(variant)?;
        if engines.score_limit() != limit {
            return Err(format!("score limit changed for {variant:?}"));
        }
        profile::sample(engines, &batch, &oracle, repeats, on, |batch, phases| {
            profiled(variant, batch, phases)
        })
    };
    let mut fastest = u64::MAX;
    for variant in VARIANTS {
        for on in [false, true, true, false] {
            let (warm, _) = sample(variant, on, 1)?;
            if !warm.valid() {
                return Err(format!("{variant:?} warmup disagreement (profiling={on})"));
            }
            fastest = fastest.min(warm.elapsed_ns);
        }
    }
    let repeats = TARGET_NS.div_ceil(fastest).clamp(1, 4096) as usize;
    let mut records = vec![
        json!({"type":"workload","workload":work,"checksum":checksum,
        "mock":mock,"optimal_costs":costs,"score_limit":limit}),
    ];
    let mut latency = [[0.0; TRIALS]; VARIANTS.len()];
    let mut packing = latency;
    let mut compute = [[None; TRIALS]; VARIANTS.len()];
    let mut valid = true;
    let mut all_fallback = false;
    for trial in 0..TRIALS {
        let mut order = VARIANTS;
        order.rotate_left((trial / 2) % VARIANTS.len());
        if trial % 2 == 1 {
            order.reverse();
        }
        for (position, variant) in order.into_iter().enumerate() {
            let i = variant as usize;
            for slot in 0..2 {
                let on = (trial + slot) % 2 == 1;
                let (metrics, phases) = sample(variant, on, repeats)?;
                valid &= metrics.valid();
                all_fallback |= metrics.gpu_completed == 0;
                let ns = metrics.elapsed_ns as f64 / repeats as f64;
                if let Some(p) = &phases {
                    packing[i][trial] = p.packing_ns as f64 / repeats as f64;
                    compute[i][trial] = p.gpu_compute_ns.map(|t| t as f64 / repeats as f64);
                } else {
                    latency[i][trial] = ns;
                }
                let mut row = json!(metrics);
                row["type"] = json!("trial");
                row["workload"] = json!(work);
                row["checksum"] = json!(checksum);
                row["mock"] = json!(mock);
                row["trial"] = json!(trial);
                row["position"] = json!(2 * position + slot);
                row["extension"] = json!(variant);
                row["profiling"] = json!(on);
                row["latency_ns"] = json!(ns);
                row["transfers"] = json!(phases.as_ref().map(|p| &p.transfers));
                row["phases"] = json!(phases);
                records.push(row);
            }
        }
    }
    let eligible = parity_verified_release && !mock && valid && !all_fallback;
    let statistics = valid.then(|| {
        VARIANTS.map(|variant| {
            let i = variant as usize;
            let times = latency[i];
            let ratios = std::array::from_fn(|t| latency[Extension::Byte as usize][t] / times[t]);
            let outcome = if variant == Extension::Byte {
                "baseline"
            } else {
                paired_winner(&ratios, eligible, "control", "variant")
            };
            let device = compute[i]
                .iter()
                .all(Option::is_some)
                .then(|| spread(compute[i].map(Option::unwrap)));
            json!({"extension":variant, "latency_ns":spread(times),
            "pairs_per_second":spread(times.map(|t| work.pairs as f64 * 1e9 / t)),
            "packing_ns":spread(packing[i]), "gpu_compute_ns":device,
            "control_over_variant":ratios, "ratio":spread(ratios), "outcome":outcome})
        })
    });
    records.push(
        json!({"type":"summary","workload":work,"checksum":checksum,"mock":mock,
        "valid":valid,"eligible":eligible,"all_fallback":all_fallback,"statistics":statistics}),
    );
    Ok(records)
}
