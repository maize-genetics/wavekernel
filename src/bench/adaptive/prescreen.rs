//! Pair-local evidence, never a substitute for an exact affine score.
use super::{Inputs, Scores};
use crate::{Batch, Pair, Score, digest};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, time::Instant};

pub(super) mod reuse;
pub(super) mod sparse;

pub(super) const CELLS: &[&str] = &[
    "gap_50_287",
    "gap_288_999",
    "gap_1000_3999",
    "gap_4000_6000",
    "gap_6001_10000",
    "complex",
    "repeat",
    "ordinary",
    "mixed",
];
const SUMMARY: &str = include_str!("../../../testdata/golden/maize-gaps/panel/summary.json");
const LOCK: &str = "6c1c43113faf6492999793bf5e362aede8f4cac38b124b6c40bc5ccb566f1d90";

pub(super) fn inputs(evaluation: bool, cell: &str) -> Result<Inputs, String> {
    if !CELLS.contains(&cell) || digest(Sha256::new_with_prefix(SUMMARY)) != LOCK {
        return Err("unknown maize cell or changed pre-score lock".into());
    }
    let split = if evaluation {
        "evaluation"
    } else {
        "development"
    };
    let summary: serde_json::Value = serde_json::from_str(SUMMARY).map_err(|e| e.to_string())?;
    let path = format!("data/maize-gaps/{split}-{cell}.tsv");
    locked_inputs(&path, &summary["splits"][split][cell])
}

pub(super) fn confirmation_inputs(cell: &str) -> Result<Inputs, String> {
    const PANEL: &str = include_str!("../../../testdata/golden/wk29-gaps/panel/summary.json");
    const SHA: &str = "e5e7e0779f1adb65a1b5ff6d8952d526db1542c157cf5d8d3a45d848a6965d10";
    if !super::EXCESS_CONFIRMATION.contains(&cell) || digest(Sha256::new_with_prefix(PANEL)) != SHA
    {
        return Err("unknown or changed WK29 panel".into());
    }
    let summary: Value = serde_json::from_str(PANEL).map_err(|e| e.to_string())?;
    locked_inputs(
        &format!("data/wk29-gaps/{cell}.tsv"),
        &summary["cells"][cell],
    )
}

pub(super) fn locked_inputs(path: &str, info: &Value) -> Result<Inputs, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("{path}: {e}; see the panel protocol in testdata/golden"))?;
    if info["sha256"] != digest(Sha256::new_with_prefix(text.as_bytes())) {
        return Err(format!("changed prescreen input: {path}"));
    }
    let mut rows = Vec::new();
    for (id, line) in text.lines().skip(1).enumerate() {
        let mut fields = line.split('\t');
        match (fields.next(), fields.next(), fields.next(), fields.next()) {
            (Some(i), Some(q), Some(c), None) if i.parse() == Ok(id) => {
                rows.push((q.as_bytes().to_vec(), c.as_bytes().to_vec()));
            }
            _ => return Err(format!("invalid {path} row {id}")),
        }
    }
    if info["n"] != rows.len() {
        return Err(format!("wrong pair count: {path}"));
    }
    Ok(Inputs(rows))
}

const K: usize = 21;
const STEP: usize = 16;
const HIT_CAP: usize = 4096;
type Anchor = (usize, usize);

// The two middle bits of validated ASCII A,C,T,G are distinct. Forward
// 42-bit keys are collision free; count even the unsampled occurrences.
fn words(bases: &[u8]) -> impl Iterator<Item = u64> + '_ {
    let mut word = 0u64;
    bases
        .iter()
        .map(move |b| {
            word = ((word << 2) | u64::from((b >> 1) & 3)) & ((1 << (2 * K)) - 1);
            word
        })
        .skip(K - 1)
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub(super) struct Stats {
    screened: usize,
    query_bases: usize,
    covered_bases: usize,
    masked_seeds: usize,
    capped: usize,
    weak: usize,
    shifted: usize,
    low_coverage: usize,
}

#[derive(Default)]
struct Occurrences {
    query: usize,
    candidate: Vec<usize>,
}

fn chain(pair: &Pair<'_>, unique: bool, stats: &mut Stats) -> Vec<Anchor> {
    let q = pair.query();
    let mut index: HashMap<u64, Occurrences> = HashMap::with_capacity(q.len() / STEP + 1);
    for key in words(q).step_by(STEP) {
        index.entry(key).or_default();
    }
    if unique {
        for key in words(q) {
            if let Some(o) = index.get_mut(&key) {
                o.query += 1;
            }
        }
    }
    for (j, key) in words(pair.candidate()).enumerate() {
        if let Some(o) = index.get_mut(&key)
            && (!unique || o.candidate.len() < 2)
        {
            o.candidate.push(j);
        }
    }
    let rows = words(q).enumerate().step_by(STEP).map(|(i, key)| {
        let o = &index[&key];
        (i, o.query > 1, o.candidate.as_slice())
    });
    longest(rows, unique, stats)
}

