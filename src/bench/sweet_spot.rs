//! Experiment 1: paired CPU and two-bit Metal timings, separate from WK15's frozen plan.
use super::{
    Engine, TARGET_NS, TRIALS,
    controls::ControlEngines,
    crossover::{Case, Cell, PoolEngines},
    extension::Extension,
    oracle, sample,
};
use serde_json::{Value, json};

pub const SEEDS: [u64; 2] = [0x3101, 0x3102];
pub const METHODS: [&str; 4] = ["cpu4", "cpu10", "gpu128", "gpu288"];

pub fn plan() -> Vec<Cell> {
    let mut cells = Vec::new();
    for pairs in [1_000, 10_000, 50_000, 100_000] {
        for length in [150, 500, 1000, 2000, 5000, 10000, 25000] {
            for edit_bps in [10, 50, 100, 200, 500, 1000, 1500] {
                cells.push(Cell {
                    pairs,
                    case: Case::Grouped { length, edit_bps },
                });
            }
        }
    }
    cells
}

/// Admission is independent of observed costs, timing and backend performance.
pub fn deferred(cell: Cell) -> Option<&'static str> {
    let Case::Grouped { length, edit_bps } = cell.case else {
        return Some("not grouped");
    };
    let edits = match cell.pairs {
        1_000 => 300,
        10_000 => 200,
        _ => 100,
    };
    if length * cell.pairs > 500_000_000 {
        Some("query base budget")
    } else if length * edit_bps > edits * 10_000 {
        Some("nominal edit budget")
    } else {
        None
    }
}

pub fn measure(
    engines: &mut (impl ControlEngines + PoolEngines),
    cell: Cell,
    seed: u64,
) -> Result<Value, String> {
    if !matches!(cell.case, Case::Grouped { .. }) || !SEEDS.contains(&seed) {
        return Err("unexpected workload or seed".into());
    }
    let inputs = cell.inputs(seed)?;
    let (batch, checksum) = inputs.prepare()?;
    let (truth, costs) = oracle(engines, &batch, cell.pairs)?;
    let mut run = |i, repeats| {
        let engine = match i {
            0 | 1 => {
                engines.select_pool(if i == 0 { 4 } else { 10 })?;
                Engine::Pool
            }
            _ => {
                let limit = if i == 2 { 128 } else { 288 };
                engines.select_pipeline(Extension::TwoBit, limit)?;
                if engines.score_limit() != limit {
                    return Err("wrong GPU limit".to_string());
                }
                Engine::Metal
            }
        };
        let m = sample(engines, engine, &batch, &truth, repeats);
        if !m.valid() {
            return Err(format!("{}: {}", METHODS[i], json!(m)));
        }
        Ok(m)
    };
    let mut repeats = [1; 4];
    for (i, count) in repeats.iter_mut().enumerate() {
        let best = run(i, 1)?.elapsed_ns.min(run(i, 1)?.elapsed_ns);
        *count = TARGET_NS.div_ceil(best).clamp(1, 4096) as usize;
    }
    let mut trials = Vec::new();
    for trial in 0..TRIALS {
        let mut order = [0, 1, 2, 3];
        order.rotate_left((trial / 2) % 4);
        if trial % 2 == 1 {
            order.reverse();
        }
        for i in order {
            trials.push(
                json!({"trial": trial, "method": METHODS[i], "metrics": run(i, repeats[i])?}),
            );
        }
    }
    Ok(
        json!({"type":"cell", "cell":cell, "seed":seed, "checksum":checksum,
        "mock":engines.is_mock(), "trials":trials,
        "over_128":costs.iter().filter(|&&s| s>128).count(),
        "over_288":costs.iter().filter(|&&s| s>288).count()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frozen_grid() {
        let grid = plan();
        assert_eq!(grid.len(), 196);
        let counts: Vec<_> = grid
            .chunks(49)
            .map(|g| g.iter().filter(|&&c| deferred(c).is_none()).count())
            .collect();
        assert_eq!(counts, [40, 37, 32, 29]);
    }
}
