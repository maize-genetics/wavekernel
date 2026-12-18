mod common;
#[path = "common/development.rs"]
mod development;

use common::{cost, fixtures};
use wavekernel::cpu::{CpuError, CpuPolicy, CpuScorer};
use wavekernel::{Batch, InputError, Pair, PairResult, Score, Side, minimum_ids, rank::Ranker};

#[test]
fn hand_scores_in_input_order() {
    let mut pairs = Vec::new();
    let mut expected = Vec::new();
    for [id, a, b, value, _] in fixtures(include_str!("../testdata/golden/scores.tsv")) {
        let id = id.parse().unwrap();
        pairs.push(Pair::new(id, a.as_bytes(), b.as_bytes()).unwrap());
        expected.push(PairResult {
            id,
            score: Score::Complete(value.parse().unwrap()),
        });
    }
    let batch = Batch::new(pairs).unwrap();
    for workers in [1, 4] {
        let mut cpu = CpuScorer::new(workers).unwrap();
        assert_eq!(cpu.score(&batch).unwrap(), expected);
    }
}

#[test]
fn reusable_workers_agree_with_independent_dp() {
    // Every A/C string of length 0..=5, including all unequal length pairs.
    let words: Vec<Vec<u8>> = (1..64u32)
        .map(|n| {
            (0..n.ilog2())
                .map(|i| b"AC"[((n >> i) & 1) as usize])
                .collect()
        })
        .collect();
    let mut pairs = vec![];
    let mut expected = vec![];
    for a in &words {
        for b in &words {
            let id = u32::MAX - pairs.len() as u32;
            let pair = Pair::new(id, a, b).unwrap();
            let optimum = cost(a, b);
            let d = a.len().abs_diff(b.len()) as u32;
            assert_eq!(
                wavekernel::bench::adaptive::certified_gap(&pair),
                (d > 0 && optimum == d + 1).then_some(optimum)
            );
            pairs.push(pair);
            expected.push(PairResult {
                id,
                score: Score::Complete(optimum),
            });
        }
    }
    let batch = Batch::new(pairs).unwrap();
    let a = [b'A'; 1000];
    let b = [b'T'; 1000];
    let small = Batch::new(vec![
        Pair::new(9, &a, &b).unwrap(),
        Pair::new(2, &a[..150], &a[..150]).unwrap(),
    ])
    .unwrap();
    for workers in [1, 3] {
        let mut cpu = CpuScorer::new(workers).unwrap();
        assert_eq!(cpu.score(&batch).unwrap(), expected);
        let scores = cpu.score(&small).unwrap();
        assert_eq!(scores[0].score, Score::Complete(1000));
        assert_eq!(scores[1].score, Score::Complete(0));
        assert!(cpu.score(&Batch::new(vec![]).unwrap()).unwrap().is_empty());
        assert_eq!(cpu.score(&batch).unwrap(), expected);
    }
}

#[test]
fn long_offsets_and_terminal_gaps_survive_worker_reuse() {
    let a = b"ACGT".repeat(25_000);
    let mut edited = a.clone();
    for i in [65_535, 65_536, 99_999] {
        edited[i] = if a[i] == b'A' { b'C' } else { b'A' };
    }
    let gap = [&a[..70_000], &a[70_289..]].concat();
    let mut bad = a.clone();
    bad[99_999] = b'N';
    assert_eq!(
        Pair::new(42, &a, &bad),
        Err(InputError::InvalidBase {
            id: 42,
            side: Side::Candidate,
            offset: 99_999,
            byte: b'N',
        })
    );
    let sample = Pair::new(9, &a, &gap).unwrap();
    assert!(matches!(
        Batch::new(vec![sample, sample]),
        Err(InputError::DuplicateId(9))
    ));

    // Three mismatches cannot be improved by an opposing pair of gaps (>=4).
    // For a single gap the length lower bound meets the planted upper bound.
    let cases: &[(&[u8], &[u8], u32)] = &[
        (&a, &a, 0),
        (b"", b"G", cost(b"", b"G")),
        (&a, &edited, 3),
        (&a, &gap, 290),
        (b"GTTAC", b"GAC", cost(b"GTTAC", b"GAC")),
        (&a, &a[287..], 288),
        (&a, &a[..99_999], 2),
        (b"", b"", 0),
        (&a, &gap, 290),
    ];
    for workers in [1, 4, 10] {
        let mut cpu = CpuScorer::new(workers).unwrap();
        for swapped in [false, true, false] {
            let mut pairs = Vec::new();
            let mut expected = Vec::new();
            for (i, &(x, y, value)) in cases.iter().enumerate() {
                let id = u32::MAX - i as u32;
                let (x, y) = if swapped { (y, x) } else { (x, y) };
                pairs.push(Pair::new(id, x, y).unwrap());
                expected.push(PairResult {
                    id,
                    score: Score::Complete(value),
                });
            }
            if swapped {
                pairs.rotate_left(3);
                expected.rotate_left(3);
            }
            assert_eq!(cpu.score(&Batch::new(pairs).unwrap()).unwrap(), expected);
        }
    }
}

