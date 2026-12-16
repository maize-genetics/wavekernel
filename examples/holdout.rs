//! Explicit WK08 evaluation, never run by a benchmark or the default demo.
#[path = "../tests/common/orientation.rs"]
mod orientation;

use orientation::reverse_complement;
use serde_json::{Value, json};
use std::{cmp::Ordering, error::Error, process::ExitCode};
use wavekernel::{Batch, Pair, Score, cpu::CpuScorer, fallback::ExactScorer, panel::Panel};

const LIMIT: u32 = 288;

#[derive(Default)]
struct Counts {
    wins: usize,
    ties: usize,
    losses: usize,
    fallback: usize,
}

impl Counts {
    fn add(&mut self, margin: i64, fallback: usize) {
        match margin.cmp(&0) {
            Ordering::Greater => self.wins += 1,
            Ordering::Equal => self.ties += 1,
            Ordering::Less => self.losses += 1,
        }
        self.fallback += fallback;
    }

    fn decision(&self) -> &'static str {
        if self.wins + self.ties + self.losses != 20 {
            "inconclusive"
        } else if self.wins >= 18 {
            "pass"
        } else {
            "fail"
        }
    }
}

fn evaluate() -> Result<Vec<Value>, Box<dyn Error>> {
    if !std::env::args_os().skip(1).eq(["--parity-verified"]) || env!("WK_PROFILE") != "release" {
        return Err("run in release with --parity-verified only after WK06 parity passes".into());
    }
    let mut exact = ExactScorer::new(4)?;
    if exact.score_limit() != LIMIT {
        return Err("not the frozen WK06 score limit".into());
    }
    let mut oracle = CpuScorer::new(1)?;
    let primary = Panel::primary()?;
    let challenges = Panel::challenges()?;
    let mut rows = primary.comparisons("holdout")?;
    for split in ["development", "holdout"] {
        rows.extend(challenges.comparisons(split)?);
    }

    // Keep the original and both-strands-reversed control adjacent. Only
    // the two forward costs per comparison enter margins and fallback counts.
    let mut inputs = vec![];
    for (r, d) in &rows {
        for candidate in [r.candidate, d.candidate] {
            inputs.push((r.query.to_vec(), candidate.to_vec()));
            inputs.push((reverse_complement(r.query), reverse_complement(candidate)));
        }
    }
    let pairs = inputs
        .iter()
        .enumerate()
        .map(|(i, (q, c))| Pair::new(i as u32, q, c))
        .collect::<Result<Vec<_>, _>>()?;
    let batch = Batch::new(pairs)?;
    let truth = oracle.score(&batch)?;
    let scored = exact.score(&batch)?;
    let mut costs = Vec::new();
    for (i, expected) in truth.iter().enumerate() {
        let Score::Complete(cost) = expected.score else {
            return Err("unresolved WFA2 cost".into());
        };
        let bounded = if cost > LIMIT {
            Score::OverLimit
        } else {
            expected.score
        };
        let raw = scored.raw_gpu[i];
        if raw.id != expected.id || raw.score != bounded || scored.results[i] != *expected {
            return Err(format!("raw or merged parity failure at pair {i}").into());
        }
        if i % 2 == 1 && costs[i - 1] != cost {
            return Err(format!("orientation mismatch at pair {i}").into());
        }
        costs.push(cost);
    }
    let mut report = vec![json!({
        "type":"parity", "adapter":exact.adapter_info().name, "score_limit":LIMIT,
        "including_reverse_complements":costs.len(), "gpu_completed":scored.gpu_completed,
        "fallback":scored.fallback_count, "raw_disagreements":0, "disagreements":0
    })];
    let mut groups = std::collections::BTreeMap::new();
    for (i, (r, d)) in rows.iter().enumerate() {
        let same = costs[4 * i];
        let decoy = costs[4 * i + 2];
        let margin = i64::from(decoy) - i64::from(same);
        let fallback = [same, decoy].map(|c| c > LIMIT);
        let primary = r.class == "primary";
        let key = (r.class, r.split, primary.then_some((r.founder, r.length)));
        let counts = groups.entry(key).or_insert_with(Counts::default);
        counts.add(margin, fallback.into_iter().filter(|&v| v).count());
        report.push(json!({
            "type":"comparison", "class":r.class, "split":r.split, "founder":r.founder,
            "length":r.length, "locus":r.locus, "decoy_locus":d.locus,
            "same":same, "decoy":decoy, "margin":margin,
            "same_fallback":fallback[0], "decoy_fallback":fallback[1]
        }));
    }
    let mut passed = true;
    let mut cells = 0;
    for ((class, split, cell), counts) in groups {
        let decision = if cell.is_some() {
            cells += 1;
            let verdict = counts.decision();
            if verdict == "inconclusive" {
                return Err("incomplete primary cell".into());
            }
            passed &= verdict == "pass";
            verdict
        } else {
            "descriptive"
        };
        report.push(json!({
            "type":"summary", "class":class, "split":split, "cell":cell,
            "wins":counts.wins, "ties":counts.ties, "losses":counts.losses,
            "fallback":counts.fallback, "decision":decision
        }));
    }
    if cells != 4 {
        return Err("missing primary cell".into());
    }
    report.push(
        json!({"type":"decision", "primary":if passed {"pass"} else {"fail"},
        "unavailable":["similar_duplicated_loci"]}),
    );
    Ok(report)
}

fn main() -> ExitCode {
    match evaluate() {
        Ok(report) => {
            for row in report {
                println!("{row}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Inconclusive: {error}");
            ExitCode::FAILURE
        }
    }
}

#[test]
fn incomplete_cells_and_ties_cannot_be_promoted() {
    let mut counts = Counts::default();
    for _ in 0..18 {
        counts.add(1, 0);
    }
    assert_eq!(counts.decision(), "inconclusive");
    counts.add(0, 1);
    counts.add(-1, 2);
    assert_eq!(counts.decision(), "pass");
    assert_eq!((counts.ties, counts.losses, counts.fallback), (1, 1, 3));
    counts.wins -= 1;
    counts.add(0, 0);
    assert_eq!(counts.decision(), "fail");
}