// For equal q, visit c in descending order: a strictly increasing chain
// can then never use two matches for a single query position.
fn longest<'a>(
    rows: impl Iterator<Item = (usize, bool, &'a [usize])>,
    unique: bool,
    stats: &mut Stats,
) -> Vec<Anchor> {
    let mut hits: Vec<Anchor> = Vec::new();
    let mut tails: Vec<usize> = Vec::new();
    let mut prev = Vec::new();
    for (i, repeated, matches) in rows {
        if unique && (repeated || matches.len() > 1) {
            stats.masked_seeds += 1;
            continue;
        }
        if matches.len() > HIT_CAP - hits.len() {
            stats.capped += 1;
            return vec![];
        }
        for &j in matches.iter().rev() {
            let p = tails.partition_point(|&t| hits[t].1 < j);
            prev.push(p.checked_sub(1).map(|k| tails[k]));
            if p == tails.len() {
                tails.push(hits.len());
            } else {
                tails[p] = hits.len();
            }
            hits.push((i, j));
        }
    }
    let mut out = Vec::with_capacity(tails.len());
    let mut at = tails.last().copied();
    while let Some(t) = at {
        out.push(hits[t]);
        at = prev[t];
    }
    out.reverse();
    out
}

fn diagonal((i, j): Anchor) -> isize {
    j as isize - i as isize
}

// Two flanking runs of three anchors, each on a stable diagonal.
fn supported(run: &[Anchor]) -> bool {
    run[2].0 - run[0].0 <= 256
        && run
            .iter()
            .all(|&a| diagonal(a).abs_diff(diagonal(run[1])) <= 8)
}

fn jump(anchors: &[Anchor]) -> Option<(Anchor, Anchor)> {
    anchors
        .windows(6)
        .filter(|w| supported(&w[..3]) && supported(&w[3..]))
        .map(|w| (w[2], w[3]))
        .max_by_key(|&(a, b)| diagonal(a).abs_diff(diagonal(b)))
}

/// The d+1 lower bound is attained iff one gap leaves only matches.
/// Use the longest prefix, then compare only the unconsumed suffix.
pub fn certified_gap(pair: &Pair<'_>) -> Option<u32> {
    let (mut a, mut b) = (pair.query(), pair.candidate());
    if a.len() > b.len() {
        std::mem::swap(&mut a, &mut b);
    }
    let d = b.len() - a.len();
    if d == 0 {
        return None;
    }
    let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if a[i..] == b[i + d..] {
        u32::try_from(d + 1).ok()
    } else {
        None
    }
}

// Diagnostic only. Fix the largest supported jump after extending the
// last left seed. Keep all other bytes, even outside the anchor chain.
fn proposed_gap(pair: &Pair<'_>) -> Option<(usize, usize, usize, usize)> {
    let anchors = chain(pair, true, &mut Stats::default());
    let ((x, y), (u, v)) = jump(&anchors)?;
    let (mut i, mut j) = (x + K, y + K);
    let (dq, dc) = (u.checked_sub(i)?, v.checked_sub(j)?);
    if dq.abs_diff(dc) < 50 {
        return None;
    }
    while i < u && j < v && pair.query()[i] == pair.candidate()[j] {
        i += 1;
        j += 1;
    }
    Some((i, j, dq.saturating_sub(dc), dc.saturating_sub(dq)))
}

