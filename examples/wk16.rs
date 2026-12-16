//! Score only the byte-pinned WK16 panel. Timing is a separate invocation.
#[path = "../tests/common/orientation.rs"]
mod orientation;

use orientation::reverse_complement;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, error::Error, fs, time::Instant};
use wavekernel::{
    Batch, Pair, PairResult, Score,
    bench::{TRIALS, extension::Extension},
    cpu::CpuScorer,
    fallback::{ExactBatch, ExactScorer},
    gpu::GpuScorer,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const MANIFEST: &str = "4e75d728c65ceb7e3ae23a67a329e56c6e222417535de565329b3152a50cad34";
const LIMIT: u32 = 288;
const FOUNDERS: [&str; 2] = ["B97", "Ki11"];

#[derive(Deserialize)]
struct Sequence {
    bases: String,
}

#[derive(Deserialize)]
struct Window {
    locus: String,
    decoy: String,
    length: usize,
    split: String,
    sequences: BTreeMap<String, Sequence>,
}

fn panel() -> Result<Vec<Window>> {
    let text = fs::read_to_string("testdata/golden/maize-v2/manifest.jsonl")?;
    let digest: String = Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if digest != MANIFEST {
        return Err("WK16 manifest differs from the pre-scoring lock".into());
    }
    Ok(text
        .lines()
        .map(serde_json::from_str)
        .collect::<std::result::Result<_, _>>()?)
}

// The manifest fixes the order. IDs survive filtering and permutation:
// each window has B97, Ki11, then the two reciprocal founder decoys.
fn pairs(windows: &[Window]) -> Result<Vec<Pair<'_>>> {
    let mut pairs = Vec::new();
    for (i, w) in windows.iter().enumerate() {
        let other = windows
            .iter()
            .find(|d| {
                d.locus == w.decoy
                    && d.length == w.length
                    && d.split == w.split
                    && d.decoy == w.locus
            })
            .ok_or("missing reciprocal decoy")?;
        for (role, candidate) in [w, other].iter().enumerate() {
            for (j, founder) in FOUNDERS.iter().enumerate() {
                pairs.push(Pair::new(
                    (4 * i + 2 * role + j) as u32,
                    w.sequences["B73"].bases.as_bytes(),
                    candidate.sequences[*founder].bases.as_bytes(),
                )?);
            }
        }
    }
    Ok(pairs)
}

// Independent quadratic affine DP. A new gap costs two, extension one;
// terminal gaps are charged exactly like interior gaps.
fn affine(a: &[u8], b: &[u8]) -> u32 {
    let infinity = u32::MAX / 2;
    let mut best: Vec<_> = (0..=b.len() as u32).map(|n| n + 1).collect();
    best[0] = 0;
    let mut vertical = vec![infinity; best.len()];
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = best[0];
        best[0] = i as u32 + 2;
        let mut horizontal = infinity;
        for (j, y) in b.iter().enumerate() {
            let above = best[j + 1];
            vertical[j + 1] = (above + 2).min(vertical[j + 1] + 1);
            horizontal = (best[j] + 2).min(horizontal + 1);
            best[j + 1] = (diagonal + u32::from(x != y))
                .min(vertical[j + 1])
                .min(horizontal);
            diagonal = above;
        }
    }
    best[b.len()]
}

fn validate(actual: &ExactBatch, expected: &[PairResult]) -> Result<()> {
    if actual.results != expected || actual.raw_gpu.len() != expected.len() {
        return Err("ordered result mismatch".into());
    }
    let mut misses = 0;
    for (raw, reference) in actual.raw_gpu.iter().zip(expected) {
        let Score::Complete(cost) = reference.score else {
            return Err("unresolved reference".into());
        };
        let bounded = if cost > LIMIT {
            misses += 1;
            Score::OverLimit
        } else {
            reference.score
        };
        if raw.id != reference.id || raw.score != bounded {
            return Err(format!("raw classification or cost mismatch at {}", reference.id).into());
        }
    }
    if actual.fallback_count != misses || actual.gpu_completed != expected.len() - misses {
        return Err("invalid recovery counts".into());
    }
    Ok(())
}

