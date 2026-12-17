//! Experiment 2: change gap length and placement, keeping the flanks fixed.
use super::{
    controls::{self, ControlEngines, Method},
    extension::Extension,
    workload::{Inputs, splitmix64},
};
use crate::panel::Panel;
use serde::Serialize;
use serde_json::{Value, json};

pub const BACKBONE: usize = 2_000;
pub const SEEDS: [u64; 2] = [0x3201, 0x3202];
pub const METHODS: [Method; 3] = [
    Method::Pool,
    Method::Metal {
        extension: Extension::TwoBit,
        limit: 128,
    },
    controls::BASELINE,
];

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", tag = "kind")]
enum Variant {
    Control,
    Insertion { bp: usize },
    Deletion { bp: usize },
    ScatteredSnps,
    SplitInsertion { blocks: usize },
    MaizeTe,
    LengthMatchedRandom,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Work {
    #[serde(flatten)]
    variant: Variant,
    background_percent: usize,
    pairs: usize,
}

pub fn plan(large: bool) -> Vec<Work> {
    use Variant::*;
    let n = 512;
    let mut cells = vec![];
    let mut add = |variant, background_percent, pairs| {
        cells.push(Work {
            variant,
            background_percent,
            pairs,
        });
    };
    // Scale only the seven primary 1% SNP workloads, not the stress probes.
    if large {
        add(Control, 1, 50_000);
        for bp in [10, 50, 100, 200, 300, 500] {
            add(Insertion { bp }, 1, 50_000);
        }
        return cells;
    }
    for rate in [0, 1] {
        add(Control, rate, n);
        for bp in [10, 50, 100, 110, 127, 128, 200, 267, 287, 288, 300, 500] {
            add(Insertion { bp }, rate, n);
            add(Deletion { bp }, rate, n);
        }
    }
    // 500 changed bases on the same backbones as the single 500 bp event.
    add(ScatteredSnps, 0, n);
    for blocks in [5, 500] {
        add(SplitInsertion { blocks }, 0, n);
    }
    // Balance the six annotated source segments exactly.
    add(MaizeTe, 1, n - n % 6);
    add(LengthMatchedRandom, 1, n - n % 6);
    // Extreme gaps force CPU recovery. Keep them as bounded stress probes.
    for (bp, pairs) in [(1_000, 64), (5_000, 4), (10_000, 2)] {
        add(Insertion { bp }, 0, pairs);
        add(Deletion { bp }, 0, pairs);
    }
    cells
}

// Sample distinct interior sites without replacement. Single gaps stay centered.
fn sites(key: u64, count: usize) -> Vec<usize> {
    if count == 1 {
        return vec![BACKBONE / 2];
    }
    let mut next = splitmix64(key ^ (3 << 60));
    let mut positions: Vec<_> = (1..BACKBONE).collect();
    for i in 0..count {
        let j = i + next() as usize % (positions.len() - i);
        positions.swap(i, j);
    }
    positions.truncate(count);
    positions.sort_unstable();
    positions
}

fn pair(work: Work, seed: u64, row: usize, segments: &[Vec<u8>]) -> (Vec<u8>, Vec<u8>) {
    use Variant::*;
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
    let changes = if work.variant == ScatteredSnps {
        sites(key, 500)
    } else {
        (0..BACKBONE)
            .filter(|_| next() % 100 < work.background_percent as u64)
            .collect()
    };
    for i in changes {
        while edited[i] == original[i] {
            edited[i] = b"ACGT"[next() as usize % 4];
        }
    }
    let payload = |len| dna(2 << 60, len);
    let (insert, blocks) = match work.variant {
        Control | ScatteredSnps => return (original, edited),
        Insertion { bp } | Deletion { bp } => (payload(bp), 1),
        SplitInsertion { blocks } => (payload(500), blocks),
        MaizeTe => (segments[row % segments.len()].clone(), 1),
        LengthMatchedRandom => (payload(segments[row % segments.len()].len()), 1),
    };
    let mut longer = Vec::with_capacity(BACKBONE + insert.len());
    let mut left = 0;
    for (right, chunk) in sites(key, blocks)
        .into_iter()
        .zip(insert.chunks_exact(insert.len() / blocks))
    {
        longer.extend_from_slice(&edited[left..right]);
        longer.extend_from_slice(chunk);
        left = right;
    }
    longer.extend_from_slice(&edited[left..]);
    // Reverse exactly the same pair: a 10 kb deletion needs a >10 kb query.
    if matches!(work.variant, Deletion { .. }) {
        (longer, original)
    } else {
        (original, longer)
    }
}

pub fn measure(
    engines: &mut impl ControlEngines,
    work: Work,
    seed: u64,
) -> Result<Vec<Value>, String> {
    let segments = match work.variant {
        Variant::MaizeTe | Variant::LengthMatchedRandom => Panel::development_te_segments()?,
        _ => Vec::new(),
    };
    let inputs = Inputs(
        (0..work.pairs)
            .map(|i| pair(work, seed, i, &segments))
            .collect(),
    );
    let control = json!({"cell":work, "seed":seed});
    controls::measure_inputs(
        engines,
        control,
        work.pairs,
        inputs,
        &METHODS,
        |_, _| unreachable!(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use Variant::*;

    fn sample(variant: Variant, rate: usize) -> (Vec<u8>, Vec<u8>) {
        pair(
            Work {
                variant,
                background_percent: rate,
                pairs: 1,
            },
            SEEDS[0],
            0,
            &[],
        )
    }

    #[test]
    fn matched_flanks_orientation_and_sizes() {
        assert_eq!(plan(false).len(), 61);
        assert_eq!(plan(true).len(), 7);
        assert!(
            plan(true)
                .iter()
                .all(|w| w.pairs == 50_000 && w.background_percent == 1)
        );
        for rate in [0, 1] {
            let (a, b) = sample(Control, rate);
            assert_eq!(a == b, rate == 0);
            for bp in [10, 127, 128, 287, 288, 10_000] {
                let (x, y) = sample(Insertion { bp }, rate);
                assert_eq!(x, a);
                assert_eq!([&y[..1000], &y[1000 + bp..]].concat(), b);
                assert_eq!(sample(Deletion { bp }, rate), (y, x));
            }
        }
    }

    #[test]
    fn matched_500_base_controls() {
        let (a, b) = sample(ScatteredSnps, 0);
        assert_eq!(a.iter().zip(&b).filter(|(x, y)| x != y).count(), 500);
        let (_, single) = sample(Insertion { bp: 500 }, 0);
        for blocks in [5, 500] {
            let (x, mut split) = sample(SplitInsertion { blocks }, 0);
            let width = 500 / blocks;
            let positions = sites(SEEDS[0] << 32, blocks);
            assert!(positions.windows(2).all(|w| w[0] < w[1]));
            for (i, pos) in positions.into_iter().enumerate() {
                assert_eq!(
                    split.drain(pos..pos + width).collect::<Vec<_>>(),
                    single[1000 + i * width..1000 + (i + 1) * width]
                );
            }
            assert_eq!(split, x);
        }
    }

    #[test]
    fn maize_segments_match_their_random_controls() {
        let segments = Panel::development_te_segments().unwrap();
        assert_eq!(
            segments.iter().map(Vec::len).collect::<Vec<_>>(),
            [137, 310, 166, 362, 345, 126]
        );
        for (i, segment) in segments.iter().enumerate() {
            let make = |variant| {
                pair(
                    Work {
                        variant,
                        background_percent: 1,
                        pairs: 6,
                    },
                    SEEDS[0],
                    i,
                    &segments,
                )
            };
            let (a, b) = make(MaizeTe);
            let (x, y) = make(LengthMatchedRandom);
            assert_eq!(a, x);
            assert_eq!(b.len(), y.len());
            assert_eq!(&b[1000..1000 + segment.len()], segment);
            assert_eq!(b[..1000], y[..1000]);
            assert_eq!(b[1000 + segment.len()..], y[1000 + segment.len()..]);
        }
    }
}
