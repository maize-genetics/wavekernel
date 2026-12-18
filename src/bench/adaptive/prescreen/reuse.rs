//! P2 only. One forward query index per distinct eligible sequence in this
//! batch. No candidate positions, decisions or scores survive a comparison.
use super::{
    Anchor, Batch, HashMap, Instant, Pair, STEP, Serialize, Stats, decide, longest, words,
};
use crate::bench::capacity::CONTROL;

#[cfg(all(test, feature = "wfa2"))]
pub(crate) mod long;

struct QueryIndex {
    slots: HashMap<u64, usize>,
    // Every sampled position i*STEP, including repeated keys, in query order.
    samples: Vec<usize>,
    counts: Option<Vec<u8>>,
}

impl QueryIndex {
    fn slot(slots: &mut HashMap<u64, usize>, key: u64) -> usize {
        let next = slots.len();
        *slots.entry(key).or_insert(next)
    }

    fn new(query: &[u8], unique: bool) -> Self {
        let mut slots = HashMap::with_capacity(query.len() / STEP + 1);
        let samples = words(query)
            .step_by(STEP)
            .map(|key| Self::slot(&mut slots, key))
            .collect();
        let counts = unique.then(|| {
            let mut counts = vec![0u8; slots.len()];
            for key in words(query) {
                if let Some(&slot) = slots.get(&key) {
                    counts[slot] = (counts[slot] + 1).min(2);
                }
            }
            counts
        });
        Self {
            slots,
            samples,
            counts,
        }
    }

    // Capacity-based payload estimate, excluding allocator and hash controls.
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.slots.capacity() * size_of::<(u64, usize)>()
            + self.samples.capacity() * size_of::<usize>()
            + self.counts.as_ref().map_or(0, Vec::capacity)
    }

    fn chain(&self, candidate: &[u8], stats: &mut Stats, profile: &mut Profile) -> Vec<Anchor> {
        let start = Instant::now();
        let unique = self.counts.is_some();
        let mut positions = vec![Vec::new(); self.slots.len()];
        for (j, key) in words(candidate).enumerate() {
            if let Some(&slot) = self.slots.get(&key)
                && (!unique || positions[slot].len() < 2)
            {
                positions[slot].push(j);
            }
        }
        profile.candidate_ns += start.elapsed().as_nanos();
        let start = Instant::now();
        let rows = self.samples.iter().enumerate().map(|(i, &slot)| {
            let repeated = self.counts.as_ref().is_some_and(|counts| counts[slot] == 2);
            (i * STEP, repeated, positions[slot].as_slice())
        });
        let anchors = longest(rows, unique, stats);
        profile.chain_ns += start.elapsed().as_nanos();
        anchors
    }
}

#[derive(Default, Serialize)]
pub(in crate::bench::adaptive) struct Profile {
    windows: usize,
    index_bytes: usize,
    build_ns: u128,
    lookup_ns: u128,
    candidate_ns: u128,
    chain_ns: u128,
}

pub(in crate::bench::adaptive) struct Indexes<'a> {
    queries: HashMap<&'a [u8], QueryIndex>,
    bytes: usize,
}

impl<'a> Indexes<'a> {
    pub(in crate::bench::adaptive) fn build(batch: &Batch<'a>, unique: bool) -> Self {
        let mut queries = HashMap::new();
        let mut bytes = 0;
        for pair in &batch.pairs {
            if !crate::GLOBAL.exceeds_limit(pair, CONTROL) {
                queries.entry(pair.query()).or_insert_with(|| {
                    let index = QueryIndex::new(pair.query(), unique);
                    bytes += index.bytes();
                    index
                });
            }
        }
        Self { queries, bytes }
    }

    pub(in crate::bench::adaptive) fn profile(&self, build_ns: u128) -> Profile {
        Profile {
            windows: self.queries.len(),
            index_bytes: self.bytes,
            build_ns,
            ..Profile::default()
        }
    }

    pub(in crate::bench::adaptive) fn route_cpu(
        &self,
        pair: &Pair<'_>,
        stats: &mut Stats,
        profile: &mut Profile,
    ) -> bool {
        let lookup = Instant::now();
        let index = &self.queries[pair.query()];
        profile.lookup_ns += lookup.elapsed().as_nanos();
        let anchors = index.chain(pair.candidate(), stats, profile);
        decide(pair.query().len(), &anchors, stats)
    }
}