fn parity(pairs: &[Pair<'_>], exact: &mut ExactScorer) -> Result<Value> {
    let mut cpu = CpuScorer::new(1)?;
    let costs: Vec<_> = pairs
        .iter()
        .map(|p| affine(p.query(), p.candidate()))
        .collect();
    let rc: Vec<_> = pairs
        .iter()
        .map(|p| {
            (
                reverse_complement(p.query()),
                reverse_complement(p.candidate()),
            )
        })
        .collect();
    let reversed = rc
        .iter()
        .enumerate()
        .map(|(i, (q, c))| Pair::new(i as u32, q, c))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for order in [
        pairs.to_vec(),
        pairs.iter().rev().copied().collect(),
        reversed,
    ] {
        let expected: Vec<_> = order
            .iter()
            .map(|p| PairResult {
                id: p.id(),
                score: Score::Complete(costs[p.id() as usize]),
            })
            .collect();
        let batch = Batch::new(order)?;
        if cpu.score(&batch)? != expected {
            return Err("WFA2 and independent DP disagree".into());
        }
        validate(&exact.score(&batch)?, &expected)?;
    }
    Ok(
        json!({"type":"parity","checks":["forward","reverse_order","reverse_complement"],
        "costs":costs,"fallback":costs.iter().filter(|&&c| c>LIMIT).count(),
        "disagreements":0,"raw_disagreements":0}),
    )
}

fn mixture(
    pairs: Vec<Pair<'_>>,
    size: Option<usize>,
    cpu: &mut CpuScorer,
    exact: &mut ExactScorer,
) -> Result<Value> {
    let ids: Vec<_> = pairs.iter().map(Pair::id).collect();
    let batch = Batch::new(pairs)?;
    let expected = CpuScorer::new(1)?.score(&batch)?;
    let mut trials = vec![];
    for round in 0..TRIALS + 2 {
        let mut cpu_ns = 0;
        let mut metal_ns = 0;
        let mut recovery = None;
        let cpu_first = round % 2 == 0;
        for on_cpu in [cpu_first, !cpu_first] {
            if on_cpu {
                let start = Instant::now();
                let result = cpu.score(&batch)?;
                cpu_ns = start.elapsed().as_nanos();
                if result != expected {
                    return Err("timed WFA2 disagreement".into());
                }
            } else {
                let start = Instant::now();
                let result = exact.score(&batch)?;
                metal_ns = start.elapsed().as_nanos();
                validate(&result, &expected)?;
                recovery = Some((result.fallback_count, result.fallback_elapsed.as_nanos()));
            }
        }
        if round >= 2 {
            let (misses, ns) = recovery.ok_or("missing Metal trial")?;
            trials.push(
                json!({"trial":round-2,"cpu_first":cpu_first,"cpu_ns":cpu_ns,
                "metal_ns":metal_ns,"fallback_count":misses,"fallback_ns":ns,
                "gpu_completed":ids.len()-misses}),
            );
        }
    }
    Ok(json!({"type":"mixture","length":size,"ids":ids,"trials":trials}))
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if env!("WK_PROFILE") != "release"
        || !matches!(args.as_slice(), [a,b]
        if (a == "--parity" || a == "--mixtures") && b == "--parity-verified")
    {
        return Err(
            "use release (--parity | --mixtures) --parity-verified after baseline parity".into(),
        );
    }
    let windows = panel()?;
    let pairs = pairs(&windows)?;
    let gpu = GpuScorer::with_extension(Extension::TwoBit)?;
    if gpu.score_limit() != LIMIT || gpu.workgroup_size() != 64 || gpu.pairs_per_group() != 1 {
        return Err("not the WK15 Metal configuration".into());
    }
    let mut exact = ExactScorer::with_gpu(gpu, 4)?;
    let mut records = vec![json!({"schema":"wk16-v1","type":"run","manifest":MANIFEST,
        "adapter":exact.adapter_info().name,"backend":format!("{:?}", exact.adapter_info().backend),
        "score_limit":LIMIT,"encoding":"two_bit","recovery_workers":4,"profiling":false,
        "parity_verified":true,"profile":env!("WK_PROFILE"),"cpu_workers":if args[0]=="--parity" {1} else {10}})];
    if args[0] == "--parity" {
        records.push(parity(&pairs, &mut exact)?);
    } else {
        let mut cpu = CpuScorer::new(10)?;
        for size in [Some(150), Some(1000), None] {
            let selected = pairs
                .iter()
                .copied()
                .filter(|p| {
                    let w = &windows[p.id() as usize / 4];
                    w.split == "performance" && size.is_none_or(|n| w.length == n)
                })
                .collect();
            records.push(mixture(selected, size, &mut cpu, &mut exact)?);
        }
    }
    for record in records {
        println!("{record}");
    }
    Ok(())
}

#[test]
fn independent_dp_matches_small_exhaustive_gap_reference() {
    #[path = "../tests/common/mod.rs"]
    mod common;
    for [_, a, b, cost, _] in common::fixtures(include_str!("../testdata/golden/scores.tsv")) {
        assert_eq!(
            affine(a.as_bytes(), b.as_bytes()),
            cost.parse::<u32>().unwrap()
        );
        assert_eq!(
            affine(a.as_bytes(), b.as_bytes()),
            common::cost(a.as_bytes(), b.as_bytes())
        );
    }
}
