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
    let plans = offline(Study::SparseScreen, &b, &[288, 289, 385, 0, 300]);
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
fn selective_respects_budget_and_breaks_ties_by_position() {
    let q = crate::bench::workload::generate(6000, 71, 100, 1).0;
    let mut c = q.clone();
    c.drain(4000..4300);
    c.splice(1500..1500, [b'C'; 300]);
    let mut pairs = vec![Pair::new(0, b"", &q).unwrap()];
    for i in 0..101 {
        pairs.push(Pair::new(200 - i, &q, &c).unwrap());
    }
    let b = Batch::new(pairs).unwrap();
    assert_eq!(sketch(&b.pairs[1]), 2);
    let frozen = offline(Study::SelectiveScreen, &b, &[600; 102]);
    for &m in Study::SelectiveScreen.methods() {
        let Some((percent, _)) = selective::policy(m) else {
            continue;
        };
        let plan = partition(m, &b);
        assert_eq!(plan.cpu, (0..=percent).collect::<Vec<_>>());
        assert_eq!(plan.gpu, (percent + 1..102).collect::<Vec<_>>());
    }
    for (method, n) in [
        (Method::ReplaySketch, 1),
        (Method::ReplaySelect10, 11),
        (Method::ReplaySelect10Masked, 11),
    ] {
        assert_eq!(frozen[&method], (0..102).map(|i| i < n).collect::<Vec<_>>());
    }
}

#[test]
fn selective_short_weak_and_capped_pairs_retain_length_route() {
    // A long homopolymer prefix gives moderate sketch evidence, but
    // overflows the hit cap (or leaves no unique anchors when masked).
    let mut c = vec![b'T'; 4000];
    c[..2000].fill(b'A');
    let q = [b'A'; 4000];
    let mut b = batch(&[]);
    b.pairs.push(Pair::new(5, b"A", b"T").unwrap());
    b.pairs.push(Pair::new(4, &q, &[b'T'; 4000]).unwrap());
    b.pairs.push(Pair::new(3, &q, &c).unwrap());
    b.pairs.push(Pair::new(2, &q, &q).unwrap());
    assert_eq!(sketch(&b.pairs[2]), 2);
    for m in [Method::Select25, Method::Select25Masked] {
        let plan = partition(m, &b);
        assert_eq!(plan.gpu, [0, 1, 2, 3]);
        let stats = serde_json::to_value(plan.screen).unwrap();
        assert_eq!(stats["weak"], 1);
        assert_eq!(stats["capped"], usize::from(m == Method::Select25));
    }
}