/// Only emits measurements. No access to the result assembly path.
pub(super) fn diagnostic(
    batch: &Batch<'_>,
    costs: &[u32],
    mut score: impl FnMut(&Batch<'_>) -> Scores,
) -> Result<Value, String> {
    let start = Instant::now();
    let mut proposals = Vec::new();
    let mut flanks = Vec::new();
    for (index, pair) in batch.pairs.iter().enumerate() {
        if let Some((i, j, qgap, cgap)) = proposed_gap(pair) {
            proposals.push((index, i, j, qgap, cgap));
            for (q, c) in [
                (&pair.query()[..i], &pair.candidate()[..j]),
                (&pair.query()[i + qgap..], &pair.candidate()[j + cgap..]),
            ] {
                flanks.push(Pair::new(flanks.len() as u32, q, c).map_err(|e| e.to_string())?);
            }
        }
    }
    let flanks = Batch::new(flanks).map_err(|e| e.to_string())?;
    let results = score(&flanks)?;
    if results.len() != 2 * proposals.len() {
        return Err("missing diagnostic flank scores".into());
    }
    let mut bounds = Vec::new();
    for (n, &(index, i, j, qgap, cgap)) in proposals.iter().enumerate() {
        let mut bound = (qgap + cgap + 1) as u32;
        for (offset, r) in results[2 * n..2 * n + 2].iter().enumerate() {
            match r.score {
                Score::Complete(c) if r.id as usize == 2 * n + offset => bound += c,
                _ => return Err("unordered or incomplete diagnostic flanks".into()),
            }
        }
        bounds.push((index, i, j, qgap, cgap, bound));
    }
    let elapsed_ns = start.elapsed().as_nanos();
    let mut excess = 0u64;
    let mut disagreements = 0;
    for &(index, _, _, _, _, bound) in &bounds {
        let delta = bound
            .checked_sub(costs[index])
            .ok_or("gap estimate below optimum")?;
        excess += u64::from(delta);
        disagreements += usize::from(delta != 0);
    }
    Ok(json!({"type":"collapse_diagnostic","elapsed_ns":elapsed_ns,
              "bounds":bounds,"excess":excess,"disagreements":disagreements}))
}

pub(super) fn route_cpu(pair: &Pair<'_>, unique: bool, stats: &mut Stats) -> bool {
    let anchors = chain(pair, unique, stats);
    decide(pair.query().len(), &anchors, stats)
}

fn decide(n: usize, anchors: &[Anchor], stats: &mut Stats) -> bool {
    stats.screened += 1;
    stats.query_bases += n;
    let covered = anchors.first().map_or(0, |_| K)
        + anchors
            .windows(2)
            .map(|w| K.min(w[1].0 - w[0].0))
            .sum::<usize>();
    stats.covered_bases += covered;
    let Some((a, b)) = jump(anchors) else {
        stats.weak += 1;
        return false;
    };
    if diagonal(a).abs_diff(diagonal(b)) >= 144 {
        stats.shifted += 1;
        return true;
    }
    // Sparse chains are only informative if supported at both ends.
    if 5 * covered < 2 * n {
        let left = &anchors[..3];
        let right = &anchors[anchors.len() - 3..];
        if supported(left) && supported(right) && left[2].0 <= n / 4 && right[0].0 >= 3 * n / 4 {
            stats.low_coverage += 1;
            return true;
        }
        stats.weak += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::workload::generate;

    #[test]
    fn proposed_gap_keeps_the_full_flanks_and_is_not_a_certificate() {
        let q = generate(1000, 91, 100, 1).0;
        let mut c = q.clone();
        c.splice(400..400, [b'T'; 5000]);
        for (a, b) in [(&q, &c), (&c, &q)] {
            let pair = Pair::new(17, a, b).unwrap();
            assert_eq!(certified_gap(&pair), Some(5001));
            let (i, j, dq, dc) = proposed_gap(&pair).unwrap();
            assert_eq!(dq + dc, 5000);
            assert_eq!(a[..i], b[..j]);
            assert_eq!(a[i + dq..], b[j + dc..]);
        }
        c[0] = if c[0] == b'A' { b'C' } else { b'A' };
        let pair = Pair::new(19, &q, &c).unwrap();
        assert!(proposed_gap(&pair).is_some());
        assert_eq!(certified_gap(&pair), None);
    }

    #[test]
    fn repeats_and_cap_fall_back_without_enumerating_a_cartesian_product() {
        let q = [b'A'; 2000];
        let pair = Pair::new(1, &q, &q).unwrap();
        let mut stats = Stats::default();
        assert!(!route_cpu(&pair, false, &mut stats));
        assert_eq!(stats.capped, 1);
        assert!(!route_cpu(&pair, true, &mut stats));
        assert_eq!(stats.weak, 2);
        assert_eq!(stats.masked_seeds, (q.len() - K) / STEP + 1);
        // The second query copy starts off the sampling grid.
        let mut repeated = vec![b'A'; K];
        repeated.push(b'C');
        repeated.extend_from_slice(&[b'A'; K]);
        let p = Pair::new(8, &repeated, &q[..K]).unwrap();
        assert!(chain(&p, true, &mut stats).is_empty());
        assert_eq!(chain(&p, false, &mut stats), [(0, 0)]);
    }

    #[test]
    fn detects_opposing_changes_in_equal_length_pairs_in_both_orders() {
        let q = generate(2000, 113, 100, 1).0;
        let mut c = q.clone();
        c.drain(1200..1500);
        c.splice(400..400, [b'C'; 300]);
        for (x, y) in [(&q, &c), (&c, &q)] {
            for unique in [true, false] {
                let mut stats = Stats::default();
                assert!(route_cpu(&Pair::new(42, x, y).unwrap(), unique, &mut stats));
                assert_eq!(stats.shifted, 1);
                assert!(stats.covered_bases <= stats.query_bases);
            }
        }
    }

    #[test]
    #[ignore = "requires regenerated maize-gaps development data"]
    fn development_coverage() {
        for &cell in CELLS {
            let inputs = inputs(false, cell).unwrap();
            let (batch, _) = inputs.prepare().unwrap();
            for unique in [false, true] {
                let mut stats = Stats::default();
                for pair in &batch.pairs {
                    if !crate::GLOBAL.exceeds_limit(pair, crate::bench::capacity::CONTROL) {
                        route_cpu(pair, unique, &mut stats);
                    }
                }
                println!(
                    "{cell} unique={unique} {}",
                    serde_json::to_string(&stats).unwrap()
                );
            }
        }
    }
}
