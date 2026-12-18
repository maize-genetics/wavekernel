//! P4A: one workgroup per pair. Compare each active (I,D,M) with the
//! production sweep before allowing the next tile to consume its carry.
use super::*;
use crate::{bench::adaptive::Work, reference};

const LANES: usize = 256;
const CAP: usize = 640;

// One barrier between snapshots. Inactive lanes supply the identity, so the
// last lane always has the carry, even when only lane zero was active.
fn scan<const N: usize>(mut lanes: [i32; N], carry: i32) -> [i32; N] {
    lanes[0] = lanes[0].max(carry);
    let mut stride = 1;
    while stride < N {
        let old = lanes;
        for lane in stride..N {
            lanes[lane] = old[lane].max(old[lane - stride]);
        }
        stride *= 2;
    }
    lanes
}

// score.wgsl tracks query x and x-y. Convert from oriented i and j-i
// without ever interpreting a paid step beyond an end as a free match.
fn extend(q: &[u8], c: &[u8], i: i32, k: i32) -> i32 {
    if i < 0 {
        return -1;
    }
    let swapped = q.len() > c.len();
    let (mut x, diagonal) = if swapped { (i + k, k) } else { (i, -k) };
    while (x as usize) < q.len() && c.get((x - diagonal) as usize) == Some(&q[x as usize]) {
        x += 1;
    }
    if swapped { x - diagonal } else { x }
}

#[derive(Default, Debug, PartialEq)]
struct WorkCount {
    cells: usize,
    tiles: usize,
}

#[cfg(feature = "gpu")]
pub(crate) fn check_long(pair: &Pair<'_>, cost: u32) -> [usize; 2] {
    let (q, c) = (pair.query(), pair.candidate());
    let (result, work) = verify::<LANES>(q, c, CAP);
    assert_eq!(
        result,
        (cost as usize <= q.len().abs_diff(c.len()) + CAP).then_some(cost)
    );
    [work.cells, work.tiles]
}

fn verify<const N: usize>(q: &[u8], c: &[u8], cap: usize) -> (Option<u32>, WorkCount) {
    let m = q.len().min(c.len());
    let d = q.len().abs_diff(c.len());
    let bound = cap.min(m + usize::from(d > 0));
    let origin = bound / 2 + 1;
    let goal = origin + d;
    let last = goal + bound / 2;
    let mut matches = vec![vec![-1; last + 2]; 4];
    let mut deletes = vec![vec![-1; last + 2]; 3];
    let prefix = extend(q, c, 0, 0);
    matches[0][origin] = prefix;
    let mut counts = WorkCount::default();
    let mut result = None;
    if prefix == m as i32 {
        let e = usize::from(d > 0);
        result = (cap >= e).then_some((d + e) as u32);
    }
    let mut ins = [-1; N];
    let scalar = sweep(q, c, cap, |e, x, si, sd, sm| {
        let first = origin - e / 2;
        let lane = (x - first) % N;
        if lane == 0 {
            let carry = if x == first { -1 } else { ins[N - 1] };
            let len = N.min(last + 1 - x);
            let mut seeds = [-1; N];
            seeds[..len].copy_from_slice(&matches[(e - 1) % 4][x - 1..x - 1 + len]);
            ins = scan(seeds, carry);
            counts.tiles += 1;
            counts.cells += len;
            // No lane reads a row written on this layer, even across tiles.
            for (offset, &insertion) in ins[..len].iter().enumerate() {
                let col = x + offset;
                let open = matches[(e + 1) % 4][col + 1];
                let deletion = advance(open.max(deletes[(e + 1) % 3][col + 1]));
                deletes[e % 3][col] = deletion;
                let sub = advance(matches[(e - 1) % 4][col]);
                let start = sub.max(insertion).max(deletion);
                matches[e % 4][col] = extend(q, c, start, col as i32 - origin as i32);
            }
        }
        let closed = matches[e % 4][x];
        assert_eq!(
            (ins[lane], deletes[e % 3][x], closed),
            (si, sd, sm),
            "e={e} x={x}"
        );
        if x == goal && closed >= m as i32 {
            assert!(result.replace((d + e) as u32).is_none());
        }
    });
    assert_eq!(result, scalar);
    (result, counts)
}

#[test]
fn short_layers_and_inclusive_caps() {
    let words: Vec<Vec<_>> = (1..128u32)
        .map(|v| {
            (0..v.ilog2())
                .map(|i| b"AC"[((v >> i) & 1) as usize])
                .collect()
        })
        .collect();
    for q in &words {
        for c in &words {
            let cost = reference::cost(q, c);
            let e = cost as usize - q.len().abs_diff(c.len());
            for cap in 0..=e + 1 {
                // Tiny groups force cross-tile carries even on short words.
                assert_eq!(verify::<2>(q, c, cap).0, (e <= cap).then_some(cost));
            }
        }
    }
}

#[test]
fn tile_edges_and_terminal_gaps() {
    assert_eq!(scan([-1, -1, 0, -1], -1), [-1, -1, 0, 0]);
    assert_eq!(scan([-1, 0, 4, -1], 3), [3, 3, 4, 4]);
    for d in [6001, 6142, 6143, 6144, 6145, 10_000] {
        let gap = vec![b'T'; d];
        for (short, long, e) in [
            (&b""[..], gap.clone(), 1),
            (b"AC", [b"AC".as_slice(), &gap].concat(), 1),
            (b"AC", [gap.as_slice(), b"AC"].concat(), 1),
            (b"AC", [b"A".as_slice(), &gap, b"G"].concat(), 2),
        ] {
            for (a, b) in [(short, long.as_slice()), (long.as_slice(), short)] {
                for cap in e - 1..=e + 1 {
                    assert_eq!(
                        verify::<LANES>(a, b, cap).0,
                        (cap >= e).then_some((d + e) as u32)
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "requires the locked external mixed development TSV"]
fn tiled_development() {
    let inputs = Work::Gaps {
        evaluation: false,
        cell: "mixed",
    }
    .inputs()
    .unwrap();
    let (batch, checksum) = inputs.prepare().unwrap();
    let mut aligner = Aligner::new().unwrap();
    let mut rows = vec![];
    for p in batch.pairs.iter().filter(|p| eligible(p)) {
        let (q, c) = (p.query(), p.candidate());
        let (result, counts) = verify::<LANES>(q, c, CAP);
        let cost = result.unwrap();
        assert_eq!(aligner.align(p).unwrap().score, Score::Complete(cost));
        rows.push(serde_json::json!([
            p.id(),
            q.len(),
            c.len(),
            cost,
            counts.cells,
            counts.tiles
        ]));
        assert_eq!(verify::<LANES>(c, q, CAP), (result, counts));
    }
    assert_eq!(rows.len(), 35);
    println!(
        "{}",
        serde_json::json!({"checksum":checksum, "cap":CAP, "lanes":LANES, "rows":rows})
    );
}