// Outside the timer, compare the complete ordered chains, not just their
// lengths or aggregate ownership counts. Never feed the result to scoring.
pub(in crate::bench::adaptive) fn verify(batch: &Batch<'_>) -> Result<(), String> {
    for unique in [false, true] {
        let indexes = Indexes::build(batch, unique);
        for (i, pair) in batch.pairs.iter().enumerate() {
            if crate::GLOBAL.exceeds_limit(pair, CONTROL) {
                continue;
            }
            let (mut a, mut b) = (Stats::default(), Stats::default());
            let expected = super::chain(pair, unique, &mut a);
            let actual = indexes.queries[pair.query()].chain(
                pair.candidate(),
                &mut b,
                &mut Profile::default(),
            );
            let n = pair.query().len();
            if expected != actual
                || decide(n, &expected, &mut a) != decide(n, &actual, &mut b)
                || a != b
            {
                return Err(format!("index mismatch at pair {i}, masked={unique}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InputError, Side, bench::workload::generate};

    #[test]
    fn unsampled_repeats_on_either_side_and_fresh_candidate_counts() {
        let word = [b'A'; 21];
        let mut copies = word.to_vec();
        for _ in 0..3 {
            copies.push(b'C');
            copies.extend(word);
        }
        let repeated = QueryIndex::new(&copies, true);
        assert_eq!(repeated.counts.as_ref().unwrap()[repeated.samples[0]], 2);
        let single = QueryIndex::new(&word, true);
        let scan =
            |q: &QueryIndex, c: &[u8]| q.chain(c, &mut Stats::default(), &mut Profile::default());
        assert!(scan(&repeated, &word).is_empty());
        assert!(scan(&single, &copies).is_empty());
        assert_eq!(scan(&single, &word), [(0, 0)]);
        assert_eq!(scan(&QueryIndex::new(&copies, false), &word), [(0, 0)]);
    }

    #[test]
    fn exact_content_not_location_or_id_controls_reuse() {
        let q = generate(2001, 113, 100, 1).0;
        let mut changed = q[..2000].to_vec();
        changed[0] = if changed[0] == b'A' { b'T' } else { b'A' };
        let mut shifted = q[..2000].to_vec();
        shifted.drain(1200..1500);
        shifted.splice(400..400, [b'C'; 300]);
        let copy = q[..2000].to_vec();
        let batch = Batch::new(vec![
            Pair::new(99, &q[..2000], &shifted).unwrap(),
            Pair::new(8, &q[1..], &copy).unwrap(),
            Pair::new(4, &changed, &copy).unwrap(),
            Pair::new(7, &copy, &q[1..]).unwrap(),
            Pair::new(6, &shifted, b"").unwrap(), // length bypass, no index
            Pair::new(1, &q[..20], &q[..19]).unwrap(),
            Pair::new(5, b"", b"").unwrap(),
        ])
        .unwrap();
        verify(&batch).unwrap();
        for unique in [false, true] {
            let indexes = Indexes::build(&batch, unique);
            assert_eq!(indexes.queries.len(), 5);
            let route = |i: usize| {
                indexes.route_cpu(
                    &batch.pairs[i],
                    &mut Stats::default(),
                    &mut Profile::default(),
                )
            };
            assert!(route(0));
            assert!(!route(3));
            assert!(!route(5));
        }
        for (q, c, side) in [("AN", "TT", Side::Query), ("AC", "TN", Side::Candidate)] {
            assert_eq!(
                Pair::new(7, q.as_bytes(), c.as_bytes()).unwrap_err(),
                InputError::InvalidBase {
                    id: 7,
                    side,
                    offset: 1,
                    byte: b'N'
                }
            );
        }
    }

    #[test]
    fn inclusive_hit_cap_and_weak_fallback() {
        let q = [b'A'; 21];
        let index = QueryIndex::new(&q, false);
        for (n, capped) in [(4096, 0), (4097, 1)] {
            let mut stats = Stats::default();
            let chain = index.chain(&vec![b'A'; n + 20], &mut stats, &mut Profile::default());
            assert_eq!(stats.capped, capped);
            assert_eq!(chain.len(), 1 - capped);
            assert!(!decide(q.len(), &chain, &mut stats));
            assert_eq!(stats.weak, 1);
        }
    }
}
