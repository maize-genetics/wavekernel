//! Test-only Epic 4 CPU experiments. Keep super::sweep as the reference.
use super::*;
use serde::Serialize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

#[derive(Default, Serialize)]
pub(crate) struct Counters {
    alloc_ns: u128,
    reset_ns: u128,
    sweep_ns: u128,
    reset_bytes: usize,
    cells: usize,
    extensions: usize,
    matched: usize,
    long_runs: usize,
    prefix: usize,
}

#[derive(Default)]
struct Rows {
    matches: [Vec<i32>; 4],
    deletes: [Vec<i32>; 2],
}

thread_local! {
    static SCRATCH: RefCell<Rows> = RefCell::default();
}

pub(crate) fn retained(cpu: &CpuScorer) -> Vec<usize> {
    let Execution::Parallel(pool) = &cpu.0 else {
        unreachable!()
    };
    pool.broadcast(|_| {
        SCRATCH.with_borrow(|rows| {
            rows.matches
                .iter()
                .chain(&rows.deletes)
                .map(|v| 4 * v.capacity())
                .sum()
        })
    })
}

pub(crate) const POLICY: diagnostic::GapRange = diagnostic::GapRange {
    minimum: 2000,
    cap_below_4000: None,
};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Arm {
    Baseline,
    Reuse,
    Active,
    Tight,
    ReuseTight,
    ActiveTight,
    Fresh,
}

pub(crate) const ARMS: [Arm; 7] = [
    Arm::Baseline,
    Arm::Reuse,
    Arm::Active,
    Arm::Tight,
    Arm::ReuseTight,
    Arm::ActiveTight,
    Arm::Fresh,
];

pub(crate) fn score(
    pair: &Pair<'_>,
    arm: Arm,
    routed: &AtomicUsize,
) -> Result<PairResult, CpuError> {
    if !POLICY.routes(pair) {
        return score_on_worker(pair);
    }
    routed.fetch_add(1, Ordering::Relaxed);
    let (a, b) = (pair.query(), pair.candidate());
    let value = match arm {
        Arm::Baseline => cost(a, b),
        // Matched control for the experimental row layout and loop alone.
        Arm::Fresh => run::<false, false>(a, b, &mut Rows::default()),
        Arm::Tight => run::<false, true>(a, b, &mut Rows::default()),
        Arm::Reuse => SCRATCH.with_borrow_mut(|r| run::<false, false>(a, b, r)),
        Arm::Active => SCRATCH.with_borrow_mut(|r| run::<true, false>(a, b, r)),
        Arm::ReuseTight => SCRATCH.with_borrow_mut(|r| run::<false, true>(a, b, r)),
        Arm::ActiveTight => SCRATCH.with_borrow_mut(|r| run::<true, true>(a, b, r)),
    };
    Ok(PairResult {
        id: pair.id(),
        score: Score::Complete(value),
    })
}

fn run<const ACTIVE: bool, const TIGHT: bool>(a: &[u8], b: &[u8], rows: &mut Rows) -> u32 {
    experiment::<ACTIVE, TIGHT, false>(
        a,
        b,
        usize::MAX,
        rows,
        &mut Counters::default(),
        |_, _, _, _, _| {},
    )
    .expect("uncapped bound")
}

pub(crate) fn profile(
    pair: &Pair<'_>,
    record: impl FnOnce(Counters),
) -> Result<PairResult, CpuError> {
    if !POLICY.routes(pair) {
        return score_on_worker(pair);
    }
    let mut counts = Counters::default();
    let cost = experiment::<false, false, true>(
        pair.query(),
        pair.candidate(),
        usize::MAX,
        &mut Rows::default(),
        &mut counts,
        |_, _, _, _, _| {},
    )
    .unwrap();
    record(counts);
    Ok(PairResult {
        id: pair.id(),
        score: Score::Complete(cost),
    })
}