#[test]
fn selective_sketch_routes_hard_pairs_and_preserves_recovery_order() {
    let rows = fixture(&[0, 289, 380, 288]);
    let b = batch(&rows);
    assert!(matches!(sketch_hits(&b.pairs[1]), Some(6..=9)));
    for m in [
        Method::LengthSketch,
        Method::Select10,
        Method::Select25Masked,
    ] {
        let call = score(m, &b, cpu, &mut bounded).unwrap();
        assert_eq!(call.stages[0].indices, [0, 2]);
        assert_eq!(call.recovered, 1);
        call.verify(&cpu(false, &b).unwrap()).unwrap();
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
fn length_overlap_preserves_skewed_partitions_and_joins_before_recovery() {
    let direct = Pair::new(730, b"", &A[..288]).unwrap();
    let eligible = Pair::new(8, &A[..287], b"").unwrap();
    let miss = Pair::new(33, A, &[b'T'; 384]).unwrap();
    for pairs in [
        vec![],
        vec![direct],
        vec![eligible],
        vec![miss],
        vec![miss, direct],
        vec![eligible, direct, miss],
        vec![miss, direct, eligible],
    ] {
        let b = Batch::new(pairs).unwrap();
        let expected = |limit, sub: &Batch<'_>| {
            Ok(sub
                .pairs
                .iter()
                .map(|p| {
                    let cost = match p.id() {
                        730 => 289,
                        8 => 288,
                        33 => 384,
                        _ => unreachable!(),
                    };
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
        };
        let both = b.pairs.contains(&direct) && b.pairs.len() > 1;
        for method in [Method::LengthBypass, Method::LengthConcurrent] {
            let concurrent = both && method == Method::LengthConcurrent;
            let (tx, rx) = mpsc::channel();
            let (done, finished) = mpsc::channel();
            let call = score_prepared(
                method,
                &b,
                Prepared::Overlap,
                |recovering, sub| {
                    if recovering {
                        finished.try_recv().unwrap();
                        assert_eq!(sub.pairs, [miss]);
                    } else {
                        assert_eq!(sub.pairs, [direct]);
                        if concurrent {
                            rx.recv_timeout(Duration::from_secs(2)).unwrap();
                        }
                    }
                    expected(u32::MAX, sub)
                },
                &mut |limit, sub| {
                    assert!(!sub.pairs.is_empty());
                    assert!(!sub.pairs.contains(&direct));
                    assert_eq!(limit, 288);
                    tx.send(()).unwrap();
                    let raw = expected(limit, sub);
                    done.send(()).unwrap();
                    raw
                },
            )
            .unwrap();
            call.verify(&expected(u32::MAX, &b).unwrap()).unwrap();
            call.verify_partition(method, &b).unwrap();
            let timings = call.intervals.unwrap();
            assert_eq!(timings.scope.is_some(), concurrent);
            assert_eq!(timings.cpu.is_some(), b.pairs.contains(&direct));
            assert_eq!(timings.dispatch.is_some(), call.gpu_assigned > 0);
            assert_eq!(call.recovered, usize::from(b.pairs.contains(&miss)));
        }
    }
}

#[test]
#[cfg(all(feature = "gpu", feature = "wfa2"))]
fn excess_overlap_keeps_positions_and_recovers_only_raw_misses() {
    use crate::{bench::extension::Extension, cpu::CpuScorer, gpu::GpuScorer};
    let mut gpu = GpuScorer::with_extension_limit(Extension::TwoBit, 288).unwrap();
    let mut pool = CpuScorer::new(10).unwrap();
    let long = [b'A'; 6002];
    let frozen = Pair::new(71, b"A", &long).unwrap();
    let added = Pair::new(3, &long[..2001], b"A").unwrap();
    let edge = Pair::new(0, &A[..287], b"").unwrap();
    let miss = Pair::new(81, A, &[b'T'; 384]).unwrap();
    for pairs in [
        vec![edge],
        vec![added, frozen],
        vec![miss, added, edge, frozen],
        vec![miss, frozen, added],
    ] {
        let b = Batch::new(pairs).unwrap();
        let truth = CpuScorer::new(1).unwrap().score(&b).unwrap();
        for &method in Study::ExcessOverlap.methods() {
            let (route, minimum) = overlap_route(method);
            let Some(minimum) = minimum else { continue };
            let call = excess_overlap(method, &b, Prepared::Overlap, &mut pool, &mut gpu).unwrap();
            call.verify(&truth).unwrap();
            call.verify_partition(route, &b).unwrap();
            let expected = usize::from(b.pairs.contains(&frozen))
                + usize::from(minimum == 2000 && b.pairs.contains(&added));
            assert_eq!(
                serde_json::json!(call)["excess_attempts"]["excess"],
                expected
            );
            let misses = route != Method::Pool && b.pairs.contains(&miss);
            assert_eq!(call.raw_miss_ids(), if misses { vec![81] } else { vec![] });
            assert_eq!(
                call.intervals.unwrap().scope.is_some(),
                route == Method::LengthConcurrent && call.cpu_assigned > 0 && call.gpu_assigned > 0
            );
        }
    }
}

#[test]
fn length_overlap_drains_both_owners_on_error() {
    let b = Batch::new(vec![
        Pair::new(11, A, b"").unwrap(),
        Pair::new(19, A, A).unwrap(),
    ])
    .unwrap();
    for cpu_fails in [true, false] {
        let mut ran = [false; 2];
        let [left, right] = &mut ran;
        let result = score(
            Method::LengthConcurrent,
            &b,
            |retry, sub| {
                assert!(!retry);
                *left = true;
                if cpu_fails {
                    Err("cpu".into())
                } else {
                    cpu(false, sub)
                }
            },
            &mut |limit, sub| {
                *right = true;
                if cpu_fails {
                    bounded(limit, sub)
                } else {
                    Err("gpu".into())
                }
            },
        );
        assert_eq!(
            result.err().as_deref(),
            Some(if cpu_fails { "cpu" } else { "gpu" })
        );
        assert_eq!(ran, [true, true]);
    }
}

#[test]
fn synthetic_gap_control_preserves_5pct_background() {
    let inputs = super::super::Work::SyntheticGaps.inputs().unwrap();
    let (batch, checksum) = inputs.prepare().unwrap();
    let plan = partition(Method::LengthConcurrent, &batch);
    admit(&batch).unwrap();
    assert_eq!(plan.cpu, (0..8192).step_by(16).collect::<Vec<_>>());
    assert_eq!(plan.gpu.len(), 7680);
    assert_eq!(
        checksum,
        "5dd9514a8f89a538c1e18ea3986841a89937c17c3cfd816e555b7f0d92609849"
    );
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
