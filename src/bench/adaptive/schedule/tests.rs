use super::*;
use std::sync::mpsc;
use std::time::Duration;

#[test]
#[ignore = "release calibration on the three WK20 development shapes"]
fn sketch_calibration() {
    for control in crate::bench::controls::plan(false) {
        if let crate::bench::crossover::Case::Grouped {
            length: 2000,
            edit_bps,
        } = control.cell.case
        {
            let inputs = control.cell.inputs(control.seed).unwrap();
            let (batch, checksum) = inputs.prepare().unwrap();
            let plan = partition(Method::SketchRoute, &batch);
            println!(
                "{checksum} {edit_bps} bps {:?} Metal={}",
                plan.sizes,
                plan.gpu.len()
            );
            assert_eq!(plan.sizes.iter().sum::<usize>(), 8192);
            assert_eq!(plan.gpu.is_empty(), edit_bps != 500);
        }
    }
}

#[test]
fn recovered_cost_cannot_mask_incorrect_raw_status() {
    let rows = fixture(&[64]);
    let b = batch(&rows);
    let call = score(Method::Small, &b, cpu, &mut |_, b| bounded(63, b)).unwrap();
    assert!(call.verify(&cpu(false, &b).unwrap()).is_err());
    let rows = fixture(&[289]);
    let err = score(
        Method::Restart,
        &batch(&rows),
        |_, _| Err("cpu".into()),
        &mut bounded,
    );
    assert_eq!(err.err().as_deref(), Some("cpu"));
}

// Equal lengths and an all-A query: every T must be paid for exactly once.
const A: &[u8] = &[b'A'; 384];

fn fixture(costs: &[usize]) -> Vec<Vec<u8>> {
    costs
        .iter()
        .map(|&n| {
            let mut c = A.to_vec();
            c[..n].fill(b'T');
            c
        })
        .collect()
}

fn batch(rows: &[Vec<u8>]) -> Batch<'_> {
    Batch::new(
        rows.iter()
            .enumerate()
            .map(|(i, c)| Pair::new(u32::MAX - i as u32 * 7, A, c).unwrap())
            .collect(),
    )
    .unwrap()
}

fn bounded(limit: u32, b: &Batch<'_>) -> Scores {
    Ok(b.pairs
        .iter()
        .map(|p| {
            let cost = p.candidate().iter().filter(|&&c| c == b'T').count() as u32;
            PairResult {
                id: p.id(),
                score: if cost <= limit {
                    Score::Complete(cost)
                } else {
                    Score::OverLimit
                },
            }
        })
        .collect())
}

fn cpu(_: bool, b: &Batch<'_>) -> Scores {
    bounded(u32::MAX, b)
}

#[test]
fn inclusive_restart_compacts_only_unfinished_indices() {
    let rows = fixture(&[289, 64, 128, 65, 288, 289, 129, 0]);
    let b = batch(&rows);
    let mut recovered = vec![];
    let call = score(
        Method::Restart,
        &b,
        |retry, batch| {
            assert!(retry);
            recovered.extend(batch.pairs.iter().map(Pair::id));
            cpu(retry, batch)
        },
        &mut bounded,
    )
    .unwrap();
    call.verify(&cpu(false, &b).unwrap()).unwrap();
    assert_eq!(call.stages[0].indices, (0..8).collect::<Vec<_>>());
    assert_eq!(call.stages[1].indices, [0, 2, 3, 4, 5, 6]);
    assert_eq!(call.stages[2].indices, [0, 4, 5, 6]);
    assert_eq!(recovered, [b.pairs[0].id(), b.pairs[5].id()]);
    assert_eq!(call.stages[0].raw[3].score, Score::OverLimit);
    for (i, &limit) in PROGRESSION.iter().enumerate() {
        for misses in [0, 1, 32, 64] {
            let mut costs = [limit as usize; 64];
            costs[..misses].fill(limit as usize + 1);
            let rows = fixture(&costs);
            let b = batch(&rows);
            let call = score(Method::Restart, &b, cpu, &mut bounded).unwrap();
            call.verify(&cpu(false, &b).unwrap()).unwrap();
            assert_eq!(call.stages[i].submitted, 64);
            assert_eq!(call.stages[i].misses, misses);
            if misses == 0 {
                assert_eq!(call.stages.len(), i + 1);
            }
        }
    }
}

