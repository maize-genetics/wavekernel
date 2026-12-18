mod common;
#[path = "common/development.rs"]
mod development;

use common::{cost, fixtures};
use wavekernel::cpu::{CpuError, CpuScorer};
use wavekernel::{Batch, Pair, PairResult, Score};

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
fn invalid_worker_count_is_not_a_default() {
    assert!(matches!(CpuScorer::new(0), Err(CpuError::Workers(0))));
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