fn experiment<const ACTIVE: bool, const TIGHT: bool, const PROFILE: bool>(
    a: &[u8],
    b: &[u8],
    cap: usize,
    rows: &mut Rows,
    counts: &mut Counters,
    mut visit: impl FnMut(usize, usize, i32, i32, i32),
) -> Option<u32> {
    let (a, b) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let d = b.len() - a.len();
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if PROFILE {
        counts.prefix = prefix;
    }
    if prefix == a.len() {
        let e = usize::from(d != 0);
        return (e <= cap).then_some((d + e) as u32);
    }
    let bound = (a.len() + usize::from(d != 0)).min(cap);
    let origin = bound / 2 + 1;
    let goal = origin + d;
    let last = goal + bound / 2;
    let width = last + 2;
    let Rows { matches, deletes } = rows;
    let clock = || PROFILE.then(Instant::now);
    let start = clock();
    if let Some(start) = start {
        for row in matches.iter_mut().chain(deletes.iter_mut()) {
            row.reserve_exact(width);
        }
        counts.alloc_ns = start.elapsed().as_nanos();
    }
    let reset = clock();
    // The live interval starts at origin and grows left by at most one per
    // layer. Initialize the right sentinel and two left sentinels as well.
    let first = if ACTIVE { origin.saturating_sub(2) } else { 0 };
    for row in matches.iter_mut().chain(deletes.iter_mut()) {
        row.truncate(first);
        row.reserve_exact(width - row.len());
        row.resize(width, -1);
    }
    if let Some(reset) = reset {
        counts.reset_bytes = 24 * width;
        counts.reset_ns = reset.elapsed().as_nanos();
    }
    let sweep = clock();
    matches[0][origin] = prefix as i32;
    for e in 1..=bound {
        let [prev, _, third, next] = matches;
        let del = &mut deletes[e % 2];
        let mut ins = -1;
        let lo = origin - e / 2;
        // Returning from k>d needs k-d deletions, even if already open.
        // U(e-2) = U(e)+1 covers both deletion reads at x+1. The
        // insertion carry only flows right; the endpoint is always retained.
        let hi = if TIGHT { goal + (bound - e) / 2 } else { last };
        if ACTIVE {
            // At the next layer prev[x-1] can reach two below this lo.
            // The e+3 opening read and e+2 deletion read need at most one
            // and zero respectively. No old left padding is ever observed.
            next[lo.saturating_sub(2)..lo].fill(-1);
        }
        for x in lo..=hi {
            ins = ins.max(prev[x - 1]);
            del[x] = advance(third[x + 1].max(del[x + 1]));
            let mut i = advance(prev[x]).max(ins).max(del[x]);
            if PROFILE {
                counts.cells += 1;
            }
            if i >= 0 {
                let k = x as i32 - origin as i32;
                let from = i;
                while (i as usize) < a.len() && b.get((i + k) as usize) == Some(&a[i as usize]) {
                    i += 1;
                }
                if PROFILE {
                    counts.extensions += 1;
                    counts.matched += (i - from) as usize;
                    counts.long_runs += usize::from(i - from >= 8);
                }
            }
            next[x] = i;
            visit(e, x, ins, del[x], i);
        }
        if next[goal] >= a.len() as i32 {
            if let Some(sweep) = sweep {
                counts.sweep_ns = sweep.elapsed().as_nanos();
            }
            return Some((d + e) as u32);
        }
        matches.rotate_right(1);
    }
    None
}

fn compare<const ACTIVE: bool, const TIGHT: bool>(a: &[u8], b: &[u8], cap: usize, rows: &mut Rows) {
    let d = a.len().abs_diff(b.len());
    let bound = cap.min(a.len().min(b.len()) + usize::from(d != 0));
    let goal = bound / 2 + 1 + d;
    let mut expected = Vec::new();
    let reference = sweep(a, b, cap, |e, x, ins, del, i| {
        if !TIGHT || x <= goal + (bound - e) / 2 {
            expected.push((e, x, ins, del, i));
        }
    });
    let mut states = expected.into_iter();
    let result = experiment::<ACTIVE, TIGHT, false>(
        a,
        b,
        cap,
        rows,
        &mut Counters::default(),
        |e, x, ins, del, i| {
            assert_eq!(states.next(), Some((e, x, ins, del, i)));
        },
    );
    assert!(states.next().is_none());
    assert_eq!(reference, result);
    let optimum = crate::reference::cost(a, b);
    assert_eq!(result, (optimum as usize - d <= cap).then_some(optimum));
}

