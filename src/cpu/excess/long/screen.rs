//! P4 synthetic and P6 development trials using the same P3 controls.
use super::*;
use crate::bench::adaptive::long_screen::{Cache, Evidence};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Method {
    Plain,
    Length,
    Reduction,
    Unmasked,
    Masked,
    ReuseUnmasked,
    ReuseMasked,
}
use Method::*;

fn route<'a, const TRACE: bool>(
    method: Method,
    pair: Pair<'a>,
    cache: &mut Cache<'a>,
    evidence: &mut Evidence,
) -> Arm {
    match method {
        Plain => Wfa2,
        Length => Cap640,
        Reduction => Reduce,
        _ if !admitted(pair, 2000) => Wfa2,
        _ => {
            let masked = matches!(method, Masked | ReuseMasked);
            let reuse = matches!(method, ReuseMasked | ReuseUnmasked);
            if cache.skip::<TRACE>(pair, masked, reuse, evidence) {
                Wfa2
            } else {
                Cap640
            }
        }
    }
}

// P2 development control: same admission, screen and recovery as P6.
pub(super) fn unmasked(pair: Pair<'_>, cpu: &mut Aligner) -> Result<PairResult, CpuError> {
    let arm = route::<false>(
        Unmasked,
        pair,
        &mut Cache::default(),
        &mut Evidence::default(),
    );
    score_one::<false>(arm, pair, cpu, &mut Trace::default())
}

fn run<const TRACE: bool>(
    method: Method,
    batches: &[Batch<'_>],
    cpu: &mut Aligner,
    expected: &[PairResult],
    trial: usize,
) {
    let mut traces = Vec::new();
    let mut elapsed = Vec::with_capacity(batches.len());
    let mut outputs = Vec::with_capacity(batches.len());
    let start = Instant::now();
    let mut cache = Cache::default();
    for batch in batches {
        let scores = batch
            .score_with(|pairs| {
                pairs
                    .iter()
                    .map(|&p| {
                        let mut evidence = Evidence::default();
                        let arm = route::<TRACE>(method, p, &mut cache, &mut evidence);
                        let mut trace = Trace::default();
                        let result = score_one::<TRACE>(arm, p, cpu, &mut trace)?;
                        if TRACE {
                            traces.push((evidence, trace));
                        }
                        Ok(result)
                    })
                    .collect::<Result<_, CpuError>>()
            })
            .unwrap();
        outputs.push(scores);
        elapsed.push(start.elapsed().as_nanos());
    }
    let results: Vec<_> = outputs.into_iter().flatten().collect();
    assert_eq!(results, expected, "trial {trial}");
    println!(
        "P4 {}",
        json!({
            "trial":trial, "arm":method, "elapsed":elapsed,
            "results":ordered(&results), "traces":traces
        })
    );
}

#[test]
#[ignore = "release only; run tools/wk_long_screen.py"]
fn measure() {
    assert_eq!(env!("WK_PROFILE"), "release");
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    if input.starts_with("confirm-") {
        for panel in input.split("\n\n") {
            assert!(panel.starts_with("confirm-"));
            measure_panel(panel, true);
        }
    } else {
        // P6 uses the four P4 comparison arms, without the exploratory masks.
        measure_panel(&input, input.starts_with("maize-dev-"));
    }
}

fn measure_panel(input: &str, comparison_only: bool) {
    let mut lines = input.lines();
    let mode = lines.next().unwrap();
    let pairs: Vec<_> = lines
        .map(|line| {
            let mut cols = line.split('\t');
            let id = cols.next().unwrap().parse().unwrap();
            let q = cols.next().unwrap().as_bytes();
            let c = cols.next().unwrap().as_bytes();
            assert!(cols.next().is_none() && q.len().max(c.len()) <= 100_000);
            Pair::new(id, q, c).unwrap()
        })
        .collect();
    let expected = CpuScorer::new(1)
        .unwrap()
        .score(&Batch::new(pairs.clone()).unwrap())
        .unwrap();
    let mut methods = vec![Plain, Length, Reduction, Unmasked];
    if !comparison_only {
        methods.push(Masked);
    }
    let batches = if mode == "reuse" || mode.ends_with("-reuse") {
        assert_eq!(pairs.len(), 64);
        assert!(pairs.iter().all(|p| p.candidate() == pairs[0].candidate()));
        methods.push(ReuseUnmasked);
        if !comparison_only {
            methods.push(ReuseMasked);
        }
        [0, 1, 4, 16, 64]
            .windows(2)
            .map(|w| Batch::new(pairs[w[0]..w[1]].to_vec()).unwrap())
            .collect()
    } else {
        vec![Batch::new(pairs).unwrap()]
    };
    let start = Instant::now();
    let mut cpu = Aligner::new().unwrap();
    let setup = start.elapsed().as_nanos();
    println!(
        "P4 {}",
        json!({
            "mode":mode, "workers":1, "unit":"ns", "setup":setup,
            "wfa2":env!("WK_WFA2"), "rustc":env!("WK_RUSTC"), "arms":methods,
            "input_sha256":crate::digest(Sha256::new_with_prefix(input.as_bytes())),
            "oracle":ordered(&expected),
        })
    );
    if mode != "stress" {
        for trial in 0..12 {
            let mut order = methods.clone();
            if trial >= 2 {
                order.rotate_left((trial - 2) / 2);
            }
            if trial % 2 == 1 {
                order.reverse();
            }
            for method in order {
                run::<false>(method, &batches, &mut cpu, &expected, trial);
            }
        }
    }
    // Separate diagnostic pass; never charge instrumented stage clocks to trials.
    for method in methods {
        run::<true>(method, &batches, &mut cpu, &expected, 12);
    }
}
