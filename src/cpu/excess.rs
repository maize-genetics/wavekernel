//! P1C: exact score-only wavefront indexed by cost minus diagonal.
//! See docs/handoffs/epic-3/02-exact-alignment/P1C-excess-wavefront.md for the endpoint and band proofs.
use super::*;

#[cfg(test)]
mod long;
#[cfg(test)]
pub(crate) mod p3;
#[cfg(test)]
mod tiled;
#[cfg(all(test, feature = "gpu"))]
pub(crate) use tiled::check_long;

// Shared length-only admission for public policies and benchmark arms.
pub(crate) fn eligible(pair: &Pair<'_>) -> bool {
    in_range(pair, 6001)
}

pub(crate) fn expanded(pair: &Pair<'_>) -> bool {
    in_range(pair, 4000)
}

pub(super) fn in_range(pair: &Pair<'_>, minimum: usize) -> bool {
    let (a, b) = (pair.query().len(), pair.candidate().len());
    (minimum..=10_000).contains(&a.abs_diff(b)) && a.max(b) <= 14_000
}

pub(super) fn score(pair: &Pair<'_>) -> Result<PairResult, CpuError> {
    routed(pair, eligible(pair), score_on_worker)
}

pub(super) fn score_expanded(pair: &Pair<'_>) -> Result<PairResult, CpuError> {
    routed(pair, expanded(pair), score_on_worker)
}

pub(super) fn routed(
    pair: &Pair<'_>,
    use_excess: bool,
    wfa2: impl FnOnce(&Pair<'_>) -> Result<PairResult, CpuError>,
) -> Result<PairResult, CpuError> {
    if !use_excess {
        return wfa2(pair);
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
    bounded_cost(a, b, usize::MAX).expect("a full substitution plus terminal gap fits the bound")
}

// None means only that the inclusive excess limit was exhausted. In particular
// a nonempty terminal gap costs one excess unit, even on the prefix shortcut.
pub(super) fn bounded_cost(a: &[u8], b: &[u8], cap: usize) -> Option<u32> {
    sweep(a, b, cap, |_, _, _, _, _| {})
}

// The tiled proof observes the actual scalar states, not a second reference
// implementation. The empty visitor specializes away in the scoring path.
fn sweep(
    a: &[u8],
    b: &[u8],
    cap: usize,
    visit: impl FnMut(usize, usize, i32, i32, i32),
) -> Option<u32> {
    observed_sweep(a, b, cap, |_| {}, visit)
}

struct Layout {
    bound: usize,
    origin: usize,
    goal: usize,
    width: usize,
}

// m is the shorter length. A paid step can advance i once per layer
// beyond m, and k ranges from -pad to d+pad. Check even the off-rectangle
// extensions, both guards and all six rows before allocating anything.
fn layout(m: usize, n: usize, cap: usize) -> Option<Layout> {
    let d = n.checked_sub(m)?;
    let bound = m.checked_add(usize::from(d != 0))?.min(cap);
    let pad = bound / 2;
    let origin = pad.checked_add(1)?;
    let goal = origin.checked_add(d)?;
    let width = goal.checked_add(pad)?.checked_add(2)?;
    i32::try_from(width).ok()?;
    i32::try_from(n.checked_add(bound)?.checked_add(pad)?).ok()?;
    u32::try_from(d.checked_add(bound)?).ok()?;
    std::alloc::Layout::array::<i32>(width.checked_mul(6)?).ok()?;
    Some(Layout {
        bound,
        origin,
        goal,
        width,
    })
}

fn observed_sweep(
    a: &[u8],
    b: &[u8],
    cap: usize,
    allocated: impl FnOnce(usize),
    mut visit: impl FnMut(usize, usize, i32, i32, i32),
) -> Option<u32> {
    let (a, b) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let d = b.len() - a.len();
    // All routes enforce a much smaller length ceiling. An invalid layout
    // is a programming error, never an ordinary exhausted-cap result.
    let Layout {
        bound,
        origin,
        goal,
        width,
    } = layout(a.len(), b.len(), cap).expect("admitted excess lengths fit signed offsets");
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if prefix == a.len() {
        let e = usize::from(d != 0);
        return (e <= cap).then_some((d + e) as u32);
    }

    // Substituting the shared length and paying one terminal gap bounds
    // excess by B. Each deletion costs at least two excess units, even
    // inside an open gap. The tighter band for min(B, cap) retains every
    // endpoint path within that budget, including an exact-cap finish.
    let last = width - 2;
    let row = || vec![-1i32; width]; // unreachable guards on both sides
    let mut matches = [row(), row(), row(), row()];
    let mut deletes = [row(), row()];
    allocated(
        matches
            .iter()
            .chain(&deletes)
            .map(|r| r.capacity() * size_of::<i32>())
            .sum(),
    );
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
            visit(e, x, ins, del[x], i);
        }
        if next[goal] >= a.len() as i32 {
            return Some((d + e) as u32);
        }
        matches.rotate_right(1);
    }
    None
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
                let expected = reference::cost(a, b);
                assert_eq!(cost(a, b), expected, "{a:?} vs {b:?}");
                let e = expected as usize - a.len().abs_diff(b.len());
                for cap in 0..=e + 1 {
                    assert_eq!(bounded_cost(a, b, cap), (e <= cap).then_some(expected));
                }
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
        for d in [
            999, 1000, 1999, 2000, 3999, 4000, 6000, 6001, 10_000, 10_001,
        ] {
            let a = b"ACGTACGTTGCA";
            let mut b = b"ACGTA".to_vec();
            b.extend(std::iter::repeat_n(b'T', d));
            b.extend_from_slice(b"CGTAGCA");
            for (q, c) in [(a.as_slice(), b.as_slice()), (b.as_slice(), a.as_slice())] {
                let p = Pair::new(u32::MAX, q, c).unwrap();
                assert_eq!(eligible(&p), matches!(d, 6001 | 10_000));
                assert_eq!(expanded(&p), (4000..=10_000).contains(&d));
                for minimum in [1000, 2000] {
                    assert_eq!(in_range(&p, minimum), (minimum..=10_000).contains(&d));
                }
                let expected = aligner.align(&p).unwrap();
                assert_eq!(score(&p).unwrap(), expected);
                assert_eq!(score_expanded(&p).unwrap(), expected);
                assert_eq!(Score::Complete(cost(q, c)), expected.score);
            }
        }
        let bases = vec![b'A'; 14_001];
        for (m, n) in [
            (0, 4000),
            (10_000, 14_000),
            (10_001, 14_001),
            (4001, 14_001),
        ] {
            for (a, b) in [(m, n), (n, m)] {
                let p = Pair::new(0, &bases[..a], &bases[..b]).unwrap();
                assert!(!eligible(&p));
                assert_eq!(expanded(&p), n <= 14_000);
                assert_eq!(in_range(&p, 1000), n <= 14_000);
                assert_eq!(score_expanded(&p).unwrap(), aligner.align(&p).unwrap());
            }
        }
    }
}
