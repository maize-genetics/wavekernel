//! P1C: exact score-only wavefront indexed by cost minus diagonal.
//! See docs/handoffs/excess-wavefront.md for the endpoint and band proofs.
use super::*;

// Restrict the experiment to the measured regime, never to IDs or known scores.
pub(crate) fn eligible(pair: &Pair<'_>) -> bool {
    let (a, b) = (pair.query().len(), pair.candidate().len());
    (6001..=10_000).contains(&a.abs_diff(b)) && a.max(b) <= 14_000
}

pub(super) fn score(pair: &Pair<'_>) -> Result<PairResult, CpuError> {
    if !eligible(pair) {
        return score_on_worker(pair);
    }
    Ok(PairResult {
        id: pair.id(),
        score: Score::Complete(cost(pair.query(), pair.candidate())),
    })
}

// An unreachable predecessor must stay unreachable after advancing one base.
fn advance(i: i32) -> i32 {
    if i < 0 { -1 } else { i + 1 }
}

fn cost(a: &[u8], b: &[u8]) -> u32 {
    let (a, b) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let d = b.len() - a.len();
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if prefix == a.len() {
        return (d + usize::from(d != 0)) as u32;
    }

    // Substituting the shared length and paying one terminal gap bounds
    // excess by B. Each deletion costs at least two excess units, even
    // inside an open gap. Hence -B/2 <= k <= d+B/2 on any optimal path.
    let bound = a.len() + usize::from(d != 0);
    let pad = bound / 2;
    let origin = pad + 1;
    let goal = origin + d;
    let last = goal + pad;
    let row = || vec![-1i32; last + 2]; // unreachable guards on both sides
    let mut matches = [row(), row(), row(), row()];
    let mut deletes = [row(), row()];
    matches[0][origin] = prefix as i32;

    // At (i,j), k=j-i. Reweight each edge by subtracting its change in k.
    // Insertion opens for 1 and extends for 0; deletion opens for 3 and
    // extends for 2. A substitution still costs 1. Sweep increasing k to
    // propagate same-layer insertions; do not extend matches in gap states.
    for e in 1..=bound {
        let [prev, _, third, next] = &mut matches;
        let del = &mut deletes[e % 2];
        let mut ins = -1;
        for x in origin - e / 2..=last {
            ins = ins.max(prev[x - 1]);
            // del[x+1] still belongs to layer e-2.
            del[x] = advance(third[x + 1].max(del[x + 1]));
            let mut i = advance(prev[x]).max(ins).max(del[x]);
            if i >= 0 {
                let k = x as i32 - origin as i32;
                // Outside the rectangle allow paid steps but no free matches.
                while (i as usize) < a.len() && b.get((i + k) as usize) == Some(&a[i as usize]) {
                    i += 1;
                }
            }
            next[x] = i;
        }
        if next[goal] >= a.len() as i32 {
            return (d + e) as u32;
        }
        matches.rotate_right(1);
    }
    unreachable!("a full substitution plus terminal gap path fits the bound")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference;

    #[test]
    fn exhaustive_against_independent_final_gap_dp() {
        let words: Vec<Vec<_>> = (1..128u32)
            .map(|n| {
                (0..n.ilog2())
                    .map(|i| b"AC"[((n >> i) & 1) as usize])
                    .collect()
            })
            .collect();
        for a in &words {
            for b in &words {
                assert_eq!(cost(a, b), reference::cost(a, b), "{a:?} vs {b:?}");
            }
        }
        for [_, a, b, expected, _] in
            reference::fixtures(include_str!("../../testdata/golden/scores.tsv"))
        {
            assert_eq!(
                cost(a.as_bytes(), b.as_bytes()),
                expected.parse::<u32>().unwrap()
            );
        }
    }

    #[test]
    fn divergent_and_repetitive_intact_windows_match_wfa2() {
        let mut aligner = Aligner::new().unwrap();
        let mut seed = 17_u32;
        let mut word = |len| {
            (0..len)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    b"ACGT"[(seed >> 30) as usize]
                })
                .collect::<Vec<_>>()
        };
        for n in 1..=128 {
            let a = word(n);
            for b in [word(n), word(2 * n), vec![b'A'; n + 3], b"AC".repeat(n)] {
                let p = Pair::new(42, &a, &b).unwrap();
                assert_eq!(
                    Score::Complete(cost(&a, &b)),
                    aligner.align(&p).unwrap().score
                );
            }
        }
    }

    #[test]
    fn routing_and_wfa2_agree_in_both_directions() {
        let mut aligner = Aligner::new().unwrap();
        for d in [6000, 6001, 10_000, 10_001] {
            let a = b"ACGTACGTTGCA";
            let mut b = b"ACGTA".to_vec();
            b.extend(std::iter::repeat_n(b'T', d));
            b.extend_from_slice(b"CGTAGCA");
            for (q, c) in [(a.as_slice(), b.as_slice()), (b.as_slice(), a.as_slice())] {
                let p = Pair::new(u32::MAX, q, c).unwrap();
                assert_eq!(eligible(&p), matches!(d, 6001 | 10_000));
                assert_eq!(score(&p).unwrap(), aligner.align(&p).unwrap());
            }
        }
        let a = vec![b'A'; 4001];
        let b = vec![b'A'; 14_001];
        assert!(!eligible(&Pair::new(0, &a, &b).unwrap()));
    }
}
