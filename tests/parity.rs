mod common;
#[path = "common/development.rs"]
mod development;
#[path = "common/orientation.rs"]
mod orientation;

use orientation::reverse_complement;
use sha2::{Digest, Sha256};
use std::{fmt::Write, fs, time::Duration};
use wavekernel::bench::{
    adaptive::{self, Study, Work},
    capacity::LIMITS,
    controls::Control,
    crossover::{Case, Cell},
    extension::Extension,
    groups,
    profile::Phases,
    stream,
    widths::{CONTROL, LANES},
};
use wavekernel::cpu::CpuScorer;
use wavekernel::fallback::{ExactBatch, ExactScorer};
use wavekernel::gpu::GpuScorer;
use wavekernel::{Batch, Pair, Score, minimum_ids};

const SEED: u32 = 0x574b_3036;

#[test]
fn fixed_minimum_matches_exhaustive_wfa2_and_cpu_misses() {
    let mut cpu = CpuScorer::new(1).unwrap();
    let mut ranker = wavekernel::rank::Ranker::new().unwrap();
    let mut gpu = GpuScorer::with_extension_limit(Extension::TwoBit, 64).unwrap();
    let query = [b'A'; 128];
    for edits in [
        [70, 63, 64, 65, 63],
        [70, 69, 65, 66, 65],
        [0, 65, 0, 1, 64],
    ] {
        let candidates = edits.map(|n| {
            let mut c = query;
            c[..n].fill(b'T');
            c
        });
        let mut pairs: Vec<_> = candidates
            .iter()
            .enumerate()
            .map(|(i, c)| Pair::new(99 - i as u32, &query, c).unwrap())
            .collect();
        for _ in 0..2 {
            let group = Batch::new(pairs.clone()).unwrap();
            let oracle = cpu.score(&group).unwrap();
            let fixed = ranker.fixed(&group, 64).unwrap();
            assert_eq!(fixed.ids, minimum_ids(&oracle).unwrap());
            assert_eq!(fixed.cost, *edits.iter().min().unwrap() as u32);
            assert_eq!(ranker.metal(&group, &mut gpu).unwrap(), fixed);
            pairs.reverse();
        }
    }
}

#[test]
fn flattened_metal_minima_match_independent_fixed_groups() {
    let mut ranker = wavekernel::rank::Ranker::new().unwrap();
    let mut gpu = GpuScorer::with_extension_limit(Extension::TwoBit, 64).unwrap();
    let q = [b'A'; 128];
    let strings = [70, 69, 65, 66, 64, 63].map(|n| {
        let mut c = q;
        c[..n].fill(b'T');
        c
    });
    let mut groups: Vec<_> = [
        &[0, 1, 2, 3, 2][..],
        &[0, 2, 4, 5, 5],
        &[4, 2],
        &[2],
        &[4, 4, 4],
    ]
    .into_iter()
    .map(|indices| {
        Batch::new(
            indices
                .iter()
                .enumerate()
                .map(|(i, &j)| Pair::new(99 - i as u32, &q, &strings[j]).unwrap())
                .collect(),
        )
        .unwrap()
    })
    .collect();
    for _ in 0..2 {
        let result = ranker.metal_groups(&groups, &mut gpu).unwrap();
        assert_eq!(result.minima.len(), groups.len());
        assert_eq!(result.raw_gpu.len(), 11);
        for (group, best) in groups.iter().zip(result.minima) {
            assert_eq!(best, ranker.fixed(group, 64).unwrap());
            let full = ranker.exhaustive(group).unwrap();
            assert_eq!((best.cost, best.ids), (full.cost, full.ids));
        }
        groups.reverse();
    }
}