#[test]
fn device_failure_never_recovers_or_continues() {
    let rows = fixture(&[289; 5]);
    for method in [Method::Restart, Method::Sequential, Method::Concurrent] {
        let mut seen = vec![];
        let result = score(
            method,
            &batch(&rows),
            |retry, b| {
                assert!(!retry);
                cpu(false, b)
            },
            &mut |limit, b| {
                seen.push(limit);
                if limit == 64 {
                    bounded(limit, b)
                } else {
                    Err("device".into())
                }
            },
        );
        assert_eq!(result.err().as_deref(), Some("device"));
        assert_eq!(
            seen,
            if method == Method::Restart {
                vec![64, 128]
            } else {
                vec![288]
            }
        );
    }
}

#[test]
fn sketch_is_blind_to_ids_order_and_misleading_matches() {
    let rows = fixture(&[0, 192, 384, 192]);
    let mut b = batch(&rows);
    // A homopolymer still looks easy despite a 340-base terminal gap.
    b.pairs.push(Pair::new(8, &A[..44], A).unwrap());
    b.pairs.push(Pair::new(0, b"", b"").unwrap());
    let mut truth = cpu(false, &b).unwrap();
    truth[4].score = Score::Complete(341);
    for _ in 0..2 {
        let plan = partition(Method::SketchRoute, &b);
        assert_eq!(plan.sizes, [1, 1, 2, 2]);
        assert!(plan.gpu.is_empty());
        let oracle = |limit, sub: &Batch<'_>| {
            Ok(sub
                .pairs
                .iter()
                .map(|p| {
                    let mut r = *truth.iter().find(|r| r.id == p.id()).unwrap();
                    if let Score::Complete(cost) = r.score
                        && cost > limit
                    {
                        r.score = Score::OverLimit;
                    }
                    r
                })
                .collect())
        };
        for method in [
            Method::LengthMetal,
            Method::SketchMetal,
            Method::SketchRoute,
        ] {
            score(method, &b, |_, sub| oracle(u32::MAX, sub), &mut { oracle })
                .unwrap()
                .verify(&truth)
                .unwrap();
        }
        b.pairs.reverse();
        truth.reverse();
    }
    let rows = fixture(&[192; 2048]);
    let mut b = batch(&rows);
    b.pairs.push(Pair::new(0, A, A).unwrap());
    let call = score(Method::SketchRoute, &b, cpu, &mut bounded).unwrap();
    assert_eq!((call.cpu_assigned, call.gpu_assigned), (1, 2048));
    call.verify(&cpu(false, &b).unwrap()).unwrap();
}

#[test]
fn length_bound_requires_proven_penalties_and_a_positive_gap() {
    let long = [b'A'; 5001];
    let unsupported = crate::GlobalAffine {
        opening: 0,
        extension: 1,
    };
    for d in [0, 63, 64, 287, 288, 289, 5000] {
        let a = &long[..1];
        let b = &long[..1 + d];
        for (x, y) in [(a, b), (b, a)] {
            let pair = Pair::new(13, x, y).unwrap();
            assert!(!unsupported.exceeds_limit(&pair, 64));
            for limit in [0, 64, 288, u32::MAX] {
                assert_eq!(
                    crate::GLOBAL.exceeds_limit(&pair, limit),
                    d != 0 && d + 1 > limit as usize
                );
            }
        }
    }
}

#[test]
fn length_proof_stops_at_the_inclusive_gpu_boundary() {
    let long = [b'A'; 5001];
    let b = Batch::new(vec![
        Pair::new(19, &A[..287], b"").unwrap(),
        Pair::new(10, b"", &A[..288]).unwrap(),
        Pair::new(77, &long, b"A").unwrap(),
        Pair::new(9, b"A", &long).unwrap(),
    ])
    .unwrap();
    let truth: Vec<_> = b
        .pairs
        .iter()
        .zip([288, 289, 5001, 5001])
        .map(|(p, c)| PairResult {
            id: p.id(),
            score: Score::Complete(c),
        })
        .collect();
    for method in [Method::LengthBypass, Method::Unmasked, Method::Masked] {
        let call = score(
            method,
            &b,
            |recovering, sub| {
                assert!(!recovering);
                assert_eq!(sub.pairs, b.pairs[1..]);
                Ok(truth[1..].to_vec())
            },
            &mut |s, sub| {
                assert_eq!(s, 288);
                assert_eq!(sub.pairs, b.pairs[..1]);
                Ok(truth[..1].to_vec())
            },
        )
        .unwrap();
        call.verify(&truth).unwrap();
    }
}

