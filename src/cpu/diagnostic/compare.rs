//! Epic 6 P4. Only the driver supplies inputs; no expected costs reach this process.
use crate::cpu::{Aligner, Alignment, CpuAligner, CpuError, CpuScorer};
use crate::{Batch, Pair, PairResult, Score};
use rayon::prelude::*;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{cell::RefCell, error::Error, io::Read, time::Instant};

enum Engine {
    Scores(CpuScorer),
    Paths(CpuAligner),
    Pool(rayon::ThreadPool),
    NativeScore(Aligner),
    NativePath(CpuAligner),
}

enum Results {
    Scores(Vec<PairResult>),
    Paths(Vec<Alignment>),
}

// Mirror the CLI's thread confinement and lazy handle reuse across batches.
fn on_worker(pair: &Pair<'_>) -> Result<Alignment, CpuError> {
    thread_local! {
        static WORKER: RefCell<Option<CpuAligner>> = const { RefCell::new(None) };
    }
    WORKER.with_borrow_mut(|slot| {
        let cpu = match slot {
            Some(cpu) => cpu,
            None => slot.insert(CpuAligner::new()?),
        };
        cpu.align(pair)
    })
}

#[test]
#[ignore = "P4 development control; use tools/wk_long_compare.py"]
fn measure() -> Result<(), Box<dyn Error>> {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let (config, data) = input.split_once('\n').ok_or("missing panel")?;
    let (arm, workers, size): (String, usize, usize) = serde_json::from_str(config)?;
    assert!(matches!(workers, 1 | 4 | 10) && (1..=16).contains(&size));
    let pairs = data
        .lines()
        .enumerate()
        .map(|(i, line)| {
            let mut fields = line.split('\t');
            let _external = fields.next().unwrap();
            let q = fields.next().unwrap().as_bytes();
            let r = fields.next().unwrap().as_bytes();
            assert!(fields.next().is_none());
            Pair::new(i as u32, q, r)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let batches = pairs
        .chunks(size)
        .map(|chunk| Batch::new(chunk.to_vec()))
        .collect::<Result<Vec<_>, _>>()?;
    let start = Instant::now();
    let mut cpu = match (arm.as_str(), workers) {
        ("api-score", _) => Engine::Scores(CpuScorer::new(workers)?),
        ("api-path", 1) => Engine::Paths(CpuAligner::new()?),
        ("api-path", _) => Engine::Pool(
            rayon::ThreadPoolBuilder::new()
                .num_threads(workers)
                .build()?,
        ),
        ("native-score", 1) => Engine::NativeScore(Aligner::new()?),
        ("native-path", 1) => Engine::NativePath(CpuAligner::new()?),
        _ => return Err("unsupported arm".into()),
    };
    let setup = start.elapsed().as_nanos();
    let (mut compute, mut convert, mut validate) = (0, 0, 0);
    let mut elapsed = 0;
    let mut rows = Vec::new();
    let mut serialize = 0;
    for batch in &batches {
        let start = Instant::now();
        let results = match &mut cpu {
            Engine::Scores(cpu) => Results::Scores(cpu.score(batch)?),
            Engine::Paths(cpu) => Results::Paths(
                batch
                    .pairs
                    .iter()
                    .map(|p| cpu.align(p))
                    .collect::<Result<_, _>>()?,
            ),
            Engine::Pool(pool) => Results::Paths(pool.install(|| {
                batch
                    .pairs
                    .par_iter()
                    .map(on_worker)
                    .collect::<Result<_, _>>()
            })?),
            Engine::NativeScore(cpu) => {
                let mut scores = Vec::new();
                for p in &batch.pairs {
                    // The same pinned native entry point, including status / buffer checks.
                    let clock = Instant::now();
                    let score = cpu.run(p.id(), p.query(), p.candidate())?.score;
                    compute += clock.elapsed().as_nanos();
                    let clock = Instant::now();
                    let cost = score
                        .checked_neg()
                        .and_then(|v| u32::try_from(v).ok())
                        .ok_or("invalid native score")?;
                    scores.push(PairResult {
                        id: p.id(),
                        score: Score::Complete(cost),
                    });
                    convert += clock.elapsed().as_nanos();
                }
                Results::Scores(scores)
            }
            Engine::NativePath(cpu) => {
                let mut paths = Vec::new();
                for p in &batch.pairs {
                    let (path, times) = cpu.align_profiled(p)?;
                    compute += times.traceback.as_nanos();
                    convert += times.encode.as_nanos();
                    validate += times.validate.as_nanos();
                    paths.push(path);
                }
                Results::Paths(paths)
            }
        };
        elapsed += start.elapsed().as_nanos();
        let start = Instant::now();
        match results {
            Results::Scores(scores) => {
                for score in scores {
                    let Score::Complete(cost) = score.score else {
                        return Err("incomplete control".into());
                    };
                    rows.push(json!([score.id, cost]));
                }
            }
            Results::Paths(paths) => {
                for path in paths {
                    let cigar: String = path.runs.iter().map(ToString::to_string).collect();
                    rows.push(json!([
                        path.id,
                        path.cost,
                        path.query_end,
                        path.candidate_end,
                        path.rescored,
                        path.runs.len(),
                        cigar
                    ]));
                }
            }
        }
        serialize += start.elapsed().as_nanos();
    }
    let start = Instant::now();
    let results = serde_json::to_string(&rows)?;
    serialize += start.elapsed().as_nanos();
    let header = json!({"arm": arm, "workers": workers, "batch": size, "unit": "ns",
        "input": crate::digest(Sha256::new().chain_update(data)),
        "stages": {"setup": setup, "elapsed": elapsed, "compute": compute,
                   "convert": convert, "validate": validate, "serialize": serialize}});
    println!("P4 {header}\nROWS {results}");
    Ok(())
}