#[test]
fn routed_scores_preserve_every_raw_completion_and_order() {
    let a = [b'A'; 5001];
    let mut pairs = vec![Pair::new(77, &a[..300], &[b'T'; 300]).unwrap()];
    for d in [288, 0, 63, 289, 287, 64, 5000] {
        let (x, y) = (&a[..1], &a[..1 + d]);
        for (q, c) in [(x, y), (y, x)] {
            pairs.push(Pair::new(u32::MAX - pairs.len() as u32, q, c).unwrap());
        }
    }
    let batch = Batch::new(pairs.clone()).unwrap();
    let truth = CpuScorer::new(1).unwrap().score(&batch).unwrap();
    for limit in [64, 288] {
        let gpu = GpuScorer::with_extension_limit(Extension::TwoBit, limit).unwrap();
        let mut scorer = ExactScorer::with_gpu(gpu, 4).unwrap();
        let control = scorer.score(&batch).unwrap();
        let routed = scorer.score_with_length_bypass(&batch).unwrap();
        assert_eq!(control.results, truth);
        assert_eq!(routed.results, truth);
        let mut bypassed = 0;
        for (pair, raw) in pairs.iter().zip(&control.raw_gpu) {
            if pair.query().len().abs_diff(pair.candidate().len()) >= limit as usize {
                assert_eq!(raw.score, Score::OverLimit);
                bypassed += 1;
            }
        }
        assert_eq!(routed.bypassed, bypassed);
        assert_eq!(routed.submitted, pairs.len() - bypassed);
        assert_eq!(routed.gpu_completed, control.gpu_completed);
        assert_eq!(routed.recovered, 1);
        assert_eq!(routed.recovered + bypassed, control.fallback_count);
    }
}

#[test]
fn adaptive_all_score_arms_match_inline_wfa2() {
    let mut single = CpuScorer::new(1).unwrap();
    let mut pool = CpuScorer::new(10).unwrap();
    let mut recovery = CpuScorer::new(4).unwrap();
    let mut pipelines: Vec<_> = adaptive::PROGRESSION
        .iter()
        .map(|&s| GpuScorer::with_extension_limit(Extension::TwoBit, s).unwrap())
        .collect();
    for study in [
        Study::Progressive,
        Study::Similarity,
        Study::Hybrid,
        Study::Overlap,
        Study::Prescreen,
        Study::LengthMatched,
        Study::IndexReuse,
        Study::SparseScreen,
        Study::SelectiveScreen,
    ] {
        let work = Work::Control(Control {
            cell: Cell {
                case: Case::FallbackHeavy,
                pairs: 33,
            },
            seed: 0x2223,
        });
        let records = adaptive::measure_hardware(
            study,
            work,
            &mut single,
            &mut pool,
            &mut recovery,
            &mut pipelines,
        )
        .unwrap();
        assert_eq!(records.len(), 1 + study.methods().len() * 10);
        assert!(
            records
                .iter()
                .skip(1)
                .any(|r| r["calls"][0]["recovered"].as_u64().unwrap() > 0)
        );
    }
}

fn sha256(text: &str) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(text.as_bytes()) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

struct Parity {
    exact: ExactScorer,
    variants: Vec<ExactScorer>,
    oracle: CpuScorer,
}

impl Parity {
    fn new() -> Self {
        let exact = ExactScorer::new(4).expect("parity incomplete: Metal and WFA2 required");
        assert_eq!(exact.gpu().workgroup_size(), CONTROL);
        let mut variants = vec![];
        for lanes in LANES {
            if lanes != CONTROL && exact.gpu().supports_workgroup_size(lanes) {
                let gpu = GpuScorer::with_workgroup_size(lanes).unwrap();
                assert_eq!(gpu.score_limit(), exact.score_limit());
                variants.push(ExactScorer::with_gpu(gpu, 4).unwrap());
            }
        }
        for limit in LIMITS {
            if limit != exact.score_limit() && exact.gpu().supports_score_limit(limit) {
                for encoding in [Extension::Byte, Extension::TwoBit] {
                    let gpu = GpuScorer::with_extension_limit(encoding, limit).unwrap();
                    assert_eq!(gpu.score_limit(), limit);
                    assert_eq!(gpu.extension(), encoding);
                    assert_eq!(gpu.workgroup_size(), CONTROL);
                    assert_eq!(gpu.pairs_per_group(), 1);
                    variants.push(ExactScorer::with_gpu(gpu, 4).unwrap());
                }
            }
        }
        for extension in [Extension::Word, Extension::TwoBit] {
            let gpu = GpuScorer::with_extension(extension).unwrap();
            assert_eq!(gpu.score_limit(), exact.score_limit());
            variants.push(ExactScorer::with_gpu(gpu, 4).unwrap());
        }
        for pairs in groups::PAIRS {
            if pairs > 1 && exact.gpu().supports_pairs_per_group(pairs, groups::LIMIT) {
                let gpu = GpuScorer::with_pairs_per_group(pairs, groups::LIMIT).unwrap();
                variants.push(ExactScorer::with_gpu(gpu, 4).unwrap());
            }
        }
        println!(
            "Metal S={} seed={SEED:#x} WFA2 workers=1/4",
            exact.score_limit()
        );
        Self {
            exact,
            variants,
            oracle: CpuScorer::new(1).unwrap(),
        }
    }

