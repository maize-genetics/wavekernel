mod common;

use common::{cost, fixtures};
use wavekernel::bench::{
    capacity::LIMITS,
    widths::{CONTROL, LANES},
};
use wavekernel::gpu::GpuScorer;
use wavekernel::{Batch, Pair, PairResult, Score};

fn check(gpu: &mut GpuScorer, pairs: &[Pair<'_>], expected: &[Score]) {
    let batch = Batch::new(pairs.to_vec()).unwrap();
    let results = gpu.score(&batch).unwrap();
    assert_eq!(results.len(), pairs.len());
    assert_eq!(results.len(), expected.len());
    for ((result, pair), &score) in results.iter().zip(pairs).zip(expected) {
        assert_eq!(
            *result,
            PairResult {
                id: pair.id(),
                score
            }
        );
    }
}

fn each_width(test: impl Fn(&mut GpuScorer)) {
    let mut control = GpuScorer::new().unwrap();
    assert_eq!(control.workgroup_size(), CONTROL);
    for lanes in LANES {
        if !control.supports_workgroup_size(lanes) {
            eprintln!("skipping unsupported width {lanes}");
            continue;
        }
        eprintln!("testing {lanes} lanes, S={}", control.score_limit());
        if lanes == CONTROL {
            test(&mut control);
        } else {
            let mut gpu = GpuScorer::with_workgroup_size(lanes).unwrap();
            assert_eq!(gpu.workgroup_size(), lanes);
            assert_eq!(gpu.score_limit(), control.score_limit());
            test(&mut gpu);
        }
    }
}

#[test]
fn hand_scores_and_independent_small_oracle() {
    let mut pairs = vec![];
    let mut expected = vec![];
    for [id, a, b, value, _] in fixtures(include_str!("../testdata/golden/scores.tsv")) {
        pairs.push(Pair::new(id.parse().unwrap(), a.as_bytes(), b.as_bytes()).unwrap());
        expected.push(Score::Complete(value.parse().unwrap()));
    }
    let hand = (pairs, expected);

    // All ordered A/C pairs through length five, including both orientations.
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
            expected.push(Score::Complete(cost(a, b)));
        }
    }
    each_width(|gpu| {
        check(gpu, &[], &[]);
        check(gpu, &hand.0, &hand.1);
        check(gpu, &pairs, &expected);
    });
}

#[test]
fn multiple_diagonals_per_lane_match_independent_dp() {
    // Preserve the original 24 pairs and add wider cases that exercise
    // strided updates even at 128 lanes.
    let mut seed = 0x574b_3035u32;
    let mut word = |len| -> Vec<u8> {
        (0..len)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                b"ACGT"[(seed >> 30) as usize]
            })
            .collect()
    };
    let mut samples: Vec<_> = (0..24).map(|i| (word(72 + i), word(110 - i))).collect();
    samples.extend((0..8).map(|i| (word(144 + i), word(220 - i))));
    let mut pairs = vec![];
    let mut expected = vec![];
    for (i, (a, b)) in samples.iter().enumerate() {
        let optimum = cost(a, b);
        assert!(optimum > if i < 24 { 32 } else { 64 });
        for (q, c) in [(a, b), (b, a)] {
            pairs.push(Pair::new(pairs.len() as u32, q, c).unwrap());
            expected.push(Score::Complete(optimum));
        }
    }
    each_width(|gpu| check(gpu, &pairs, &expected));
}

#[test]
fn inclusive_bound_and_reused_buffers() {
    each_width(check_bound_and_reuse);
}

#[test]
fn fixed_limits_preserve_inclusive_bound_and_reuse() {
    let control = GpuScorer::new().unwrap();
    for limit in LIMITS {
        if !control.supports_score_limit(limit) {
            eprintln!("skipping unsupported S={limit}");
            continue;
        }
        let mut gpu = GpuScorer::with_score_limit(limit).unwrap();
        assert_eq!(gpu.score_limit(), limit);
        assert_eq!(gpu.workgroup_size(), CONTROL);
        assert!(gpu.workgroup_storage_bytes() <= gpu.limits().1.max_compute_workgroup_storage_size);
        check_bound_and_reuse(&mut gpu);
    }
}

fn check_bound_and_reuse(gpu: &mut GpuScorer) {
    let s = gpu.score_limit() as usize;
    eprintln!("inclusive GPU score limit S = {s}");
    let a = vec![b'A'; s + 1];
    let t = vec![b'T'; s + 1];
    let long = b"ACGT".repeat(1250);
    let mut edited = long.clone();
    edited[2499] = b'A';

    // Disjoint alphabets require one substitution per byte at equal lengths.
    // A length difference d > 0 costs at least d+1, tight for a single gap.
    let cases: &[(u32, &[u8], &[u8], Score)] = &[
        (99, &a, &t, Score::OverLimit),
        (3, &long, &long, Score::Complete(0)),
        (42, &a[..s], &t[..s], Score::Complete(s as u32)),
        (0, &a[..s - 1], &t[..s - 1], Score::Complete(s as u32 - 1)),
        (7, &long, &edited, Score::Complete(1)),
        (u32::MAX, b"", &a[..s - 1], Score::Complete(s as u32)),
        (2, &a[..s], b"", Score::OverLimit),
        (35, &t[..s - 1], b"", Score::Complete(s as u32)),
        (8, &a[..s], b"A", Score::Complete(s as u32)),
        (17, b"A", &a, Score::OverLimit),
    ];
    let pairs: Vec<_> = cases
        .iter()
        .map(|&(id, q, c, _)| Pair::new(id, q, c).unwrap())
        .collect();
    let expected: Vec<_> = cases.iter().map(|&(_, _, _, score)| score).collect();
    for _ in 0..3 {
        check(gpu, &pairs, &expected);
        check(
            gpu,
            &[Pair::new(99, b"", b"").unwrap()],
            &[Score::Complete(0)],
        );
    }

    // Cross the requested device's X dispatch limit. The first slot of the
    // second chunk must overwrite a previously successful score with a miss.
    let count = wgpu::Limits::default().max_compute_workgroups_per_dimension;
    let mut split: Vec<_> = (0..count)
        .map(|id| Pair::new(id, b"AC", b"AT").unwrap())
        .collect();
    let mut scores = vec![Score::Complete(1); split.len()];
    split.push(Pair::new(u32::MAX, &a, &t).unwrap());
    scores.push(Score::OverLimit);
    check(gpu, &split, &scores);
}
