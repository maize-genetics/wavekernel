//! Experiment 3: paired 2 x 2 test of exact host preprocessing and Metal.
use super::workload::{Inputs, splitmix64};
use serde::Serialize;

#[cfg(any(feature = "wfa2", test))]
pub(crate) mod reduce;
#[cfg(feature = "wfa2")]
mod trials;
#[cfg(feature = "wfa2")]
pub use trials::measure;

pub const SEEDS: [u64; 2] = [0x3201, 0x3202];
pub const BACKBONE: usize = 2_000;
pub const METHODS: [&str; 4] = ["cpu", "gpu", "pre_cpu", "pre_gpu"];
const SIZES: [usize; 7] = [0, 10, 50, 100, 200, 300, 500];

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Case {
    pairs: usize,
    background_pct: u64,
    // Negative = reverse both sequences' roles. None = interleaved sizes.
    gap: Option<i32>,
}

pub fn plan(primary: bool, round: usize) -> Vec<Case> {
    let pairs = if primary { 50_000 } else { 5_000 };
    let mut cells: Vec<_> = SIZES
        .map(|bp| Case {
            pairs,
            background_pct: 1,
            gap: Some(bp as i32),
        })
        .into();
    if !primary {
        cells.push(Case {
            pairs,
            background_pct: 1,
            gap: None,
        });
        for (gap, background_pct, pairs) in [
            (-200, 1, pairs),
            (-500, 1, pairs),
            (500, 0, pairs),
            (5000, 0, 8),
            (-5000, 1, 8),
        ] {
            cells.push(Case {
                pairs,
                background_pct,
                gap: Some(gap),
            });
        }
    }
    if round == 2 {
        cells.reverse();
    }
    cells
}

impl Case {
    // Experiment 2 streams: same flanks, substitutions and payload prefixes
    // across sizes. No planted coordinates or mutation counts reach reduce().
    pub fn inputs(self, seed: u64) -> Inputs {
        let pair = |row: usize| {
            let key = (seed << 32) | row as u64;
            let dna = |stream, length| {
                let mut next = splitmix64(key ^ stream);
                (0..length)
                    .map(|_| b"ACGT"[next() as usize % 4])
                    .collect::<Vec<_>>()
            };
            let original = dna(0, BACKBONE);
            let mut edited = original.clone();
            let mut next = splitmix64(key ^ (1 << 60));
            let changes: Vec<_> = (0..BACKBONE)
                .filter(|_| next() % 100 < self.background_pct)
                .collect();
            for i in changes {
                while edited[i] == original[i] {
                    edited[i] = b"ACGT"[next() as usize % 4];
                }
            }
            let gap = self.gap.unwrap_or(SIZES[row % SIZES.len()] as i32);
            let mid = BACKBONE / 2;
            edited.splice(mid..mid, dna(2 << 60, gap.unsigned_abs() as usize));
            if gap < 0 {
                (edited, original)
            } else {
                (original, edited)
            }
        };
        Inputs((0..self.pairs).map(pair).collect())
    }
}
