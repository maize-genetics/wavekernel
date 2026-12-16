//! WK11: compare fixed storage budgets on identical batches at each bound.
use super::{Engines, Source, Workload, sweep};
use serde::Serialize;
use serde_json::Value;

pub const CONTROL: u32 = 288;
pub const LIMITS: [u32; 4] = [32, 64, 128, CONTROL];

pub trait CapacityEngines: Engines {
    fn select_limit(&mut self, limit: u32) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Mix {
    high_cost: usize,
    every: usize,
}

impl Mix {
    pub(super) fn cost(self, row: usize) -> usize {
        if row.is_multiple_of(self.every) {
            self.high_cost
        } else {
            16
        }
    }
}

pub fn plan() -> Vec<Workload> {
    let mut workloads: Vec<_> = super::plan(Source::Synthetic, true)
        .into_iter()
        .filter(|w| w.pairs == 8192 && w.length == Some(1000))
        .collect();
    let mut add = |high_cost, every| {
        workloads.push(Workload {
            source: Source::Synthetic,
            layout: "controlled",
            length: Some(1000),
            edit_percent: None,
            pairs: 2048,
            mix: Some(Mix { high_cost, every }),
        })
    };
    add(16, 1);
    for limit in LIMITS {
        for every in [64, 2, 1] {
            add(limit as usize + 1, every);
        }
    }
    workloads
}

pub fn measure(
    engines: &mut impl CapacityEngines,
    work: Workload,
    limits: &[u32],
    parity_verified_release: bool,
) -> Result<Vec<Value>, String> {
    sweep::measure(
        engines,
        work,
        limits,
        sweep::Axis::Capacity,
        parity_verified_release,
        |engines, limit| {
            engines.select_limit(limit)?;
            if engines.score_limit() != limit {
                return Err(format!("wrong pipeline for S={limit}"));
            }
            Ok(())
        },
    )
}
