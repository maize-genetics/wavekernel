use crate::Pair;

pub(super) enum Reduction<'a> {
    Direct(u32),
    Certified(u32),
    Residual(Pair<'a>),
}

// Matches at the boundary can be kept in an optimum. If the path opens
// with a gap, slide its first diagonal before that gap: it now matches,
// with no extra opening. Adjacent opposite gaps are dominated by diagonals.
// Reverse the argument for the suffix; never trim an overlapping base twice.
fn trim<'a>(pair: Pair<'a>) -> Pair<'a> {
    let (a, b) = (pair.query(), pair.candidate());
    let left = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[left..], &b[left..]);
    let right = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    Pair {
        id: pair.id(),
        query: &a[..a.len() - right],
        candidate: &b[..b.len() - right],
    }
}

// Upper bound: best alignment restricted to one contiguous gap plus
// substitutions. Moving the gap right changes just one aligned column.
fn one_gap(a: &[u8], b: &[u8]) -> usize {
    let delta = b.len() - a.len();
    let shifted = &b[delta..];
    let mut mismatches = a.iter().zip(shifted).filter(|(x, y)| x != y).count();
    let mut best = mismatches;
    for i in 0..a.len() {
        mismatches -= usize::from(a[i] != shifted[i]);
        mismatches += usize::from(a[i] != b[i]);
        best = best.min(mismatches);
    }
    delta + 1 + best
}

const K: usize = 9;
const WORDS: usize = 1 << (2 * K);

fn kmers(bases: &[u8]) -> impl Iterator<Item = usize> + '_ {
    let mut code = 0;
    bases
        .iter()
        .map(move |base| {
            // Bits 1 and 2 distinguish validated ASCII A, C, G and T.
            code = ((code << 2) | ((usize::from(*base) >> 1) & 3)) & (WORDS - 1);
            code
        })
        .skip(K - 1)
}

// With a shorter than b, cost = delta + 2*deleted_bases + gap_opens
// + mismatches. Each disjoint word in a absent from b needs at least
// one deletion, substitution or strictly internal insertion opening.
// No event can witness two such words. This is a bound, not a score.
fn lower_bound(a: &[u8], b: &[u8]) -> usize {
    let mut seen = [0u64; WORDS / 64];
    for word in kmers(b) {
        seen[word / 64] |= 1 << (word % 64);
    }
    let mut next = 0;
    let mut absent = 0;
    for (i, word) in kmers(a).enumerate() {
        if i >= next && seen[word / 64] & (1 << (word % 64)) == 0 {
            absent += 1;
            next = i + K;
        }
    }
    b.len() - a.len() + absent.max(1)
}

pub(super) fn reduce(pair: Pair<'_>) -> Reduction<'_> {
    let residual = trim(pair);
    let (mut a, mut b) = (residual.query(), residual.candidate());
    if a.len() > b.len() {
        std::mem::swap(&mut a, &mut b);
    }
    if a.is_empty() {
        return Reduction::Direct((b.len() + usize::from(!b.is_empty())) as u32);
    }
    // Only pay for the word index on structural-sized length differences.
    // Use the full flanks for the bound to retain context around edge SNPs.
    if b.len() - a.len() >= 50 {
        let upper = one_gap(a, b);
        let (x, y) = (pair.query(), pair.candidate());
        let lower = if x.len() < y.len() {
            lower_bound(x, y)
        } else {
            lower_bound(y, x)
        };
        if upper == lower {
            return Reduction::Certified(upper as u32);
        }
    }
    Reduction::Residual(residual)
}

#[cfg(test)]
#[path = "../../../tests/common/mod.rs"]
mod reference;

#[cfg(test)]
mod tests {
    use super::*;

    fn check_dp(a: &[u8], b: &[u8]) {
        let p = Pair::new(42, a, b).unwrap();
        let actual = match reduce(p) {
            Reduction::Direct(c) | Reduction::Certified(c) => c,
            Reduction::Residual(r) => reference::cost(r.query(), r.candidate()),
        };
        assert_eq!(actual, reference::cost(a, b), "{p:?}");
    }

    #[test]
    fn exhaustive_short_inputs_and_off_center_gaps_match_independent_dp() {
        let words: Vec<Vec<_>> = (1..64u32)
            .map(|n| {
                (0..n.ilog2())
                    .map(|i| b"AC"[((n >> i) & 1) as usize])
                    .collect()
            })
            .collect();
        for a in &words {
            for b in &words {
                check_dp(a, b);
            }
        }
        for [_, a, b, _, _] in
            reference::fixtures(include_str!("../../../testdata/golden/scores.tsv"))
        {
            check_dp(a.as_bytes(), b.as_bytes());
        }
        let a = b"AGGCAGTCGACCTAATGTCGGATTACCG";
        for at in [0, 1, 4, 13, 23, a.len()] {
            let mut b = a.to_vec();
            b[2] = b'A';
            b[24] = b'G';
            b.splice(at..at, [b'C'; 50]);
            check_dp(a, &b);
            check_dp(&b, a);
        }
    }

    #[test]
    fn terminal_repeats_empty_and_reversed_gaps() {
        for (a, b, cost) in [
            ("", "", 0),
            ("AAAA", "AAAA", 0),
            ("", "A", 2),
            ("AAAAA", "AAA", 3),
            ("ACGT", "TTACGT", 3),
            ("ACGT", "ACGTTT", 3),
            ("ACGT", "ACTTTGT", 4),
        ] {
            let p = Pair::new(77, a.as_bytes(), b.as_bytes()).unwrap();
            assert!(matches!(reduce(p), Reduction::Direct(c) if c == cost));
        }
    }

    #[test]
    fn never_certify_an_unproven_single_gap() {
        let a = b"AAAAAAAAAACCCCCCCCCCGGGGGGGGGG";
        let b = [&a[..10], &[b'T'; 30], &a[10..20], &[b'T'; 30], &a[20..]].concat();
        assert!(one_gap(a, &b) > 62);
        let p = Pair::new(77, a, &b).unwrap();
        let Reduction::Residual(r) = reduce(p) else {
            panic!("two gaps require WFA")
        };
        assert_eq!((r.id(), r.query().len(), r.candidate().len()), (77, 10, 70));
    }

    #[cfg(feature = "wfa2")]
    #[test]
    fn check_bounds_and_trim_against_unrestricted_wfa2() {
        use crate::{Score, cpu::Aligner};
        let mut aligner = Aligner::new().unwrap();
        let mut certified = 0;
        for gap in [0, 1, 50, -50, 300, -300] {
            let case = super::super::Case {
                pairs: 64,
                background_pct: 1,
                gap: Some(gap),
            };
            for (a, b) in case.inputs(123).0 {
                let p = Pair::new(17, &a, &b).unwrap();
                let Score::Complete(cost) = aligner.align(&p).unwrap().score else {
                    unreachable!()
                };
                assert_eq!(
                    aligner.align(&trim(p)).unwrap().score,
                    Score::Complete(cost)
                );
                if gap != 0 {
                    let (x, y) = if gap > 0 { (&a, &b) } else { (&b, &a) };
                    assert!(lower_bound(x, y) <= cost as usize);
                    assert!(one_gap(x, y) >= cost as usize);
                }
                if let Reduction::Certified(c) = reduce(p) {
                    assert_eq!(c, cost);
                    certified += 1;
                }
            }
        }
        assert!(certified > 0);
    }
}
