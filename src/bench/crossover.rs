//! WK15: bounded development screen and independent, frozen-pool replay.
use super::{
    Engines, Metal, Pool, Single, TARGET_NS, TRIALS, Workload, oracle, paired_winner, profile,
    sample, spread,
    workload::{Inputs, generate},
};
use serde::Serialize;
use serde_json::{Value, json};

pub const POOLS: [usize; 5] = [2, 4, 6, 8, 10];
pub const RECOVERY: usize = 4;
const DEVELOPMENT: u64 = 0x1501;
const CONFIRMATION: u64 = 0x1502;
const LENGTHS: [usize; 7] = [150, 500, 1000, 2000, 5000, 10000, 25000];
const RATES: [usize; 6] = [10, 100, 200, 500, 1000, 1500];
const SIZES: [usize; 7] = [1, 32, 256, 2048, 8192, 32768, 131072];

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "layout", rename_all = "snake_case")]
pub enum Case {
    Grouped { length: usize, edit_bps: usize },
    Mixed,
    FallbackHeavy,
    Control { workload: Workload },
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Cell {
    #[serde(flatten)]
    pub case: Case,
    pub pairs: usize,
}

pub fn plan() -> Vec<Cell> {
    let mut cells = vec![];
    for pairs in SIZES {
        for length in LENGTHS {
            for edit_bps in RATES {
                cells.push(Cell {
                    case: Case::Grouped { length, edit_bps },
                    pairs,
                });
            }
        }
        for case in [Case::Mixed, Case::FallbackHeavy] {
            cells.push(Cell { case, pairs });
        }
    }
    cells.extend(profile::plan().into_iter().map(|workload| Cell {
        pairs: workload.pairs,
        case: Case::Control { workload },
    }));
    cells
}

impl Cell {
    // One screen point per length/rate, plus predeclared batch-size ladders.
    // Nominal edits are a planning proxy, never a capacity classification.
    pub fn skip(self) -> Option<&'static str> {
        let n = self.pairs;
        if !SIZES.contains(&n) {
            return Some("unsupported batch size");
        }
        let selected = match self.case {
            Case::Control { workload } => {
                return if workload.pairs == n {
                    workload.unavailable()
                } else {
                    Some("control size mismatch")
                };
            }
            Case::Mixed | Case::FallbackHeavy if n == 1 => return Some("singleton cannot mix"),
            Case::Mixed => matches!(n, 32 | 256 | 2048 | 8192),
            Case::FallbackHeavy => matches!(n, 32 | 256 | 2048),
            Case::Grouped { length, edit_bps } => {
                if !LENGTHS.contains(&length) || !RATES.contains(&edit_bps) {
                    return Some("unsupported length or edit rate");
                }
                let screen = match length * edit_bps / 10000 {
                    0..=200 => 256,
                    201..=350 => 32,
                    _ => 1,
                };
                n == screen
                    || match (length, edit_bps) {
                        (150, 500) => true,
                        (1000, 500) => n <= 32768,
                        (1000, 100) => n <= 8192,
                        (500, 1500) | (1000, 1000) | (2000, 500) => matches!(n, 2048 | 8192),
                        (1000, 1500) | (2000, 1000) | (5000, 200) | (10000, 100) => n == 2048,
                        _ => false,
                    }
            }
        };
        (!selected).then_some("outside predeclared time/memory budget")
    }

    pub(super) fn inputs(self, seed: u64) -> Result<Inputs, String> {
        if let Case::Control { workload } = self.case {
            return workload.inputs();
        }
        Ok(Inputs(
            (0..self.pairs)
                .map(|row| {
                    let (length, rate) = match self.case {
                        Case::Grouped { length, edit_bps } => (length, edit_bps),
                        Case::Mixed => [(150, 100), (150, 500), (1000, 100), (1000, 500)][row % 4],
                        Case::FallbackHeavy if row % 4 != 0 => (2000, 1500),
                        Case::FallbackHeavy => (1000, 500),
                        Case::Control { .. } => unreachable!(),
                    };
                    // Non-overlapping fields: length, basis points, seed, row.
                    let state =
                        ((length as u64) << 48) | ((rate as u64) << 36) | (seed << 17) | row as u64;
                    generate(length, state, 100_000, rate as u64)
                })
                .collect(),
        ))
    }
}

