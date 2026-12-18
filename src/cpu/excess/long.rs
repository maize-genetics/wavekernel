//! Epic 5 P3: private inline development arms, never a public CPU policy.
use super::*;
use crate::bench::preprocess::reduce::{Reduction, reduce, trim};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{io::Read, time::Instant};

mod anchors;
mod screen;

const CAP: usize = 640;

fn admitted(p: Pair<'_>, minimum: usize) -> bool {
    let (a, b) = (p.query().len(), p.candidate().len());
    a.max(b) <= 100_000 && (minimum..=10_000).contains(&a.abs_diff(b))
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Arm {
    Wfa2,
    Old6001,
    Old2000,
    Reduce,
    Trim,
    Long6001,
    Long2000,
    Cap640,
    Trim640,
}
use Arm::*;
const ARMS: [Arm; 9] = [
    Wfa2, Old6001, Old2000, Reduce, Trim, Long6001, Long2000, Cap640, Trim640,
];

#[derive(Default, Serialize)]
struct Trace {
    route: &'static str,
    residual: [usize; 2],
    wfa_input: [usize; 2],
    bytes: usize,
    cells: u64,
    pre_ns: u128,
    sweep_ns: u128,
    wfa_ns: u128,
}

fn score_one<const TRACE: bool>(
    arm: Arm,
    original: Pair<'_>,
    cpu: &mut Aligner,
    trace: &mut Trace,
) -> Result<PairResult, CpuError> {
    let clock = || TRACE.then(Instant::now);
    let done = |cost| PairResult {
        id: original.id(),
        score: Score::Complete(cost),
    };
    let start = clock();
    let mut p = original;
    let mut direct = None;
    match arm {
        Reduce => match reduce(p) {
            Reduction::Direct(c) => direct = Some(("direct", c)),
            Reduction::Certified(c) => direct = Some(("certified", c)),
            Reduction::Residual(r) => p = r,
        },
        Trim | Trim640 => {
            p = trim(p);
            let (m, n) = (p.query().len(), p.candidate().len());
            if m.min(n) == 0 {
                let d = m.max(n);
                direct = Some(("direct", u32::try_from(d + usize::from(d > 0)).unwrap()));
            }
        }
        _ => {}
    }
    if let Some(start) = start {
        trace.pre_ns = start.elapsed().as_nanos();
    }
    if let Some((route, cost)) = direct {
        trace.route = route;
        return Ok(done(cost));
    }
    trace.residual = [p.query().len(), p.candidate().len()];
    // Apply the ceiling to the intact pair, even if trimming makes it shorter.
    let attempt = match arm {
        Old6001 => CpuPolicy::Excess6001.uses_excess(&original),
        Old2000 => CpuPolicy::Excess2000.uses_excess(&original),
        Long6001 => admitted(original, 6001),
        Long2000 | Cap640 | Trim640 => admitted(original, 2000),
        _ => false,
    };
    trace.route = "wfa2";
    if attempt {
        let cap = if matches!(arm, Cap640 | Trim640) {
            CAP
        } else {
            usize::MAX
        };
        let start = clock();
        let value = if TRACE {
            observed_sweep(
                p.query(),
                p.candidate(),
                cap,
                |bytes| trace.bytes = bytes,
                |_, _, _, _, _| trace.cells += 1,
            )
        } else {
            bounded_cost(p.query(), p.candidate(), cap)
        };
        if let Some(start) = start {
            trace.sweep_ns = start.elapsed().as_nanos();
        }
        if let Some(cost) = value {
            trace.route = "excess";
            return Ok(done(cost));
        }
        assert_eq!(cap, CAP, "uncapped search failed");
        trace.route = "restart";
        p = original;
    }
    trace.wfa_input = [p.query().len(), p.candidate().len()];
    let start = clock();
    let result = cpu.align(&p);
    if let Some(start) = start {
        trace.wfa_ns = start.elapsed().as_nanos();
    }
    result
}

fn ordered(results: &[PairResult]) -> Vec<[u32; 2]> {
    results
        .iter()
        .map(|r| {
            let Score::Complete(c) = r.score else {
                panic!("incomplete score")
            };
            [r.id, c]
        })
        .collect()
}

// The launcher supplies one synthetic TSV via stdin per fresh process.
// Use a marker to separate the worker's records from libtest's output.
#[test]
#[ignore = "release only; run tools/wk_long_excess.py"]
fn measure() {
    assert_eq!(env!("WK_PROFILE"), "release");
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    if input.starts_with("confirm-") {
        // Both panels share one rested launch. Collect instrumented recovery
        // records only after all ordinary measurements have finished.
        let (selected, mixed) = input.split_once("\n\n").unwrap();
        let arms = [Wfa2, Old6001, Old2000, Reduce, Trim, Cap640];
        for panel in [selected, mixed] {
            measure_panel(panel, arms, false);
        }
        measure_panel(mixed, [Cap640], true);
    } else {
        measure_panel(&input, ARMS, input.starts_with("trace\n"));
    }
}

fn measure_panel<const N: usize>(input: &str, methods: [Arm; N], trace: bool) {
    let mut lines = input.lines();
    let mode = lines.next().unwrap();
    assert!(matches!(mode, "trace" | "paired") || mode.starts_with("confirm-"));
    let pairs = lines
        .map(|line| {
            let mut cols = line.split('\t');
            let id = cols.next().unwrap().parse().unwrap();
            let q = cols.next().unwrap().as_bytes();
            let c = cols.next().unwrap().as_bytes();
            assert!(cols.next().is_none() && q.len().max(c.len()) <= 100_001);
            Pair::new(id, q, c).unwrap()
        })
        .collect();
    let batch = Batch::new(pairs).unwrap();
    let mut oracle = CpuScorer::new(1).unwrap();
    let expected = oracle.score(&batch).unwrap();
    let start = Instant::now();
    let mut cpu = Aligner::new().unwrap();
    let setup = start.elapsed().as_nanos();
    println!(
        "P3 {}",
        json!({
            "mode": mode, "workers": 1, "unit": "ns", "setup": setup,
            "wfa2": env!("WK_WFA2"), "rustc": env!("WK_RUSTC"), "arms": methods.as_slice(),
            "input_sha256": crate::digest(Sha256::new_with_prefix(input.as_bytes())),
            "oracle": ordered(&expected),
        })
    );
    let rounds = if trace { 1 } else { 12 };
    for trial in 0..rounds {
        let mut arms = methods;
        if trial >= 2 {
            arms.rotate_left((trial - 2) / 2);
        }
        if trial % 2 == 1 {
            arms.reverse();
        }
        for arm in arms {
            let mut traces = Vec::new();
            let start = Instant::now();
            let scores = batch
                .score_with(|pairs| {
                    pairs
                        .iter()
                        .map(|&p| {
                            if trace {
                                let mut trace = Trace::default();
                                let result = score_one::<true>(arm, p, &mut cpu, &mut trace)?;
                                traces.push(trace);
                                Ok(result)
                            } else {
                                score_one::<false>(arm, p, &mut cpu, &mut Trace::default())
                            }
                        })
                        .collect::<Result<_, CpuError>>()
                })
                .unwrap();
            let wall = start.elapsed().as_nanos();
            assert_eq!(
                scores,
                expected,
                "trial {trial}, arm {}",
                serde_json::to_string(&arm).unwrap()
            );
            println!(
                "P3 {}",
                json!({
                    "trial":trial, "arm":arm, "wall":wall, "results":ordered(&scores), "traces":traces
                })
            );
        }
    }
}

#[test]
fn checked_layout_and_admission() {
    assert!(layout(usize::MAX, usize::MAX, usize::MAX).is_none());
    assert!(layout(100, i32::MAX as usize, CAP).is_none());
    assert!(layout(2, 1, 0).is_none());
    assert_eq!(layout(95_000, 100_000, usize::MAX).unwrap().width, 100_003);
    assert_eq!(layout(95_000, 100_000, CAP).unwrap().width, 5643);
    let bases = vec![b'A'; 100_001];
    for n in [13_999, 14_000, 14_001, 99_999, 100_000, 100_001] {
        for d in [
            0, 1, 287, 288, 289, 1999, 2000, 2001, 5000, 6000, 6001, 9999, 10_000, 10_001,
        ] {
            for (x, y) in [(n, n - d), (n - d, n)] {
                let p = Pair::new(42, &bases[..x], &bases[..y]).unwrap();
                for minimum in [2000, 6001] {
                    let band = d >= minimum && d <= 10_000;
                    assert_eq!(admitted(p, minimum), n <= 100_000 && band);
                    assert_eq!(in_range(&p, minimum), n <= 14_000 && band);
                }
            }
        }
    }
}

#[test]
fn inclusive_cap_and_original_restart() {
    let a = vec![b'A'; 9000];
    let mut cpu = Aligner::new().unwrap();
    for e in [639, 640, 641] {
        // Every C in the shorter word costs at least one beyond d+1.
        let mut b = vec![b'A'; 2000];
        b[500..500 + e - 1].fill(b'C');
        for (q, c) in [(&a, &b), (&b, &a)] {
            let p = Pair::new(99, q, c).unwrap();
            let expected = cpu.align(&p).unwrap();
            assert_eq!(expected.score, Score::Complete((7000 + e) as u32));
            for arm in [Cap640, Trim640] {
                let mut t = Trace::default();
                assert_eq!(
                    score_one::<true>(arm, p, &mut cpu, &mut t).unwrap(),
                    expected
                );
                assert_eq!(t.route, if e > CAP { "restart" } else { "excess" });
            }
        }
    }
}
