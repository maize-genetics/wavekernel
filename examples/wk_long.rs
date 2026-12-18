//! Epic 5 CPU worker. Run via `python3 -B tools/wk_long.py smoke --out runs/NAME`.
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{env, error::Error, io::Write, time::Instant};
use wavekernel::{Batch, Pair, Score, cpu::CpuScorer};

#[path = "wk_long/paths.rs"]
mod paths;
#[path = "wk_long/scale.rs"]
mod scale;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const N: usize = 100_000;
const SEED: u64 = 20261218;
const HEADER: &[u8] = b"id\tquery\tcandidate\n";
// Substitutions, deleted bases, inserted bases, in the C export order.
const CASES: [(usize, usize, usize); 10] = [
    (0, 0, 0),
    (100, 0, 0),
    (250, 0, 0),
    (300, 0, 0),
    (1000, 0, 0),
    (5000, 0, 0),
    (10000, 0, 0),
    (0, 5000, 0),
    (950, 5000, 0),
    (0, 5000, 5000),
];

struct Rng(u64);

impl Rng {
    fn word(&mut self) -> usize {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) >> 32) as usize
    }

    fn base(&mut self) -> u8 {
        b"ACGT"[self.word() % 4]
    }
}

struct Input {
    id: u32,
    query: Vec<u8>,
    candidate: Vec<u8>,
}

fn generate(id: u32, seed: u64, (subs, del, ins): (usize, usize, usize)) -> Input {
    let mut rng = Rng(seed);
    let query: Vec<_> = (0..N).map(|_| rng.base()).collect();
    let mut candidate = Vec::with_capacity(N);
    candidate.extend_from_slice(&query[..N / 4]);
    candidate.extend_from_slice(&query[N / 4 + del..3 * N / 4]);
    candidate.extend((0..ins).map(|_| rng.base()));
    candidate.extend_from_slice(&query[3 * N / 4..]);
    let mut positions: Vec<_> = (0..candidate.len()).collect();
    for i in 0..subs {
        let j = i + rng.word() % (positions.len() - i);
        positions.swap(i, j);
        let base = &mut candidate[positions[i]];
        loop {
            let alt = rng.base();
            if *base != alt {
                *base = alt;
                break;
            }
        }
    }
    Input {
        id,
        query,
        candidate,
    }
}

fn pilot(case: usize, trial: usize) -> Input {
    let id = if trial == 0 {
        50 + case
    } else {
        5 * case + trial - 1
    };
    generate(id as u32, SEED + trial as u64, CASES[case])
}

fn panel(n: usize) -> Vec<Input> {
    (0..n)
        .map(|i| {
            if n == 50 {
                pilot(i / 5, i % 5 + 1)
            } else {
                // Nested 1% throughput panels, independent of the five C backgrounds.
                generate(100 + i as u32, SEED + 100 + i as u64, (1000, 0, 0))
            }
        })
        .collect()
}

fn tsv(inputs: &[Input], mut out: impl Write) -> std::io::Result<()> {
    out.write_all(HEADER)?;
    for input in inputs {
        write!(out, "{}\t", input.id)?;
        out.write_all(&input.query)?;
        out.write_all(b"\t")?;
        out.write_all(&input.candidate)?;
        out.write_all(b"\n")?;
    }
    Ok(())
}

// Stream the canonical export into SHA-256 without a second copy of the panel.
#[derive(Default)]
struct Checksum(Sha256);

impl Write for Checksum {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(2 * bytes.len());
    for b in bytes {
        write!(out, "{b:02x}").unwrap();
    }
    out
}