pub fn manifest() -> Value {
    // Planning model, not a bound on RSS or a performance measurement.
    // Charge all engines the serial WFA2 proxy, including the two warmups.
    let mut estimated_ns = 0_u64;
    let mut peak_bytes = 0_u64;
    let cells: Vec<_> = plan()
        .into_iter()
        .map(|cell| {
            if cell.skip().is_none() {
                let (length, rate) = match cell.case {
                    Case::Grouped { length, edit_bps } => (length, edit_bps),
                    Case::Mixed => (1000, 500),
                    Case::FallbackHeavy => (2000, 1500),
                    Case::Control { workload } => {
                        (1000, usize::from(workload.edit_percent.unwrap_or(5)) * 100)
                    }
                };
                let edits = (length * rate).div_ceil(10000) as u64;
                let batch_ns = cell.pairs as u64 * (700 + length as u64 / 4 + 3 * edits * edits);
                let engines = if matches!(cell.case, Case::Control { .. }) {
                    7
                } else {
                    7 + 4
                };
                estimated_ns += engines * (TRIALS as u64 + 2) * batch_ns.max(TARGET_NS);
                peak_bytes = peak_bytes.max(cell.pairs as u64 * (6 * length as u64 + 512));
            }
            json!({"workload":cell,"skip":cell.skip()})
        })
        .collect();
    json!({"version":"wk15-v1","development_seed":DEVELOPMENT,"confirmation_seed":CONFIRMATION,
        "control_seed":super::SEED,"pools":POOLS,"recovery_workers":RECOVERY,
        "estimated_scoring_seconds":estimated_ns.div_ceil(1_000_000_000),
        "estimated_peak_batch_bytes":peak_bytes,"cells":cells})
}

pub trait PoolEngines: Engines {
    fn select_pool(&mut self, workers: usize) -> Result<(), String>;
}

pub struct Report {
    pub records: Vec<Value>,
    pub selected_pool: usize,
    pub valid: bool,
}

fn eligible(verified_release: bool, mock: bool, valid: bool, all_fallback: bool) -> bool {
    verified_release && !mock && valid && !all_fallback
}

#[test]
fn each_disqualifier_independently_blocks_wins() {
    let outcome = |verified, mock, valid, misses| {
        paired_winner(
            &[2.0; TRIALS],
            eligible(verified, mock, valid, misses),
            "cpu",
            "metal",
        )
    };
    assert_eq!(outcome(true, false, true, false), "metal");
    assert_eq!(outcome(false, false, true, false), "inconclusive");
    assert_eq!(outcome(true, true, true, false), "inconclusive");
    assert_eq!(outcome(true, false, false, false), "inconclusive");
    assert_eq!(outcome(true, false, true, true), "inconclusive");
}

