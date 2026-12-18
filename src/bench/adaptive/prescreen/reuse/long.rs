//! Epic 5 P4. A single sparse candidate index, never an alignment or bound.
use super::super::{K, diagonal, jump, sparse::selected};
use super::*;

pub(crate) mod anchors;

const RATE: usize = 32;
const SEEDS: usize = 4096;

#[derive(Default, Serialize, Debug)]
pub(crate) struct Evidence {
    decision: &'static str,
    reference: usize,
    query: usize,
    discarded_hits: usize,
    chain: usize,
    covered: usize,
    shift: usize,
    index_bytes: usize,
    build_ns: u128,
    scan_ns: u128,
}

struct Index {
    keys: QueryIndex,
    offsets: Vec<usize>,
}

impl Index {
    fn build(reference: &[u8], masked: bool) -> Option<Self> {
        let mut slots = HashMap::with_capacity(SEEDS);
        let mut offsets = Vec::with_capacity(SEEDS);
        let mut samples = Vec::with_capacity(SEEDS);
        let mut counts = masked.then(|| vec![0u8; SEEDS]);
        for (i, key) in selected(reference, RATE) {
            if samples.len() == SEEDS {
                return None;
            }
            let slot = QueryIndex::slot(&mut slots, key);
            offsets.push(i);
            samples.push(slot);
            // Selection depends only on key, so all copies are visible.
            if let Some(c) = &mut counts {
                c[slot] = (c[slot] + 1).min(2);
            }
        }
        Some(Self {
            keys: QueryIndex {
                slots,
                samples,
                counts,
            },
            offsets,
        })
    }

    fn scan<const TRACE: bool>(&self, q: &[u8], e: &mut Evidence) -> &'static str {
        let k = &self.keys;
        e.reference = k.samples.len();
        if TRACE {
            e.index_bytes = k.bytes() + self.offsets.capacity() * size_of::<usize>();
        }
        let mut positions = vec![Vec::new(); k.slots.len()];
        for (j, key) in selected(q, RATE) {
            e.query += 1;
            if e.query > SEEDS {
                return "query_budget";
            }
            if let Some(&slot) = k.slots.get(&key) {
                positions[slot].push(j);
            }
        }
        let rows = self.offsets.iter().zip(&k.samples).map(|(&i, &slot)| {
            let repeated = k.counts.as_ref().is_some_and(|c| c[slot] > 1);
            let hits = positions[slot].as_slice();
            if TRACE && k.counts.is_some() && (repeated || hits.len() > 1) {
                e.discarded_hits += hits.len();
            }
            (i, repeated, hits)
        });
        let mut stats = Stats::default();
        let chain = longest(rows, k.counts.is_some(), &mut stats);
        if stats.capped != 0 {
            return "hit_budget";
        }
        e.chain = chain.len();
        if TRACE && !chain.is_empty() {
            e.covered = K + chain
                .windows(2)
                .map(|w| K.min(w[1].1 - w[0].1))
                .sum::<usize>();
        }
        let Some((a, b)) = jump(&chain) else {
            return "weak";
        };
        e.shift = diagonal(a).abs_diff(diagonal(b));
        // Rough survival of a 21-mer at 640 scattered edits in ~95 kb.
        // This predicts exhaustion only. Neither branch may return a score.
        if 100 * chain.len() < 87 * e.reference.min(e.query) {
            "skip"
        } else {
            "attempt"
        }
    }
}

/// One entry per arm; negative results also have a reference identity.
#[derive(Default)]
pub(crate) struct Cache<'a>(Option<(&'a [u8], bool, Option<Index>)>);

impl<'a> Cache<'a> {
    pub(crate) fn skip<const TRACE: bool>(
        &mut self,
        p: Pair<'a>,
        masked: bool,
        reuse: bool,
        e: &mut Evidence,
    ) -> bool {
        let reference = p.candidate();
        if !reuse
            || self
                .0
                .as_ref()
                .is_none_or(|(r, m, _)| *m != masked || *r != reference)
        {
            self.0 = None;
            let start = TRACE.then(Instant::now);
            self.0 = Some((reference, masked, Index::build(reference, masked)));
            if let Some(start) = start {
                e.build_ns = start.elapsed().as_nanos();
            }
        }
        let start = TRACE.then(Instant::now);
        e.decision = match &self.0.as_ref().unwrap().2 {
            Some(index) => index.scan::<TRACE>(p.query(), e),
            None => {
                e.reference = SEEDS + 1;
                "reference_budget"
            }
        };
        if let Some(start) = start {
            e.scan_ns = start.elapsed().as_nanos();
        }
        e.decision == "skip"
    }
}

#[test]
fn budgets_masking_and_reference_identity() {
    let a = vec![b'A'; SEEDS + K];
    let word = &a[..K];
    for masked in [true, false] {
        let mut cache = Cache::default();
        let mut scan = |q, c| {
            let mut e = Evidence::default();
            assert!(!cache.skip::<true>(Pair::new(8, q, c).unwrap(), masked, true, &mut e));
            e
        };
        assert_eq!(scan(word, &a).decision, "reference_budget");
        assert_eq!(scan(&a, word).decision, "query_budget");
        assert_eq!(scan(word, word).chain, 1);
        let e = scan(&a[1..], &a[1..]);
        if masked {
            assert_eq!(e.discarded_hits, SEEDS * SEEDS);
            assert_eq!(e.decision, "weak");
        } else {
            assert_eq!(e.decision, "hit_budget");
        }
        assert_eq!(scan(word, word).chain, 1);
    }
}

#[test]
fn reused_index_matches_fresh_chains_across_query_and_mask_changes() {
    use crate::bench::workload::generate;

    let mut reference = generate(10_000, 71, 100, 1).0;
    reference[100..220].fill(b'A');
    let copy = reference.clone();
    let mut query = copy.clone();
    query.drain(4000..6000);
    let mut cache = Cache::default();
    for (q, c, masked) in [
        (&query, &reference, false),
        (&query, &copy, true),
        (&reference, &copy, true),
        (&query, &reference, true),
        (&reference, &query, true),
    ] {
        let pair = Pair::new(73, q, c).unwrap();
        let mut reused = Evidence::default();
        let mut fresh = Evidence::default();
        assert_eq!(
            cache.skip::<true>(pair, masked, true, &mut reused),
            Cache::default().skip::<true>(pair, masked, false, &mut fresh)
        );
        assert_eq!(reused.decision, fresh.decision);
        assert_eq!(reused.chain, fresh.chain);
        assert_eq!(reused.covered, fresh.covered);
        assert_eq!(reused.shift, fresh.shift);
        if masked {
            // All 100 copies count in the denominator but not the chain.
            // Even a pure gap can be sent to WFA2 on this short repeat.
            assert_eq!(reused.decision, "skip");
            assert_eq!(reused.shift, q.len().abs_diff(c.len()));
            assert!(reused.discarded_hits >= 10_000);
        } else {
            assert_eq!(reused.decision, "hit_budget");
        }
    }
}
