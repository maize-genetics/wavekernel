use super::*;
use crate::reference;

fn check(
    engine: &mut Engine,
    p: Pair<'_>,
    anchors: &[(usize, usize)],
    width: usize,
    budget: u32,
    optimum: u32,
) -> Decision {
    let proposal = candidate(p, anchors, width, &mut engine.trace).unwrap();
    let decision = decide(p, proposal.as_ref(), budget, |p, limit| {
        engine.score.bounded(p, limit)
    })
    .unwrap();
    if let Some(c) = &proposal {
        assert!(c.upper >= optimum);
        assert!(c.runs.windows(2).all(|w| w[0].op != w[1].op));
        if matches!(decision, Decision::Elementary | Decision::Certified) {
            assert_eq!(c.upper, optimum);
        }
    }
    for want_path in [false, true] {
        let c = candidate(p, anchors, width, &mut engine.trace).unwrap();
        let result = engine.finish(p, c, decision, want_path).unwrap();
        assert_eq!(result.cost, optimum, "{p:?} {anchors:?}");
        assert_eq!(result.runs.is_some(), want_path);
        if let Some(runs) = result.runs {
            assert_eq!(path::replay(&p, &runs).unwrap(), optimum);
        }
    }
    decision
}

#[test]
fn unique_match_excludes_every_optimum() {
    let q = [[b'A'; 21], [b'C'; 21]].concat();
    let c = [[b'C'; 21], [b'A'; 21]].concat();
    let mut engine = Engine::new().unwrap();
    for (q, c) in [(&q, &c), (&c, &q)] {
        let p = Pair::new(72, q, c).unwrap();
        let anchors = [(0, 21)];
        let proposal = candidate(p, &anchors, WIDTH, &mut engine.trace)
            .unwrap()
            .unwrap();
        assert_eq!(proposal.upper, 44);
        assert_eq!(reference::cost(q, c), 42);
        assert!(matches!(
            decide(p, Some(&proposal), 43, |_, _| Err(CpuError::Alignment {
                id: 72,
                status: -99
            })),
            Err(CpuError::Alignment {
                id: 72,
                status: -99
            })
        ));
        for budget in [41, 42, 43, 44] {
            let result = check(&mut engine, p, &anchors, WIDTH, budget, 42);
            assert_eq!(
                result,
                if budget < 42 {
                    Decision::Exhausted
                } else {
                    Decision::Cheaper(42)
                }
            );
        }
        check(
            &mut engine,
            p,
            &scan(p, true).unwrap().anchors,
            WIDTH,
            u32::MAX,
            42,
        );
    }
}

#[test]
fn all_binary_pairs_through_six() {
    let words: Vec<Vec<u8>> = (1..128u32)
        .map(|n| {
            (0..n.ilog2())
                .map(|i| b"AC"[(n >> i & 1) as usize])
                .collect()
        })
        .collect();
    let mut engine = Engine::new().unwrap();
    let mut counts = [0usize; 4];
    for q in &words {
        for c in &words {
            let p = Pair::new(9, q, c).unwrap();
            // First matching query base, last possible reference placement.
            let anchor = q
                .iter()
                .enumerate()
                .find_map(|(i, x)| c.iter().rposition(|y| x == y).map(|j| (i, j)));
            let d = check(
                &mut engine,
                p,
                anchor.as_slice(),
                1,
                u32::MAX,
                reference::cost(q, c),
            );
            counts[match d {
                Decision::Elementary => 0,
                Decision::Certified => 1,
                Decision::Cheaper(_) => 2,
                Decision::Bypass => 3,
                Decision::Exhausted => panic!("full budget"),
            }] += 1;
        }
    }
    assert!(counts.iter().all(|&n| n > 0));
    assert_eq!(counts.iter().sum::<usize>(), 16129);
    println!("elementary, bounded, cheaper, bypass: {counts:?}");
}

#[test]
fn invalid_chains_and_search_boundaries() {
    let mut engine = Engine::new().unwrap();
    let p = Pair::new(13, b"AAAA", b"AAAC").unwrap();
    for bad in [
        &[(0, 0), (1, 1)][..],
        &[(2, 2)],
        &[(5, 0)],
        &[(1, 0), (0, 2)],
    ] {
        assert!(matches!(
            candidate(p, bad, 2, &mut engine.trace),
            Err(CpuError::InvalidPath { .. })
        ));
    }
    let p = Pair::new(7, b"AAAA", b"ACCC").unwrap();
    for budget in [1, 2, 3] {
        assert_eq!(
            check(&mut engine, p, &[(0, 0)], 1, budget, 3),
            if budget < 2 {
                Decision::Exhausted
            } else {
                Decision::Certified
            }
        );
    }
    for (q, c) in [
        (b"ACACAC".as_slice(), b"ACAC".as_slice()),
        (b"AAAA", b"AA"),
        (b"AA", b"AAAA"),
    ] {
        let p = Pair::new(8, q, c).unwrap();
        for anchor in [(0, 0), (q.len() - 2, c.len() - 2)] {
            assert_eq!(
                check(&mut engine, p, &[anchor], 2, 0, 3),
                Decision::Elementary
            );
        }
    }
    let same = Pair::new(3, b"ACGT", b"ACGT").unwrap();
    assert_eq!(
        check(&mut engine, same, &[(0, 0), (2, 2)], 2, 0, 0),
        Decision::Elementary
    );
    let a = [b'A'; 100];
    let p = Pair::new(1, &a, &a).unwrap();
    assert_eq!(
        check(
            &mut engine,
            p,
            &scan(p, false).unwrap().anchors,
            WIDTH,
            0,
            0
        ),
        Decision::Bypass
    );
}

#[test]
fn random_and_opposing_gaps_against_intact_wfa2() {
    let mut engine = Engine::new().unwrap();
    let mut oracle = Aligner::new().unwrap();
    let mut state = 20261218u64;
    let mut dna = |n| {
        (0..n)
            .map(|_| {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                b"ACGT"[(state >> 62) as usize]
            })
            .collect::<Vec<_>>()
    };
    let mut constrained = 0;
    for i in 0..128 {
        let mut q = dna(1024 + i);
        let mut c = q.clone();
        c[i..i + 80].copy_from_slice(&dna(80));
        q.splice(200..200, dna(i * 2));
        c.splice(900..900, dna(i * 2));
        for (a, b) in [(&q, &c), (&c, &q)] {
            let p = Pair::new(901, a, b).unwrap();
            let Score::Complete(cost) = oracle.align(&p).unwrap().score else {
                unreachable!()
            };
            let chain = scan(p, true).unwrap();
            constrained += usize::from(!chain.anchors.is_empty());
            check(&mut engine, p, &chain.anchors, WIDTH, u32::MAX, cost);
        }
    }
    assert_eq!(constrained, 256);
}
