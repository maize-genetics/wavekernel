use std::convert::Infallible;
use wavekernel::{Batch, BatchError, InputError, Pair, PairResult, Score, Side, minimum_ids};

// Tiny independent global DP: enumerate every possible final gap length
// instead of implementing a wavefront or tracking affine gap states.
fn cost(a: &[u8], b: &[u8]) -> u32 {
    let mut dp = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            if i == 0 && j == 0 {
                continue;
            }
            let mut best = usize::MAX;
            if i > 0 && j > 0 {
                best = dp[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]);
            }
            for k in 1..=i {
                best = best.min(dp[i - k][j] + 1 + k);
            }
            for k in 1..=j {
                best = best.min(dp[i][j - k] + 1 + k);
            }
            dp[i][j] = best;
        }
    }
    dp[a.len()][b.len()].try_into().unwrap()
}

fn oracle(pairs: &[Pair]) -> Result<Vec<PairResult>, Infallible> {
    Ok(pairs
        .iter()
        .map(|pair| PairResult {
            id: pair.id(),
            score: Score::Complete(cost(pair.query(), pair.candidate())),
        })
        .collect())
}

fn reverse_complement(bases: &[u8]) -> Vec<u8> {
    bases
        .iter()
        .rev()
        .map(|base| match base {
            b'A' => b'T',
            b'C' => b'G',
            b'G' => b'C',
            b'T' => b'A',
            _ => unreachable!(),
        })
        .collect()
}

fn fixtures(tsv: &str) -> impl Iterator<Item = [&str; 5]> {
    let mut rows = tsv.lines().skip(1).peekable();
    assert!(rows.peek().is_some(), "empty fixture file");
    rows.map(|row| row.split('\t').collect::<Vec<_>>().try_into().unwrap())
}

#[test]
fn hand_scores_preserve_order_and_orientation_symmetries() {
    let mut pairs = Vec::new();
    let mut expected = Vec::new();
    for [id, query, candidate, value, _derivation] in
        fixtures(include_str!("../testdata/golden/scores.tsv"))
    {
        let id = id.parse().unwrap();
        let value = value.parse().unwrap();
        let a = query.as_bytes();
        let b = candidate.as_bytes();
        pairs.push(Pair::new(id, a, b).unwrap());
        expected.push(PairResult {
            id,
            score: Score::Complete(value),
        });
        assert_eq!(cost(b, a), value, "swapped pair {id}");
        assert_eq!(
            cost(&reverse_complement(a), &reverse_complement(b)),
            value,
            "reverse-complemented pair {id}"
        );
    }
    let batch = Batch::new(pairs).unwrap();
    assert_eq!(batch.score_with(oracle).unwrap(), expected);
}

#[test]
fn invalid_bases_are_not_normalized_or_treated_as_wildcards() {
    for [id, query, candidate, side, offset] in
        fixtures(include_str!("../testdata/golden/invalid.tsv"))
    {
        let id = id.parse().unwrap();
        let offset = offset.parse().unwrap();
        let (side, sequence) = match side {
            "query" => (Side::Query, query),
            "candidate" => (Side::Candidate, candidate),
            _ => panic!("unknown side: {side}"),
        };
        assert_eq!(
            Pair::new(id, query.as_bytes(), candidate.as_bytes()),
            Err(InputError::InvalidBase {
                id,
                side,
                offset,
                byte: sequence.as_bytes()[offset],
            })
        );
    }
}

#[test]
fn duplicate_ids_are_rejected_even_for_distinct_sequences() {
    let a = Pair::new(5, b"AC", b"T").unwrap();
    let b = Pair::new(5, b"A", b"C").unwrap();
    assert_eq!(
        Batch::new(vec![a, b]).unwrap_err(),
        InputError::DuplicateId(5)
    );
}

#[test]
fn empty_batch_skips_dispatch() {
    let batch = Batch::new(vec![]).unwrap();
    let results = batch.score_with(|_| Err("unexpected dispatch")).unwrap();
    assert!(results.is_empty());
    assert_eq!(minimum_ids(&results), Some(vec![]));
}

fn two_pairs() -> Batch<'static> {
    Batch::new(vec![
        Pair::new(91, b"AC", b"A").unwrap(),
        Pair::new(10, b"AC", b"").unwrap(),
    ])
    .unwrap()
}

#[test]
fn capacity_is_not_a_cost_or_a_backend_failure() {
    let batch = two_pairs();
    let results = batch
        .score_with(|pairs| {
            let mut results = oracle(pairs)?;
            for result in &mut results {
                if matches!(result.score, Score::Complete(cost) if cost > 2) {
                    result.score = Score::OverLimit;
                }
            }
            Ok::<_, Infallible>(results)
        })
        .unwrap();
    assert_eq!(results[0].score, Score::Complete(2));
    assert_eq!(results[1].score, Score::OverLimit);
    assert_eq!(minimum_ids(&results), None);
    assert_eq!(
        batch.score_with(|_| Err("device lost")),
        Err(BatchError::Backend("device lost"))
    );
}

#[test]
fn malformed_backend_responses_abort_the_batch() {
    let batch = two_pairs();
    assert_eq!(
        batch.score_with(|_| Ok::<_, Infallible>(vec![])),
        Err(BatchError::ResultCount {
            expected: 2,
            actual: 0,
        })
    );
    assert_eq!(
        batch.score_with(|pairs| {
            let mut results = oracle(pairs)?;
            results.reverse();
            Ok::<_, Infallible>(results)
        }),
        Err(BatchError::UnexpectedId {
            index: 0,
            expected: 91,
            actual: 10,
        })
    );
}

#[test]
fn every_permutation_retains_all_tied_minima() {
    let a = Pair::new(8, b"ACGT", b"ACCT").unwrap();
    let b = Pair::new(3, b"ACGT", b"TCGT").unwrap();
    let c = Pair::new(1, b"ACGT", b"AC").unwrap();
    for pairs in [
        [a, b, c],
        [a, c, b],
        [b, a, c],
        [b, c, a],
        [c, a, b],
        [c, b, a],
    ] {
        let batch = Batch::new(pairs.into()).unwrap();
        let expected: Vec<_> = pairs.iter().filter(|p| **p != c).map(Pair::id).collect();
        assert_eq!(
            minimum_ids(&batch.score_with(oracle).unwrap()),
            Some(expected)
        );
    }
}
