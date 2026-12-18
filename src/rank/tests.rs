use super::*;
use crate::{cpu::CpuScorer, minimum_ids};

fn check(cpu: &mut CpuScorer, ranker: &mut Ranker, pairs: Vec<Pair>, limit: u32) {
    let group = Batch::new(pairs).unwrap();
    let oracle = cpu.score(&group).unwrap();
    let ids = minimum_ids(&oracle).unwrap();
    let costs: Vec<_> = oracle
        .iter()
        .map(|r| match r.score {
            Score::Complete(c) => c,
            Score::OverLimit => panic!("incomplete oracle"),
        })
        .collect();
    // Also check every bounded status, including non-winning candidates.
    for (pair, &cost) in group.pairs.iter().zip(&costs) {
        let expected = if cost <= limit {
            Score::Complete(cost)
        } else {
            Score::OverLimit
        };
        assert_eq!(ranker.0.bounded(pair, limit).unwrap().score, expected);
    }
    for result in [ranker.running(&group), ranker.fixed(&group, limit)] {
        let best = result.unwrap();
        assert_eq!(best.cost, *costs.iter().min().unwrap());
        assert_eq!(best.ids, ids);
        assert_eq!(1 + best.work.length_skips + best.work.attempts, costs.len());
        assert!(best.work.recovered <= best.work.misses);
    }
}

#[test]
fn exhaustive_binary_groups_and_random_permutations() {
    let mut cpu = CpuScorer::new(1).unwrap();
    let mut ranker = Ranker::new().unwrap();
    let words: Vec<Vec<_>> = (1..16u32)
        .map(|n| {
            (0..n.ilog2())
                .map(|i| b"AC"[(n >> i & 1) as usize])
                .collect()
        })
        .collect();
    for q in &words {
        for a in &words {
            for b in &words {
                for limit in 0..=4 {
                    check(
                        &mut cpu,
                        &mut ranker,
                        vec![
                            Pair::new(u32::MAX, q, a).unwrap(),
                            Pair::new(0, q, b).unwrap(),
                        ],
                        limit,
                    );
                }
            }
        }
    }
    let mut state = 0x574b_3236u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    for _ in 0..256 {
        let strings: Vec<Vec<_>> = (0..2 + next() % 10)
            .map(|_| {
                (0..next() % 100)
                    .map(|_| b"ACGT"[(next() % 4) as usize])
                    .collect()
            })
            .collect();
        let mut pairs: Vec<_> = strings[1..]
            .iter()
            .enumerate()
            .map(|(i, s)| Pair::new(77 - i as u32, &strings[0], s).unwrap())
            .collect();
        let limit = next() % 100;
        check(&mut cpu, &mut ranker, pairs.clone(), limit);
        pairs.reverse();
        check(&mut cpu, &mut ranker, pairs, limit);
    }
}

#[test]
fn equality_late_ties_and_misses() {
    let mut ranker = Ranker::new().unwrap();
    let group = |candidates: &[&'static [u8]]| {
        Batch::new(
            candidates
                .iter()
                .enumerate()
                .map(|(i, s)| Pair::new(90 - i as u32, b"AAAA", s).unwrap())
                .collect(),
        )
        .unwrap()
    };
    let g = group(&[b"TTAA", b"AAA", b"AA", b"AATT"]);
    let best = ranker.fixed(&g, 1).unwrap();
    assert_eq!(best.ids, [90, 89, 87]); // d+1 == incumbent; S+1 ties
    assert_eq!(
        best.work,
        Work {
            length_skips: 1,
            attempts: 2,
            misses: 2,
            recovered: 2
        }
    );
    let g = group(&[b"TTTT", b"ATTT", b"AATT", b"AAAT", b"TAAA"]);
    let best = ranker.fixed(&g, 2).unwrap();
    assert_eq!(best.ids, [87, 86]);
    assert_eq!(best.work.misses, 1);
    assert_eq!(best.work.recovered, 0);
    let g = group(&[b"AAAA", b"TTTT", b"AAAA", b"AAA"]);
    assert_eq!(ranker.running(&g).unwrap().ids, [90, 88]);
    assert_eq!(ranker.fixed(&g, 0).unwrap().ids, [90, 88]);
}

