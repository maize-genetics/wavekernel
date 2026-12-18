//! P3: identical content-selected samples for positional and set evidence.
use super::{HashMap, Instant, Pair, Serialize, Stats, diagonal, jump, longest, words};
use crate::bench::adaptive::Method;

#[derive(Clone, Copy)]
pub(in crate::bench::adaptive) struct Screen {
    rate: usize,
    positional: bool,
    masked: bool,
}

#[derive(Default, Serialize)]
pub(in crate::bench::adaptive) struct Profile {
    screened: usize,
    query_seeds: usize,
    candidate_seeds: usize,
    excluded_keys: usize,
    repeat_fallback: usize,
    sparse_fallback: usize,
    capped: usize,
    routed: usize,
    allocation_ns: u128,
    extraction_ns: u128,
    counting_ns: u128,
    matching_ns: u128,
    chaining_ns: u128,
    scan_ns: u128,
}

// The hash only selects positions. We match the exact 42-bit forward key.
// All occurrences of a selected key pass, even off-grid duplicates. No
// second dense pass is necessary for strict two-sided masking.
fn sample(bases: &[u8], rate: usize, out: &mut Vec<(usize, u64)>) {
    for seed in selected(bases, rate) {
        out.push(seed);
    }
}

pub(super) fn selected(bases: &[u8], rate: usize) -> impl Iterator<Item = (usize, u64)> + '_ {
    let threshold = u64::MAX / rate as u64;
    words(bases)
        .enumerate()
        .filter(move |&(_, key)| key.wrapping_mul(0x9e3779b97f4a7c15) <= threshold)
}

#[derive(Default)]
struct Slot {
    query: u8,
    candidate: usize,
    start: usize,
    end: usize,
}

impl Slot {
    fn repeated(&self) -> bool {
        self.query > 1 || self.candidate > 1
    }
}

impl Screen {
    pub(in crate::bench::adaptive) fn for_method(method: Method) -> Option<Self> {
        use Method::*;
        let (rate, positional, masked) = match method {
            Chain32 => (32, true, false),
            Chain32Masked => (32, true, true),
            Containment32 => (32, false, false),
            Containment32Masked => (32, false, true),
            Chain64 => (64, true, false),
            Chain64Masked => (64, true, true),
            Containment64 => (64, false, false),
            Containment64Masked => (64, false, true),
            _ => return None,
        };
        Some(Self {
            rate,
            positional,
            masked,
        })
    }

    pub(in crate::bench::adaptive) fn route_cpu(self, pair: &Pair<'_>, p: &mut Profile) -> bool {
        let start = Instant::now();
        let route = self.scan(pair, p);
        p.scan_ns += start.elapsed().as_nanos();
        p.screened += 1;
        p.routed += usize::from(route);
        route
    }