#[test]
fn retained_states_and_inclusive_budget() {
    let words: Vec<Vec<_>> = (1..64u32)
        .map(|n| {
            (0..n.ilog2())
                .map(|i| b"AC"[((n >> i) & 1) as usize])
                .collect()
        })
        .collect();
    let mut rows = Rows::default();
    for a in &words {
        for b in &words {
            for cap in 0..=a.len().min(b.len()) + 1 {
                compare::<false, false>(a, b, cap, &mut rows);
                compare::<false, true>(a, b, cap, &mut rows);
                compare::<true, false>(a, b, cap, &mut rows);
                compare::<true, true>(a, b, cap, &mut rows);
            }
        }
    }
}

#[test]
fn dirty_guards_shortcuts_exhaustion_and_reuse() {
    let mut rows = Rows::default();
    let a = b"ACGT".repeat(17);
    let b = b"TGCT".repeat(25);
    let expected = crate::reference::cost(&a, &b);
    assert_eq!(run::<true, true>(&a, &b, &mut rows), expected);
    let capacity = rows.matches[0].capacity();
    for (q, c) in [(&a[..], &b[..]), (&b, &a)] {
        for cap in [0, 1, 8, 15, 16, 17, 42, usize::MAX] {
            for row in rows.matches.iter_mut().chain(&mut rows.deletes) {
                row.fill(10_000);
            }
            compare::<true, true>(q, c, cap, &mut rows);
            compare::<true, false>(&q[..9], &c[..9], cap, &mut rows);
            compare::<true, true>(&q[..4], q, cap, &mut rows);
            compare::<true, false>(c, q, usize::MAX, &mut rows);
            assert!(
                rows.matches
                    .iter()
                    .chain(&rows.deletes)
                    .all(|r| r.capacity() == capacity)
            );
        }
    }
}

// P5: equal lengths and scores across cases do not imply equal extension work.
#[test]
fn one_excess_layer_can_repeat_a_full_match_on_every_insertion_diagonal() {
    let (m, d) = (2000, 2000);
    let short = vec![b'A'; m];
    let mut long = vec![b'A'; m + d];
    let mut oracle = Aligner::new().unwrap();
    for pos in [0, m + d - 1] {
        long[pos] = b'C';
        let pair = Pair::new(0, &short, &long).unwrap();
        let expected = oracle.align(&pair).unwrap();
        assert_eq!(expected.score, Score::Complete((d + 1) as u32));
        assert_eq!(cost(&short, &long), (d + 1) as u32);
        let result = profile(&pair, |counts| {
            if pos == 0 {
                // At k=1..=d the insertion starts at i=0 and matches all m bases.
                assert_eq!(counts.prefix, 0);
                assert_eq!(counts.cells, d + 1 + m.div_ceil(2));
                assert!(counts.matched >= m * d);
            } else {
                assert_eq!(counts.prefix, m);
                assert_eq!((counts.cells, counts.matched), (0, 0));
            }
        })
        .unwrap();
        assert_eq!(result, expected);
        long[pos] = b'A';
    }
}

#[test]
fn ordered_batches_across_pools() {
    let mut long = b"TTTT".repeat(501);
    long.extend_from_slice(b"ACGT");
    let batch = Batch::new(vec![
        Pair::new(90, &long, b"CAGT").unwrap(),
        Pair::new(7, b"CC", b"TT").unwrap(),
        Pair::new(0, b"ACGT", &long).unwrap(),
        Pair::new(19, b"TT", &long).unwrap(),
    ])
    .unwrap();
    let truth = CpuScorer::new(1).unwrap().score(&batch).unwrap();
    for n in [10, 4, 10] {
        let mut cpu = CpuScorer::new(n).unwrap();
        assert_eq!(retained(&cpu), vec![0; n]);
        for arm in ARMS.into_iter().cycle().take(12) {
            let routed = AtomicUsize::default();
            let scores = diagnostic::parallel(&mut cpu, &batch, None, Instant::now(), |p| {
                score(p, arm, &routed)
            })
            .unwrap();
            assert_eq!(scores, truth);
            assert_eq!(routed.into_inner(), 3);
        }
        assert!(retained(&cpu).iter().any(|&bytes| bytes > 0));
    }
}
