//! Development-only path worker for `tools/wk_paths.py`.
use super::*;
use std::fmt::Write as _;
use wavekernel::cpu::{Alignment, CpuAligner};

// The zero-edit condition is already in the pilot.
const EDGES: [usize; 12] = [1, 2, 3, 4, 5, 10, 16, 32, 64, 287, 288, 289];

fn record(path: &Alignment, pair: Pair<'_>, cost: u32) -> Result<serde_json::Value> {
    if (path.id, path.cost, path.query_end, path.candidate_end)
        != (pair.id(), cost, pair.query().len(), pair.candidate().len())
    {
        return Err(format!("path disagreement on pair {}", pair.id()).into());
    }
    let mut cigar = String::new();
    for run in &path.runs {
        write!(cigar, "{run}")?;
    }
    Ok(json!({
        "query_end": path.query_end, "candidate_end": path.candidate_end,
        "rescored": path.rescored, "runs": path.runs.len(), "bytes": cigar.len(),
        "cigar": cigar,
    }))
}

pub(super) fn run(case: usize) -> Result<()> {
    let edits = if case < CASES.len() {
        CASES[case]
    } else {
        (
            *EDGES.get(case - CASES.len()).ok_or("unknown path case")?,
            0,
            0,
        )
    };
    let start = Instant::now();
    let mut scores = CpuScorer::new(1)?;
    let score_setup = start.elapsed();
    let start = Instant::now();
    let mut paths = CpuAligner::new()?;
    let path_setup = start.elapsed();
    println!(
        "{}",
        json!({
            "case": case, "edits": edits, "workers": 1, "seed": SEED, "unit": "ns",
            "profile": env!("WK_PROFILE"), "wfa2": env!("WK_WFA2"), "rustc": env!("WK_RUSTC"),
            "score_setup": score_setup.as_nanos(), "path_setup": path_setup.as_nanos(),
        })
    );
    for trial in 0..=5 {
        let input = if case < CASES.len() {
            pilot(case, trial)
        } else {
            generate((case * 6 + trial) as u32, SEED + trial as u64, edits)
        };
        let mut hash = Checksum::default();
        tsv(std::slice::from_ref(&input), &mut hash)?;
        let pair = Pair::new(input.id, &input.query, &input.candidate)?;
        let swapped = Pair::new(input.id, &input.candidate, &input.query)?;
        let batch = Batch::new(vec![pair])?;
        let start = Instant::now();
        let control = scores.score(&batch)?;
        let score = start.elapsed();
        let Score::Complete(cost) = control[0].score else {
            return Err("incomplete control".into());
        };
        let start = Instant::now();
        let path = paths.align(&pair)?;
        let owned = start.elapsed();
        // Neither the diagnostic repeat nor the swapped check is in `owned`.
        // Retain the first result through both native reuses before exporting.
        let (profiled, stages) = paths.align_profiled(&pair)?;
        let reverse = paths.align(&swapped)?;
        println!(
            "{}",
            json!({
                "trial": trial, "id": control[0].id, "cost": cost,
                "status": "complete", "input_sha256": hex(&hash.0.finalize()),
                "score": score.as_nanos(), "owned": owned.as_nanos(),
                "traceback": stages.traceback.as_nanos(), "encode": stages.encode.as_nanos(),
                "validate": stages.validate.as_nanos(),
                "forward": record(&path, pair, cost)?,
                "profiled": record(&profiled, pair, cost)?,
                "swapped": record(&reverse, swapped, cost)?,
            })
        );
    }
    Ok(())
}