/// `None` screens every pool. Replay always retains the inline and historical
/// comparators, even when the fastest development pool is neither of them.
pub fn measure(
    engines: &mut impl PoolEngines,
    cell: Cell,
    frozen: Option<usize>,
    verified_release: bool,
) -> Result<Report, String> {
    if let Some(reason) = cell.skip() {
        return Err(reason.into());
    }
    let mut settings = vec![(Single, 1)];
    let (phase, seed) = match (cell.case, frozen) {
        (Case::Control { .. }, Some(_)) => return Err("cannot reseed frozen controls".into()),
        (_, Some(pool)) if !POOLS.contains(&pool) => return Err("invalid frozen pool".into()),
        (_, Some(_)) => ("confirmation", CONFIRMATION),
        (Case::Control { .. }, None) => ("control", super::SEED),
        _ => ("development", DEVELOPMENT),
    };
    for workers in POOLS {
        if frozen.is_none() || workers == 4 || frozen == Some(workers) {
            settings.push((Pool, workers));
        }
    }
    settings.push((Metal, RECOVERY));
    let inputs = cell.inputs(seed)?;
    let (batch, checksum) = inputs.prepare()?;
    let (truth, costs) = oracle(engines, &batch, cell.pairs)?;
    let mock = engines.is_mock();
    let maize = matches!(cell.case, Case::Control { workload } if workload.source == super::Source::MaizeDevelopment);
    let mut records = vec![
        json!({"type":"workload","workload":cell,"phase":phase,"seed":(!maize).then_some(seed),
        "checksum":checksum,"optimal_costs":costs,"score_limit":engines.score_limit(),
        "mock":mock,"frozen_pool":frozen}),
    ];
    let mut repeats = Vec::new();
    for &(engine, workers) in &settings {
        if engine == Pool {
            engines.select_pool(workers)?;
        }
        let mut fastest = u64::MAX;
        for _ in 0..2 {
            let warm = sample(engines, engine, &batch, &truth, 1);
            if !warm.valid() {
                return Err(format!(
                    "{engine:?}/{workers} warmup failed: {}",
                    json!(warm)
                ));
            }
            fastest = fastest.min(warm.elapsed_ns);
        }
        repeats.push(TARGET_NS.div_ceil(fastest).clamp(1, 4096) as usize);
    }

    let mut times = vec![[0.0; TRIALS]; settings.len()];
    let mut valid = true;
    let mut all_fallback = false;
    let orders = (0..TRIALS).map(|trial| {
        let mut order: Vec<_> = (0..settings.len()).collect();
        order.rotate_left((trial / 2) % settings.len());
        if trial % 2 == 1 {
            order.reverse();
        }
        order
    });
    for (trial, order) in orders.enumerate() {
        for (position, i) in order.into_iter().enumerate() {
            let (engine, workers) = settings[i];
            if engine == Pool {
                engines.select_pool(workers)?;
            }
            let metrics = sample(engines, engine, &batch, &truth, repeats[i]);
            valid &= metrics.valid();
            all_fallback |= engine == Metal && metrics.valid() && metrics.gpu_completed == 0;
            let ns = metrics.elapsed_ns as f64 / metrics.repeats as f64;
            times[i][trial] = ns;
            let mut row = json!(metrics);
            row["type"] = json!("trial");
            row["phase"] = json!(phase);
            row["checksum"] = json!(checksum);
            row["mock"] = json!(mock);
            row["trial"] = json!(trial);
            row["position"] = json!(position);
            row["engine"] = json!(engine);
            row["cpu_workers"] = json!((engine != Metal).then_some(workers));
            row["recovery_workers"] = json!((engine == Metal).then_some(workers));
            row["latency_ns"] = json!(metrics.valid().then_some(ns));
            row["pairs_per_second"] = json!(metrics.valid().then(|| cell.pairs as f64 * 1e9 / ns));
            records.push(row);
        }
    }
    let eligible = eligible(verified_release, mock, valid, all_fallback);
    let metal = times.last().unwrap();
    let twice_median = |i: usize| {
        let mut sorted = times[i];
        sorted.sort_by(f64::total_cmp);
        sorted[4] + sorted[5]
    };
    let selected_pool = frozen.unwrap_or_else(|| {
        let best = (1..settings.len() - 1)
            .min_by(|&a, &b| twice_median(a).total_cmp(&twice_median(b)))
            .unwrap();
        settings[best].1
    });
    let summarize = |i: usize| {
        let (engine, workers) = settings[i];
        let mut stats = json!({"engine":engine,"workers":workers,"latency_ns":spread(times[i]),
            "pairs_per_second":spread(times[i].map(|ns| cell.pairs as f64 * 1e9 / ns))});
        if engine != Metal {
            let ratios = std::array::from_fn(|t| times[i][t] / metal[t]);
            stats["cpu_over_metal"] = json!(ratios);
            stats["ratio"] = spread(ratios);
            stats["outcome"] = json!(paired_winner(&ratios, eligible, "cpu", "metal"));
        }
        stats
    };
    let statistics = valid.then(|| (0..settings.len()).map(summarize).collect::<Vec<_>>());
    records.push(
        json!({"type":"summary","phase":phase,"checksum":checksum,"mock":mock,
        "valid":valid,"eligible":eligible,"all_fallback":all_fallback,
        "selected_pool":valid.then_some(selected_pool),"statistics":statistics}),
    );
    Ok(Report {
        records,
        selected_pool,
        valid,
    })
}