    fn scan(self, pair: &Pair<'_>, p: &mut Profile) -> bool {
        let start = Instant::now();
        let mut q = Vec::with_capacity(pair.query().len() * 2 / self.rate);
        let mut c = Vec::with_capacity(pair.candidate().len() * 2 / self.rate);
        p.allocation_ns += start.elapsed().as_nanos();
        let start = Instant::now();
        sample(pair.query(), self.rate, &mut q);
        sample(pair.candidate(), self.rate, &mut c);
        p.query_seeds += q.len();
        p.candidate_seeds += c.len();
        p.extraction_ns += start.elapsed().as_nanos();

        let start = Instant::now();
        let mut slots = HashMap::<u64, Slot>::with_capacity(q.len());
        let mut positions = if self.positional {
            vec![0; c.len()]
        } else {
            vec![]
        };
        p.allocation_ns += start.elapsed().as_nanos();
        let start = Instant::now();
        for &(_, key) in &q {
            let slot = slots.entry(key).or_default();
            slot.query = (slot.query + 1).min(2);
        }
        for &(_, key) in &c {
            if let Some(slot) = slots.get_mut(&key) {
                slot.candidate += 1;
            }
        }
        p.counting_ns += start.elapsed().as_nanos();

        let start = Instant::now();
        let (mut usable, mut shared, mut total_shared, mut offset) = (0, 0, 0, 0);
        for slot in slots.values_mut() {
            total_shared += usize::from(slot.candidate != 0);
            if self.masked && slot.repeated() {
                p.excluded_keys += 1;
                continue;
            }
            usable += 1;
            shared += usize::from(slot.candidate != 0);
            slot.start = offset;
            slot.end = offset;
            offset += slot.candidate;
        }
        // A small denominator or a handful of shared words is ambiguous,
        // not evidence of a costly alignment. Count distinct keys, not hits.
        if usable < 16 || shared < 6 {
            if (usable < 16 && q.len() >= 16) || (shared < 6 && total_shared >= 6) {
                p.repeat_fallback += 1;
            } else {
                p.sparse_fallback += 1;
            }
            p.matching_ns += start.elapsed().as_nanos();
            return false;
        }
        if !self.positional {
            p.matching_ns += start.elapsed().as_nanos();
            return 5 * shared < 3 * usable;
        }

        // Group candidate positions in one buffer, in increasing order per key.
        for (j, key) in c {
            if let Some(slot) = slots.get_mut(&key)
                && !(self.masked && slot.repeated())
            {
                positions[slot.end] = j;
                slot.end += 1;
            }
        }
        p.matching_ns += start.elapsed().as_nanos();
        let start = Instant::now();
        let rows = q.iter().map(|&(i, key)| {
            let slot = &slots[&key];
            (i, slot.repeated(), &positions[slot.start..slot.end])
        });
        let mut stats = Stats::default();
        let chain = longest(rows, self.masked, &mut stats);
        // The dense screen's absolute coverage threshold is invalid at low
        // density. Require the same supported diagonal shift on both grids.
        let route = match jump(&chain) {
            Some((a, b)) => diagonal(a).abs_diff(diagonal(b)) >= 144,
            None => {
                if stats.capped > 0 {
                    p.capped += 1;
                } else {
                    p.sparse_fallback += 1;
                }
                false
            }
        };
        p.chaining_ns += start.elapsed().as_nanos();
        route
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::{adaptive::Study, workload::generate};

    fn screens() -> impl Iterator<Item = Screen> {
        Study::SparseScreen
            .methods()
            .iter()
            .copied()
            .filter_map(Screen::for_method)
    }

    #[test]
    fn sparse_evidence_and_repeats_never_force_cpu() {
        for screen in screens() {
            let mut p = Profile::default();
            for s in [&b""[..], &[b'A'; 20], &[b'A'; 4000]] {
                assert!(!screen.route_cpu(&Pair::new(0, s, s).unwrap(), &mut p));
            }
            assert_eq!((p.sparse_fallback, p.repeat_fallback), (2, 1));
        }
    }

    #[test]
    fn positional_cap_falls_back_even_with_many_distinct_shared_keys() {
        let mut q = generate(4000, 71, 100, 1).0;
        // The all-A key is zero and always selected. 80 x 80 hits
        // overflow before the chain can be used, unless masked first.
        q.extend_from_slice(&[b'A'; 100]);
        let pair = Pair::new(3, &q, &q).unwrap();
        for screen in screens() {
            let mut p = Profile::default();
            assert!(!screen.route_cpu(&pair, &mut p));
            assert_eq!(p.capped, usize::from(screen.positional && !screen.masked));
            assert_eq!(p.repeat_fallback + p.sparse_fallback, 0);
        }
    }

    #[test]
    fn same_positions_and_strict_mask_for_off_grid_duplicates() {
        let q = generate(4000, 123, 100, 1).0;
        let mut c = q.clone();
        c.push(b'C');
        c.extend_from_slice(&q);
        for screen in screens() {
            let mut seeds = vec![];
            sample(&q, screen.rate, &mut seeds);
            assert!(seeds.len() >= 16);
            for (a, b) in [(&q, &c), (&c, &q)] {
                let mut p = Profile::default();
                assert!(!screen.route_cpu(&Pair::new(1, a, b).unwrap(), &mut p));
                assert_eq!(p.query_seeds.min(p.candidate_seeds), seeds.len());
                assert_eq!(p.excluded_keys >= seeds.len(), screen.masked);
                assert_eq!(p.repeat_fallback, usize::from(screen.masked));
            }
        }
    }

    #[test]
    fn balanced_shifts_and_low_containment_are_dispatch_evidence() {
        let q = generate(6000, 71, 100, 1).0;
        let mut shifted = q.clone();
        shifted.drain(4000..4300);
        shifted.splice(1500..1500, [b'C'; 300]);
        let mut divergent = q.clone();
        divergent[800..5200].fill(b'C');
        for screen in screens() {
            let mut p = Profile::default();
            assert!(!screen.route_cpu(&Pair::new(9, &q, &q).unwrap(), &mut p));
            let c = if screen.positional {
                &shifted
            } else {
                &divergent
            };
            assert!(screen.route_cpu(&Pair::new(9, &q, c).unwrap(), &mut p));
            assert_eq!(p.routed, 1);
        }
    }
}