#[test]
fn invalid_worker_count_is_not_a_default() {
    assert!(matches!(CpuScorer::new(0), Err(CpuError::Workers(0))));
}

#[test]
fn policies_preserve_order_across_batches_and_independent_scorers() {
    let long = vec![b'T'; 6005];
    let first = Batch::new(vec![
        Pair::new(u32::MAX, b"ACGT", &long).unwrap(),
        Pair::new(0, b"", b"").unwrap(),
        Pair::new(71, &long[..2004], b"ACGT").unwrap(),
        Pair::new(8, b"AC", b"AG").unwrap(),
    ])
    .unwrap();
    let second = Batch::new(vec![
        Pair::new(8, b"", &long[..2000]).unwrap(),
        Pair::new(0, b"AG", b"").unwrap(),
    ])
    .unwrap();
    let mut inline = CpuScorer::new(1).unwrap();
    let mut pool = CpuScorer::new(3).unwrap();
    let mut other = CpuScorer::new(2).unwrap();
    let empty = Batch::new(vec![]).unwrap();
    for batch in [&first, &empty, &second, &first] {
        let expected = inline.score(batch).unwrap();
        for policy in [
            CpuPolicy::Excess2000,
            CpuPolicy::Excess6001,
            CpuPolicy::Wfa2,
        ] {
            for cpu in [&mut inline, &mut pool, &mut other] {
                assert_eq!(cpu.score_with_policy(batch, policy).unwrap(), expected);
            }
        }
        assert_eq!(pool.score(batch).unwrap(), expected);
    }
}

#[test]
fn minimum_only_recovers_ties_and_rejects_invalid_groups() {
    let mut ranker = Ranker::new().unwrap();
    assert!(ranker.fixed(&Batch::new(vec![]).unwrap(), 1).is_err());
    let seed = Pair::new(10, b"AAAA", b"TTTT").unwrap();
    let mixed = Batch::new(vec![seed, Pair::new(5, b"TTTT", b"TTTT").unwrap()]).unwrap();
    assert!(ranker.fixed(&mixed, 1).is_err());

    let group = Batch::new(vec![
        seed,
        Pair::new(91, b"AAAA", b"AAA").unwrap(),
        Pair::new(5, b"AAAA", b"AATT").unwrap(),
    ])
    .unwrap();
    let scores = CpuScorer::new(1).unwrap().score(&group).unwrap();
    for limit in [1, 2] {
        let best = ranker.fixed(&group, limit).unwrap();
        assert_eq!(best.cost, 2);
        assert_eq!(best.ids, [91, 5]);
        assert_eq!(best.ids, minimum_ids(&scores).unwrap());
        assert_eq!(best.work.recovered, if limit == 1 { 2 } else { 0 });
    }
}

#[test]
fn development_self_and_natural_edits() {
    let (pairs, expected) =
        development::controls(include_str!("../testdata/golden/maize/manifest.tsv"));
    let batch = Batch::new(pairs).unwrap();
    for workers in [1, 4] {
        assert_eq!(
            CpuScorer::new(workers).unwrap().score(&batch).unwrap(),
            expected
        );
    }
}