#[test]
fn invalid_groups_and_device_errors_abort() {
    let mut ranker = Ranker::new().unwrap();
    assert!(ranker.running(&Batch::new(vec![]).unwrap()).is_err());
    let pair = Pair::new(1, b"A", b"T").unwrap();
    let mixed = Batch::new(vec![pair, Pair::new(2, b"C", b"T").unwrap()]).unwrap();
    assert!(ranker.fixed(&mixed, 2).is_err());
    let valid = Batch::new(vec![pair, Pair::new(2, b"A", b"T").unwrap()]).unwrap();
    let err = ranker
        .batch(&valid, 0, |_, _| Err("device lost".into()))
        .unwrap_err();
    assert_eq!(err.to_string(), "device lost");
}

#[test]
fn grouped_ranking_restores_local_ids_and_recovers_only_ambiguous_groups() {
    let query = [b'A'; 128];
    let candidates = [70, 65, 64, 63, 66].map(|n| {
        let mut c = query;
        c[..n].fill(b'T');
        c
    });
    let group = |indices: &[usize]| {
        Batch::new(
            indices
                .iter()
                .enumerate()
                .map(|(i, &j)| Pair::new(u32::MAX - i as u32, &query, &candidates[j]).unwrap())
                .collect(),
        )
        .unwrap()
    };
    let groups = [
        group(&[0, 1, 4, 1]),    // all miss, late tie at 65
        group(&[0, 1, 2, 3, 3]), // completion dismisses earlier miss
        group(&[2, 1, 4]),       // seed alone rules out all misses
        group(&[1]),
        group(&[2, 2, 2]),
        Batch::new(vec![
            Pair::new(9, b"AAAA", b"TTAA").unwrap(),
            Pair::new(1, b"AAAA", b"AAA").unwrap(),
            Pair::new(2, b"AAAA", b"AA").unwrap(),
        ])
        .unwrap(),
    ];
    let mut ranker = Ranker::new().unwrap();
    let mut cpu = Aligner::new().unwrap();
    let result = ranker
        .grouped(&groups, 64, |b| {
            assert_eq!(b.pairs.len(), 12);
            Ok(b.score_with(|pairs| pairs.iter().map(|p| cpu.bounded(p, 64)).collect())?)
        })
        .unwrap();
    assert_eq!(result.raw_gpu.len(), 12);
    assert_eq!(result.minima[0].work.recovered, 3);
    assert_eq!(result.minima[0].ids, [u32::MAX - 1, u32::MAX - 3]);
    assert!(result.minima[1..].iter().all(|m| m.work.recovered == 0));
    assert_eq!(result.minima[5].ids, [9, 1]);
    for (g, best) in groups.iter().zip(result.minima) {
        assert_eq!(best, ranker.fixed(g, 64).unwrap());
        assert_eq!(best.ids, ranker.exhaustive(g).unwrap().ids);
    }
}

#[test]
fn grouped_empty_submissions_and_failures() {
    let mut ranker = Ranker::new().unwrap();
    let a = Pair::new(9, b"", b"").unwrap();
    let b = Pair::new(3, b"", b"T").unwrap();
    let mixed = Batch::new(vec![a, Pair::new(3, b"A", b"T").unwrap()]).unwrap();
    assert!(
        ranker
            .grouped(&[], 64, |_| unreachable!())
            .unwrap()
            .minima
            .is_empty()
    );
    let skipped = Batch::new(vec![a, b]).unwrap();
    let answer = ranker.grouped(&[skipped], 64, |_| unreachable!()).unwrap();
    assert_eq!(answer.minima[0].work.length_skips, 1);
    let valid = || Batch::new(vec![b, a]).unwrap();
    for bad in [mixed, Batch::new(vec![]).unwrap()] {
        assert!(
            ranker
                .grouped(&[valid(), bad], 64, |_| unreachable!())
                .is_err()
        );
    }
    let err = ranker
        .grouped(&[valid()], 64, |_| Err("device lost".into()))
        .unwrap_err();
    assert_eq!(err.to_string(), "device lost");
    for raw in [
        vec![],
        vec![PairResult {
            id: 9,
            score: Score::OverLimit,
        }],
        vec![PairResult {
            id: 0,
            score: Score::Complete(65),
        }],
    ] {
        assert!(ranker.grouped(&[valid()], 64, |_| Ok(raw)).is_err());
    }
}
