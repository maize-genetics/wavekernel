//! WK20 and WK21 share frozen inputs, a ten-worker comparator and trial order.
use super::{
    Batch, Engines, Metal, Output, Pool, SEED, TRIALS, Workload, capacity,
    crossover::{Case, Cell},
    extension::Extension,
    oracle, profile, sample,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Control {
    pub cell: Cell,
    pub seed: u64,
}

fn historical(workload: Workload) -> Control {
    Control {
        cell: Cell {
            pairs: workload.pairs,
            case: Case::Control { workload },
        },
        seed: SEED,
    }
}

pub fn plan(variance: bool) -> Vec<Control> {
    // Keep the WK12 1 kb and WK19 round-zero 2 kb batches byte-for-byte.
    let mut controls: Vec<_> = profile::plan()
        .into_iter()
        .filter(|w| w.length == Some(1000) && (!variance || w.edit_percent == Some(5)))
        .map(historical)
        .collect();
    for (edit_bps, seed) in [(500, 0x1908), (100, 0x1909), (1300, 0x190a)] {
        if !variance || edit_bps == 500 {
            controls.push(Control {
                cell: Cell {
                    pairs: 8192,
                    case: Case::Grouped {
                        length: 2000,
                        edit_bps,
                    },
                },
                seed,
            });
        }
    }
    if variance {
        controls.push(historical(super::extension::plan()[0]));
    } else {
        for limit in capacity::LIMITS {
            controls.push(historical(capacity::controlled(limit as usize + 1, 2)));
        }
    }
    controls
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "engine", rename_all = "snake_case")]
pub enum Method {
    Pool,
    Metal { extension: Extension, limit: u32 },
    Profiled,
}

pub const BASELINE: Method = Method::Metal {
    extension: Extension::TwoBit,
    limit: capacity::CONTROL,
};

pub fn methods(variance: bool) -> Vec<Method> {
    if variance {
        return vec![Method::Pool, BASELINE, Method::Profiled];
    }
    let mut methods = vec![Method::Pool];
    for limit in capacity::LIMITS {
        for extension in [Extension::Byte, Extension::TwoBit] {
            methods.push(Method::Metal { extension, limit });
        }
    }
    methods
}

pub trait ControlEngines: Engines {
    fn select_pipeline(&mut self, extension: Extension, limit: u32) -> Result<(), String>;
}

/// All cells are large: one complete synchronous call per timed observation.
/// Profiled calls use a separate scorer and are never a decision arm.
pub fn measure(
    engines: &mut impl ControlEngines,
    control: Control,
    methods: &[Method],
    profiled: impl FnMut(&Batch<'_>, &mut profile::Phases) -> Result<Output, String>,
) -> Result<Vec<Value>, String> {
    let inputs = control.cell.inputs(control.seed)?;
    measure_inputs(
        engines,
        control,
        control.cell.pairs,
        inputs,
        methods,
        profiled,
    )
}

pub(super) fn measure_inputs(
    engines: &mut impl ControlEngines,
    control: impl Serialize,
    pairs: usize,
    inputs: super::workload::Inputs,
    methods: &[Method],
    mut profiled: impl FnMut(&Batch<'_>, &mut profile::Phases) -> Result<Output, String>,
) -> Result<Vec<Value>, String> {
    let (batch, checksum) = inputs.prepare()?;
    let (truth, costs) = oracle(engines, &batch, pairs)?;
    let mut records = vec![json!({
        "type":"workload", "control":control, "checksum":checksum,
        "mock":engines.is_mock(), "optimal_costs":costs
    })];
    let mut run = |method| {
        let (metrics, phases) = match method {
            Method::Pool => (sample(engines, Pool, &batch, &truth, 1), None),
            Method::Metal { extension, limit } => {
                engines.select_pipeline(extension, limit)?;
                if engines.score_limit() != limit {
                    return Err(format!("incorrect pipeline for {method:?}"));
                }
                (sample(engines, Metal, &batch, &truth, 1), None)
            }
            Method::Profiled => {
                engines.select_pipeline(Extension::TwoBit, capacity::CONTROL)?;
                profile::sample(engines, &batch, &truth, 1, true, &mut profiled)?
            }
        };
        if !metrics.valid() {
            return Err(format!("{method:?} failed: {}", json!(metrics)));
        }
        Ok((metrics, phases))
    };
    for &method in methods {
        run(method)?;
        run(method)?;
    }
    for trial in 0..TRIALS {
        let mut order = methods.to_vec();
        order.rotate_left((trial / 2) % methods.len());
        if trial % 2 == 1 {
            order.reverse();
        }
        for (position, method) in order.into_iter().enumerate() {
            let (metrics, phases) = run(method)?;
            records.push(json!({
                "type":"trial", "checksum":checksum, "trial":trial, "position":position,
                "method":method, "metrics":metrics, "phases":phases
            }));
        }
    }
    Ok(records)
}

/// Condition the same process with the ordinary 2 kb control. Validate every
/// call, but never include this conditioning interval in trial statistics.
pub fn sustain(engines: &mut impl ControlEngines) -> Result<Value, String> {
    let control = plan(true)[1];
    let inputs = control.cell.inputs(control.seed)?;
    let (batch, checksum) = inputs.prepare()?;
    let (truth, _) = oracle(engines, &batch, control.cell.pairs)?;
    engines.select_pipeline(Extension::TwoBit, capacity::CONTROL)?;
    let start = Instant::now();
    let mut calls = 0;
    while start.elapsed() < Duration::from_secs(60) {
        let m = sample(engines, Metal, &batch, &truth, 1);
        if !m.valid() || m.gpu_completed == 0 {
            return Err(format!("conditioning failed: {}", json!(m)));
        }
        calls += 1;
    }
    Ok(
        json!({"type":"conditioning","checksum":checksum,"calls":calls,
              "elapsed_ns":start.elapsed().as_nanos()}),
    )
}
