mod common;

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
            pairs.push(Pair::new(id, a, b).unwrap());
            expected.push(PairResult {
                id,
                score: Score::Complete(cost(a, b)),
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

// Recognize single edits directly, without using any aligner to pick controls.
fn one_edit(a: &[u8], b: &[u8]) -> Option<u32> {
    if a.len() == b.len() {
        return (a.iter().zip(b).filter(|(x, y)| x != y).count() == 1).then_some(1);
    }
    let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
    let gap = long.len() - short.len();
    let prefix = short.iter().zip(long).take_while(|(x, y)| x == y).count();
    (short[prefix..] == long[prefix + gap..]).then_some(gap as u32 + 1)
}

#[test]
fn development_self_and_natural_edits() {
    let mut pairs = vec![];
    let mut expected = vec![];
    let mut substitutions = 0;
    let mut gaps = 0;
    for row in include_str!("../testdata/golden/maize/manifest.tsv")
        .lines()
        .skip(1)
    {
        if !row.starts_with("wavekernel-maize-v1\tdevelopment\t") {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        assert!((1..=8).contains(&fields[5].parse::<u8>().unwrap()));
        let (a, b) = (fields[10].as_bytes(), fields[18].as_bytes());
        let mut add = |candidate, value| {
            let id = pairs.len() as u32;
            pairs.push(Pair::new(id, a, candidate).unwrap());
            expected.push(PairResult {
                id,
                score: Score::Complete(value),
            });
        };
        add(a, 0);
        if let Some(value) = one_edit(a, b) {
            add(b, value);
            if value == 1 {
                substitutions += 1;
            } else {
                gaps += 1;
            }
        }
    }
    assert_eq!(pairs.len() - substitutions - gaps, 320);
    assert!(substitutions > 0 && gaps > 0);
    println!("development: {substitutions} substitutions, {gaps} isolated gaps");
    let batch = Batch::new(pairs).unwrap();
    for workers in [1, 4] {
        assert_eq!(
            CpuScorer::new(workers).unwrap().score(&batch).unwrap(),
            expected
        );
    }
}