#[test]
fn reused_queries_keep_order_through_bypass_and_recovery() {
    let rows = fixture(&[0, 289, 288, 300, 4]);
    let mut b = batch(&rows);
    b.pairs.insert(2, Pair::new(31, b"", A).unwrap());
    let oracle = |limit, sub: &Batch<'_>| {
        let mut results = bounded(limit, sub)?;
        for r in &mut results {
            if r.id == 31 {
                r.score = Score::Complete(385);
            }
        }
        Ok(results)
    };
    let truth = oracle(u32::MAX, &b).unwrap();
    for (unique, original, cold, warm) in [
        (
            false,
            Method::Unmasked,
            Method::ColdUnmasked,
            Method::WarmUnmasked,
        ),
        (true, Method::Masked, Method::ColdMasked, Method::WarmMasked),
    ] {
        let expected = partition(original, &b);
        let indexes = reuse::Indexes::build(&b, unique);
        for (method, prepared) in [(cold, Prepared::None), (warm, Prepared::Index(&indexes))] {
            let call = score_prepared(method, &b, prepared, |_, sub| oracle(u32::MAX, sub), &mut {
                oracle
            })
            .unwrap();
            assert_eq!(call.screen, expected.screen);
            assert_eq!(call.stages[0].indices, expected.gpu);
            assert_eq!((call.cpu_assigned, call.recovered), (1, 2));
            call.verify(&truth).unwrap();
        }
    }
}

#[test]
fn sparse_routes_preserve_length_bypass_and_recovery_in_input_order() {
    let rows = fixture(&[288, 289, 0, 300]);
    let mut b = batch(&rows);
    b.pairs.insert(2, Pair::new(11, b"", A).unwrap());
    let oracle = |limit, sub: &Batch<'_>| {
        let mut results = bounded(limit, sub)?;
        for r in &mut results {
            if r.id == 11 {
                r.score = Score::Complete(385);
            }
        }
        Ok(results)
    };
    let truth = oracle(u32::MAX, &b).unwrap();
    let plans = offline(&b, &[288, 289, 385, 0, 300]);
    for &method in crate::bench::adaptive::Study::SparseScreen.methods() {
        if sparse::Screen::for_method(method).is_none() && !plans.contains_key(&method) {
            continue;
        }
        let prepared = plans
            .get(&method)
            .map_or(Prepared::None, |v| Prepared::Offline(v));
        let call = score_prepared(method, &b, prepared, |_, sub| oracle(u32::MAX, sub), &mut {
            oracle
        })
        .unwrap();
        call.verify(&truth).unwrap();
        if method == Method::OracleMisses {
            assert_eq!(call.stages[0].indices, [0, 3]);
            assert_eq!(call.recovered, 0);
        } else {
            assert_eq!(call.stages[0].indices, [0, 1, 3, 4]);
            assert_eq!(call.recovered, 2);
        }
    }
}

#[test]
fn concurrent_jobs_overlap_and_join_before_all_miss_recovery() {
    let rows = fixture(&[0, 4, 2, 289, 300]);
    let b = batch(&rows);
    for cpu_first in [true, false] {
        let (tx, rx) = mpsc::sync_channel(0);
        let (reply, done) = mpsc::channel();
        let mut jobs = vec![];
        let call = score(
            Method::Concurrent,
            &b,
            |retry, sub| {
                jobs.push((retry, sub.pairs.len()));
                if !retry {
                    rx.recv_timeout(Duration::from_secs(2)).unwrap();
                    if cpu_first {
                        reply.send(()).unwrap();
                    }
                }
                cpu(retry, sub)
            },
            &mut move |limit, sub| {
                let result = bounded(limit, sub);
                tx.send(()).unwrap();
                if cpu_first {
                    done.recv_timeout(Duration::from_secs(2)).unwrap();
                }
                result
            },
        )
        .unwrap();
        assert_eq!(jobs, [(false, 3), (true, 2)]);
        call.verify(&cpu(false, &b).unwrap()).unwrap();
        assert_eq!(call.recovered, 2);
    }
}

#[test]
fn empty_singleton_and_saturated_admission() {
    for n in [0, 1, MAX_PAIRS, MAX_PAIRS + 1] {
        let b = Batch::new(
            (0..n)
                .map(|i| Pair::new(i as u32, b"", b"").unwrap())
                .collect(),
        )
        .unwrap();
        let mut submissions = 0;
        let result = score(Method::Concurrent, &b, cpu, &mut |l, sub| {
            submissions += 1;
            bounded(l, sub)
        });
        if n > MAX_PAIRS {
            assert!(result.is_err());
        } else {
            result.unwrap().verify(&cpu(false, &b).unwrap()).unwrap();
        }
        assert_eq!(submissions, usize::from(n == MAX_PAIRS));
    }
}
