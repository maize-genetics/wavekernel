//! Epic 6 P2. Retain positions for diagnostics without changing the P4 screen.
use super::super::super::HIT_CAP;
use super::*;
use crate::cpu::CpuError;

pub(crate) const WIDTH: usize = K;

#[derive(Default, Debug, Serialize)]
pub(crate) struct Chain {
    status: &'static str,
    sampled: [usize; 2],
    unique_hits: usize,
    repeat_hits: usize,
    lis: usize,
    span: [usize; 2],
    largest_gap: [usize; 2],
    max_jump: usize,
    jumps: usize,
    pub(crate) priority: usize,
    pub(crate) anchors: Vec<Anchor>,
}

pub(crate) fn scan(p: Pair<'_>, unique: bool) -> Result<Chain, CpuError> {
    let (q, c) = (p.query(), p.candidate());
    let mut out = Chain {
        status: "query_budget",
        sampled: [SEEDS + 1, 0],
        priority: q.len().abs_diff(c.len()),
        ..Chain::default()
    };
    // Index query first to reproduce P1's query-order LIS tie breaking.
    let Some(index) = Index::build(q, true) else {
        return Ok(out);
    };
    let keys = &index.keys;
    out.sampled[0] = keys.samples.len();
    let mut positions = vec![Vec::new(); keys.slots.len()];
    for (j, key) in selected(c, RATE) {
        out.sampled[1] += 1;
        if out.sampled[1] > SEEDS {
            out.status = "reference_budget";
            return Ok(out);
        }
        if let Some(&slot) = keys.slots.get(&key) {
            positions[slot].push(j);
        }
    }
    let counts = keys.counts.as_ref().unwrap();
    let rows = || {
        index
            .offsets
            .iter()
            .zip(&keys.samples)
            .map(|(&i, &slot)| (i, counts[slot] > 1, positions[slot].as_slice()))
    };
    for (_, repeated, js) in rows() {
        if repeated || js.len() > 1 {
            out.repeat_hits += js.len();
        } else {
            out.unique_hits += js.len();
        }
    }
    let eligible = out.unique_hits + if unique { 0 } else { out.repeat_hits };
    if eligible > HIT_CAP {
        out.status = "hit_budget";
        return Ok(out);
    }
    for (i, repeated, js) in rows() {
        if unique && (repeated || js.len() > 1) {
            continue;
        }
        for &j in js {
            if q[i..i + K] != c[j..j + K] {
                return Err(CpuError::InvalidPath {
                    id: p.id(),
                    reason: "false seed hit",
                });
            }
        }
    }
    let mut stats = Stats::default();
    let lis = longest(rows(), unique, &mut stats);
    assert_eq!(stats.capped, 0);
    out.lis = lis.len();
    let (mut a, mut b) = (0, 0);
    for (i, j) in lis {
        if i >= a && j >= b {
            out.anchors.push((i, j));
            (a, b) = (i + K, j + K);
        }
    }
    let Some(&(i, j)) = out.anchors.first() else {
        out.status = "weak";
        return Ok(out);
    };
    out.status = "chain";
    out.span = [a - i, b - j];
    out.priority = 0;
    (a, b) = (0, 0);
    for &(i, j) in out.anchors.iter().chain(&[(q.len(), c.len())]) {
        let (x, y) = (i - a, j - b);
        out.largest_gap[0] = out.largest_gap[0].max(x);
        out.largest_gap[1] = out.largest_gap[1].max(y);
        out.max_jump = out.max_jump.max(x.abs_diff(y));
        out.jumps += usize::from(x != y);
        // Work predictor only: total diagonal variation, including both ends.
        out.priority += x.abs_diff(y);
        (a, b) = (i + K, j + K);
    }
    Ok(out)
}

#[test]
fn budgets_and_disjoint_overlaps() {
    for n in [4095, 4096, 4097] {
        let a = vec![b'A'; n + K - 1];
        let one = &a[..K];
        for (q, c, reason) in [
            (&a[..], one, "query_budget"),
            (one, &a[..], "reference_budget"),
        ] {
            let p = Pair::new(0, q, c).unwrap();
            let chain = scan(p, false).unwrap();
            assert_eq!(chain.status, if n > SEEDS { reason } else { "chain" });
            assert_eq!(chain.anchors.len(), usize::from(n <= SEEDS));
            assert!(scan(p, true).unwrap().anchors.is_empty());
        }
    }
    for (n, m) in [(63, 65), (64, 64), (17, 241)] {
        let (q, c) = (vec![b'A'; n + K - 1], vec![b'A'; m + K - 1]);
        let p = Pair::new(9, &q, &c).unwrap();
        let chain = scan(p, false).unwrap();
        assert_eq!(chain.repeat_hits, n * m);
        assert_eq!(
            chain.status,
            if n * m > 4096 { "hit_budget" } else { "chain" }
        );
        assert_eq!(scan(p, true).unwrap().status, "weak");
        assert!(
            chain
                .anchors
                .windows(2)
                .all(|w| w[0].0 + K <= w[1].0 && w[0].1 + K <= w[1].1)
        );
    }
}