    fn check(&mut self, name: &str, pairs: &[Pair<'_>]) -> ExactBatch {
        let batch = Batch::new(pairs.to_vec()).unwrap();
        let limit = self.exact.score_limit();
        let mut input = String::from("id\tquery\tcandidate\n");
        for p in pairs {
            writeln!(
                input,
                "{}\t{}\t{}",
                p.id(),
                str::from_utf8(p.query()).unwrap(),
                str::from_utf8(p.candidate()).unwrap()
            )
            .unwrap();
        }
        let checksum = sha256(&input);
        let fail = |reason: String| -> ! {
            let path = format!("runs/parity/{name}-S{limit}-{checksum}.tsv");
            fs::create_dir_all("runs/parity").unwrap();
            fs::write(&path, &input).unwrap();
            panic!("{name}: {reason}; seed={SEED:#x} input={path}");
        };

        let reference = self
            .oracle
            .score(&batch)
            .unwrap_or_else(|e| fail(format!("oracle: {e}")));
        let report = self
            .exact
            .score(&batch)
            .unwrap_or_else(|e| fail(e.to_string()));
        if report.raw_gpu.len() != pairs.len() || report.results.len() != pairs.len() {
            fail("result count mismatch".into());
        }
        let mut completed = 0;
        let mut wrong_costs = 0;
        let mut wrong_statuses = 0;
        let mut wrong_final = 0;
        for (i, truth) in reference.iter().enumerate() {
            let Score::Complete(cost) = truth.score else {
                fail("unresolved WFA2 score".into())
            };
            let raw = report.raw_gpu[i];
            let done = matches!(raw.score, Score::Complete(_));
            completed += usize::from(done);
            let bad_status = raw.id != truth.id || done != (cost <= limit);
            let bad_cost = done && raw.score != truth.score;
            let bad_final = report.results[i] != *truth;
            wrong_statuses += usize::from(bad_status);
            wrong_costs += usize::from(bad_cost);
            wrong_final += usize::from(bad_final);
            if bad_status || bad_cost || bad_final {
                eprintln!(
                    "{name}[{i}] GPU={raw:?} merged={:?} WFA2={truth:?}",
                    report.results[i]
                );
            }
        }
        println!(
            "{name}: pairs={} gpu={} fallback={} recovery_ns={} raw_errors={wrong_costs} status_errors={wrong_statuses} final_errors={wrong_final} sha256={checksum}",
            pairs.len(),
            report.gpu_completed,
            report.fallback_count,
            report.fallback_elapsed.as_nanos()
        );
        if wrong_costs + wrong_statuses + wrong_final != 0
            || report.gpu_completed != completed
            || report.fallback_count != pairs.len() - completed
        {
            fail("parity or accounting failure".into());
        }
        if report.fallback_count == 0 {
            assert_eq!(report.fallback_elapsed, Duration::ZERO);
        }
        // Each pipeline must classify against its own inclusive limit.
        for scorer in &mut self.variants {
            let lanes = scorer.gpu().workgroup_size();
            let bound = scorer.score_limit();
            let variant = format!(
                "{lanes} lanes S={bound} {:?} {} pairs/group",
                scorer.gpu().extension(),
                scorer.gpu().pairs_per_group()
            );
            let actual = scorer
                .score(&batch)
                .unwrap_or_else(|e| fail(format!("{variant}: {e}")));
            let mut expected = reference.clone();
            let mut misses = 0;
            for r in &mut expected {
                if matches!(r.score, Score::Complete(c) if c > bound) {
                    r.score = Score::OverLimit;
                    misses += 1;
                }
            }
            if actual.raw_gpu != expected
                || actual.results != reference
                || actual.gpu_completed != pairs.len() - misses
                || actual.fallback_count != misses
            {
                fail(format!("parity or accounting failure at {variant}"));
            }
            println!("{name}: {variant} matched WFA2, {misses} recovered");
        }
        report
    }
}

#[test]
fn extension_offsets_tails_and_neighbors() {
    let mut parity = Parity::new();
    // Pack adjacent pairs without internal padding. An empty-sided spacer
    // chooses the next query offset; its length then sets the candidate offset.
    let mut data = vec![];
    let mut pos = 0;
    for q in 0..16 {
        for c in 0..16 {
            let len = 48 + (16 + c - q) % 16;
            for mismatch in [None, Some(0), Some(15), Some(16), Some(len - 1)] {
                let pad = (16 + q - pos % 16) % 16;
                data.push((vec![if c % 2 == 0 { b'G' } else { b'A' }; pad], vec![]));
                pos += pad;
                assert_eq!((pos % 16, (pos + len) % 16), (q, c));
                let query = b"ACGT".repeat(16)[..len].to_vec();
                let mut candidate = query.clone();
                if let Some(i) = mismatch {
                    candidate[i] = if query[i] == b'G' { b'C' } else { b'G' };
                }
                data.push((query, candidate));
                pos += 2 * len;
            }
        }
    }
    let pairs: Vec<_> = data
        .iter()
        .enumerate()
        .map(|(i, (a, b))| Pair::new(u32::MAX - i as u32, a, b).unwrap())
        .collect();
    let scores = parity.check("extension-offsets", &pairs);
    for (i, r) in scores.results.iter().skip(1).step_by(2).enumerate() {
        assert_eq!(r.score, Score::Complete(u32::from(i % 5 != 0)));
    }
    // Exercise all final-word padding lengths on the same reused buffers.
    let run = b"TGCA".repeat(32);
    for n in 0..16 {
        parity.check(
            &format!("extension-tail-{n}"),
            &[
                Pair::new(7, &run[..n], b"").unwrap(),
                Pair::new(1, &run, &run).unwrap(),
            ],
        );
    }
}

#[test]
fn empty_fixtures_and_development_controls() {
    let mut parity = Parity::new();
    parity.check("empty", &[]);
    let mut hand = vec![];
    let mut expected = vec![];
    for [id, q, c, value, _] in common::fixtures(include_str!("../testdata/golden/scores.tsv")) {
        let pair = Pair::new(id.parse().unwrap(), q.as_bytes(), c.as_bytes()).unwrap();
        let cost = common::cost(pair.query(), pair.candidate());
        assert_eq!(cost, value.parse::<u32>().unwrap());
        expected.push(Score::Complete(cost));
        hand.push(pair);
    }
    let scores = parity.check("hand", &hand);
    assert_eq!(scores.gpu_completed, 13);
    assert!(scores.results.iter().map(|r| r.score).eq(expected));

    let manifest = fs::read_to_string("testdata/golden/maize/manifest.tsv")
        .expect("maize parity incomplete: frozen manifest unavailable");
    assert_eq!(
        sha256(&manifest),
        "55ed05db1946d7d22c4f798aba9a380ec69e66214bd28e8dd5cd11fabefc1316",
        "maize parity incomplete: frozen manifest changed"
    );
    let (pairs, expected) = development::controls(&manifest);
    let controls = parity.check("development", &pairs);
    assert_eq!(controls.gpu_completed, pairs.len());
    assert_eq!(controls.results, expected);
}

#[test]
fn profiling_preserves_order_scores_and_recovery_across_dispatches() {
    let mut control = ExactScorer::new(4).unwrap();
    let mut profiled = ExactScorer::new_profiled(4).unwrap();
    assert_eq!(control.score_limit(), profiled.score_limit());
    assert_eq!(control.timestamp_period_ns(), None);
    let long = vec![b'A'; control.score_limit() as usize + 1];
    let mut pairs = vec![
        Pair::new(42, b"AC", b"AG").unwrap(),
        Pair::new(u32::MAX, &long, b"").unwrap(),
        Pair::new(0, b"", b"").unwrap(),
    ];
    let groups = wgpu::Limits::default().max_compute_workgroups_per_dimension;
    for expected_dispatches in [1, 2] {
        let batch = Batch::new(pairs.clone()).unwrap();
        let expected = control.score(&batch).unwrap();
        let mut phases = Phases::default();
        let actual = profiled.score_profiled(&batch, &mut phases).unwrap();
        assert_eq!(actual.results, expected.results);
        assert_eq!(actual.raw_gpu, expected.raw_gpu);
        assert_eq!(actual.fallback_count, 1);
        assert_eq!(phases.dispatches, expected_dispatches);
        if profiled.timestamp_period_ns().is_none() {
            assert_eq!(phases.gpu_compute_ns, None);
        }
        if expected_dispatches == 1 {
            let mut host_only = Phases::default();
            let scored = control.score_profiled(&batch, &mut host_only).unwrap();
            assert_eq!(scored.results, expected.results);
            assert_eq!(host_only.gpu_compute_ns, None);
            pairs.extend((0..groups).map(|i| Pair::new(i + 100, b"A", b"A").unwrap()));
        }
    }
}

#[test]
fn async_batches_match_synchronous_and_wfa2_across_splits_and_reuse() {
    let mut exact = ExactScorer::new(4).unwrap();
    let mut oracle = CpuScorer::new(1).unwrap();
    let split = exact.gpu().limits().1.max_compute_workgroups_per_dimension;
    let s = exact.score_limit() as usize;
    let query = vec![b'A'; s + 1];
    let other = vec![b'T'; s + 1];
    let mut large: Vec<_> = (0..split - 1)
        .map(|id| Pair::new(id, b"ACGT", b"ACGT").unwrap())
        .collect();
    large.extend([
        Pair::new(split, &query, &other).unwrap(),
        Pair::new(u32::MAX, &query[..s], &other[..s]).unwrap(),
        Pair::new(split + 1, b"", &query).unwrap(),
        Pair::new(split + 2, b"G", b"G").unwrap(),
    ]);
    let mut batches = [
        Batch::new(vec![Pair::new(0, b"A", b"T").unwrap()]).unwrap(),
        Batch::new(large).unwrap(),
        Batch::new(vec![
            Pair::new(0, &query, &other).unwrap(),
            Pair::new(u32::MAX, b"", b"").unwrap(),
        ])
        .unwrap(),
        Batch::new(vec![Pair::new(0, b"T", b"T").unwrap()]).unwrap(),
    ];
    for depth in [2, 1, 2] {
        batches.rotate_left(1);
        let run = stream::score(&mut exact, &batches, depth).unwrap();
        assert_eq!(run.stats.peak_depth, depth);
        assert_eq!(run.stats.submissions, batches.len() + 1);
        assert_eq!(run.stats.batch_ns.len(), batches.len());
        assert_eq!(run.outputs.len(), batches.len());
        for (batch, out) in batches.iter().zip(run.outputs) {
            let reference = exact.score(batch).unwrap();
            let mut truth = oracle.score(batch).unwrap();
            assert_eq!(out.results, truth);
            assert_eq!(out.results, reference.results);
            let mut misses = 0;
            for r in &mut truth {
                if matches!(r.score, Score::Complete(c) if c > s as u32) {
                    r.score = Score::OverLimit;
                    misses += 1;
                }
            }
            assert_eq!(reference.raw_gpu, truth);
            assert_eq!(out.raw_gpu.unwrap(), truth);
            assert_eq!(
                (out.gpu_completed, out.fallback_count),
                (truth.len() - misses, misses)
            );
        }
    }
}

#[test]
fn shared_groups_recover_only_misses_across_uneven_dispatches() {
    let mut oracle = CpuScorer::new(1).unwrap();
    let control = GpuScorer::new().unwrap();
    let s = groups::LIMIT as usize;
    let a = vec![b'A'; s + 1];
    let t = vec![b'T'; s + 1];
    for pairs in groups::PAIRS {
        if !control.supports_pairs_per_group(pairs, groups::LIMIT) {
            continue;
        }
        let gpu = GpuScorer::with_pairs_per_group(pairs, groups::LIMIT).unwrap();
        let split = (gpu.limits().1.max_compute_workgroups_per_dimension * pairs) as usize;
        let mut exact = ExactScorer::with_gpu(gpu, 4).unwrap();
        for len in [split + 3, 1, 7, 6, 5, 3] {
            let batch = Batch::new(
                (0..len)
                    .map(|i| {
                        let id = u32::MAX - i as u32;
                        if i + 5 < len {
                            Pair::new(id, b"A", b"A").unwrap()
                        } else {
                            let n = [s + 1, 0, s, s + 1, 1][len - i - 1];
                            Pair::new(id, &a[..n], &t[..n]).unwrap()
                        }
                    })
                    .collect(),
            )
            .unwrap();
            let mut expected = oracle.score(&batch).unwrap();
            let actual = exact.score(&batch).unwrap();
            assert_eq!(actual.results, expected);
            let mut misses = 0;
            for result in &mut expected {
                if matches!(result.score, Score::Complete(c) if c > groups::LIMIT) {
                    result.score = Score::OverLimit;
                    misses += 1;
                }
            }
            assert_eq!(actual.raw_gpu, expected);
            assert_eq!(
                (actual.gpu_completed, actual.fallback_count),
                (len - misses, misses)
            );
        }
    }
}

#[test]
fn score_limit_boundaries_preserve_ids_and_recover_only_misses() {
    let mut parity = Parity::new();
    let a = vec![b'A'; 289];
    let t = vec![b'T'; 289];
    let mut pairs = vec![];
    for limit in LIMITS {
        for cost in [limit + 1, limit - 1, limit] {
            let n = cost as usize;
            pairs.push(Pair::new(u32::MAX - cost, &a[..n], &t[..n]).unwrap());
            pairs.push(Pair::new(cost, b"", &a[..n - 1]).unwrap());
        }
    }
    let scored = parity.check("capacity-boundaries", &pairs);
    for r in scored.results {
        assert_eq!(r.score, Score::Complete(r.id.min(u32::MAX - r.id)));
    }
}

#[test]
fn inclusive_limit_mixed_all_miss_and_split() {
    let mut parity = Parity::new();
    let s = parity.exact.score_limit() as usize;
    let a = vec![b'A'; s + 1];
    let t = vec![b'T'; s + 1];
    let mixed = [
        Pair::new(98, &a, &t).unwrap(),
        Pair::new(42, &a[..s], &t[..s]).unwrap(),
        Pair::new(0, b"", &a[..s]).unwrap(),
        Pair::new(7, &a[..s - 1], &t[..s - 1]).unwrap(),
        Pair::new(9, &a[..s - 1], b"").unwrap(),
        Pair::new(u32::MAX, &a, b"").unwrap(),
    ];
    let scores = parity.check("mixed", &mixed);
    assert_eq!((scores.gpu_completed, scores.fallback_count), (3, 3));
    assert_eq!(
        scores.results.iter().map(|r| r.score).collect::<Vec<_>>(),
        [s + 1, s, s + 1, s - 1, s, s + 2].map(|c| Score::Complete(c as u32))
    );
    let all = parity.check("all-miss", &[mixed[2], mixed[5], mixed[0]]);
    assert_eq!(all.gpu_completed, 0);
    assert_eq!(minimum_ids(&all.results), Some(vec![0, 98]));

    let groups = wgpu::Limits::default().max_compute_workgroups_per_dimension;
    let mut split: Vec<_> = (0..groups - 1)
        .map(|i| Pair::new(i + 100, b"ACACAC", b"CACACA").unwrap())
        .collect();
    split.extend([mixed[0], mixed[2], mixed[1]]);
    let scores = parity.check("split", &split);
    assert_eq!(scores.fallback_count, 2);
}

fn synthetic() -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut state = SEED;
    let mut next = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        state >> 16
    };
    (0..128)
        .map(|i| {
            let len = if i % 2 == 0 { 150 } else { 1000 };
            let mut a = vec![];
            let mut b = vec![];
            for j in 0..len {
                let base = if i % 8 < 2 {
                    j % 2
                } else {
                    next() as usize % 4
                };
                a.push(b"ACGT"[base]);
                if i % 8 >= 6 {
                    b.push(b"ACGT"[next() as usize % 4]);
                    continue;
                }
                match next() % 100 {
                    0 => continue,
                    1 => b.push(b'G'),
                    2..=5 => {
                        b.push(b"ACGT"[(base + 1) % 4]);
                        continue;
                    }
                    _ => {}
                }
                b.push(b"ACGT"[base]);
            }
            (a, b)
        })
        .collect()
}

#[test]
fn seeded_repeats_swaps_and_reverse_complements() {
    let mut parity = Parity::new();
    let samples = synthetic();
    let reversed: Vec<_> = samples
        .iter()
        .map(|(a, b)| (reverse_complement(a), reverse_complement(b)))
        .collect();
    let mut pairs = vec![];
    for ((a, b), (rc_a, rc_b)) in samples.iter().zip(&reversed) {
        for (q, c) in [(a, b), (b, a), (rc_a, rc_b)] {
            pairs.push(Pair::new(u32::MAX - pairs.len() as u32, q, c).unwrap());
        }
    }
    let scores = parity.check("seeded", &pairs);
    assert!(scores.gpu_completed > 0 && scores.fallback_count > 0);
    for triple in scores.results.chunks_exact(3) {
        assert_eq!(triple[0].score, triple[1].score);
        assert_eq!(triple[0].score, triple[2].score);
    }
}