fn measure(cpu: &mut CpuScorer, inputs: &[Input], trial: usize, swapped: bool) -> Result<()> {
    let start = Instant::now();
    let mut pairs = Vec::with_capacity(inputs.len());
    for p in inputs {
        pairs.push(if swapped {
            Pair::new(p.id, &p.candidate, &p.query)?
        } else {
            Pair::new(p.id, &p.query, &p.candidate)?
        });
    }
    if swapped {
        pairs.reverse();
    }
    let batch = Batch::new(pairs)?;
    let construct = start.elapsed();
    let clock = Instant::now();
    let scores = cpu.score(&batch)?;
    let score = clock.elapsed();
    let clock = Instant::now();
    let mut results = Vec::with_capacity(scores.len());
    for record in scores {
        let Score::Complete(cost) = record.score else {
            return Err("incomplete CPU score".into());
        };
        results.push([record.id, cost]);
    }
    let bytes = serde_json::to_vec(&results)?;
    let serialize = clock.elapsed();
    let pipeline = start.elapsed();
    // Trial zero is not in linux.tsv. Recheck it inline, outside all clocks.
    if inputs.len() == 1 && trial == 0 {
        let again = cpu.score(&batch)?;
        if again[0].id != results[0][0] || again[0].score != Score::Complete(results[0][1]) {
            return Err("unstable inline warmup".into());
        }
    }
    println!(
        "{}",
        json!({
            "trial": trial, "swapped_reverse": swapped, "status": "complete",
            "construct": construct.as_nanos(), "score": score.as_nanos(),
            "serialize": serialize.as_nanos(), "pipeline": pipeline.as_nanos(),
            "results_sha256": hex(&Sha256::digest(&bytes)),
            "results": results,
        })
    );
    Ok(())
}

fn prepare(inputs: &[Input], clock: Instant) -> Result<()> {
    let generation = clock.elapsed();
    let mut hash = Checksum::default();
    tsv(inputs, &mut hash)?;
    println!(
        "{}",
        json!({
            "generate": generation.as_nanos(), "input_sha256": hex(&hash.0.finalize()),
            "bases": inputs.iter().map(|p| p.query.len() + p.candidate.len()).sum::<usize>(),
        })
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (workers, n, case) = match args.as_slice() {
        [mode] if mode == "fixtures" => return Ok(tsv(&panel(50), std::io::stdout().lock())?),
        [mode, ..] if mode == "scale" => return scale::run(&args),
        [mode, id] if mode == "maize-dev" => return paths::maize_dev(id.parse()?),
        [mode, case] if mode == "paths" => return paths::run(case.parse()?),
        [mode, case] if mode == "single" => (1, 1, case.parse::<usize>()?),
        [mode, n, workers] if mode == "batch" => (workers.parse()?, n.parse()?, 0),
        _ => {
            return Err(
                "expected fixtures | single CASE | paths CASE | maize-dev ID | batch SIZE WORKERS"
                    .into(),
            );
        }
    };
    if case >= CASES.len()
        || !matches!(workers, 1 | 4 | 10)
        || !matches!(n, 1 | 8 | 32 | 50 | 128)
        || (n == 1 && args[0] != "single")
    {
        return Err("outside the smoke matrix".into());
    }
    let clock = Instant::now();
    let mut cpu = CpuScorer::new(workers)?;
    let setup = clock.elapsed();
    println!(
        "{}",
        json!({
            "command": args, "workers": workers, "size": n, "setup": setup.as_nanos(),
            "unit": "ns", "profile": env!("WK_PROFILE"), "wfa2": env!("WK_WFA2"),
            "rustc": env!("WK_RUSTC"), "seed": SEED,
            "edits": (n == 1).then_some(CASES[case]),
        })
    );
    if n == 1 {
        for trial in 0..=5 {
            let clock = Instant::now();
            let one = [pilot(case, trial)];
            prepare(&one, clock)?;
            measure(&mut cpu, &one, trial, false)?;
        }
    } else {
        let clock = Instant::now();
        let inputs = panel(n);
        prepare(&inputs, clock)?;
        if n == 50 {
            measure(&mut cpu, &inputs, 0, false)?;
            measure(&mut cpu, &inputs, 1, false)?;
            measure(&mut cpu, &inputs, 2, true)?;
        } else {
            for trial in 0..=5 {
                measure(&mut cpu, &inputs, trial, false)?;
            }
        }
    }
    Ok(())
}

#[test]
fn ordered_c_fixture_bytes() {
    let mut hash = Checksum::default();
    tsv(&panel(50), &mut hash).unwrap();
    assert_eq!(
        hex(&hash.0.finalize()),
        "7e2c77c5484052d100933eb8bc9959e39a42f3cda11502012ac250658bd738cb"
    );
}
