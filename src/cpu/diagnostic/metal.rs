//! Epic 5 P5. Test-only CPU controls and ordinary Metal comparison.
pub(crate) use super::excess::check_long;
use super::*;
use crate::bench::{
    extension::Extension,
    preprocess::reduce::{Reduction, reduce},
    profile::Phases,
};
use crate::{fallback, gpu::GpuScorer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

const ARMS: [&str; 4] = ["wfa2", "reduce", "byte", "two_bit"];

// Keep libtest capture for the adapter's informational stderr. Write only
// the machine-readable observations directly to the launcher's stdout.
pub(crate) fn emit(record: Value) {
    writeln!(std::io::stdout().lock(), "\nP5 {record}").unwrap();
}

pub(crate) fn limits(l: &wgpu::Limits) -> Value {
    json!({
        "storage": l.max_compute_workgroup_storage_size,
        "width": l.max_compute_workgroup_size_x,
        "invocations": l.max_compute_invocations_per_workgroup,
        "groups": l.max_compute_workgroups_per_dimension,
        "buffer": l.max_buffer_size, "binding": l.max_storage_buffer_binding_size,
        "storage_buffers": l.max_storage_buffers_per_shader_stage,
    })
}

pub(crate) fn device(gpu: &GpuScorer) -> Value {
    let (adapter, granted) = gpu.limits();
    json!({
        "name": gpu.adapter_info().name, "adapter": limits(adapter), "granted": limits(&granted),
        "limit": gpu.score_limit(), "lanes": gpu.workgroup_size(),
        "pairs_per_group": gpu.pairs_per_group(), "workgroup_bytes": gpu.workgroup_storage_bytes(),
    })
}

fn reduced(
    p: &Pair<'_>,
    align: impl FnOnce(&Pair<'_>) -> Result<PairResult, CpuError>,
) -> Result<PairResult, CpuError> {
    match reduce(*p) {
        Reduction::Direct(c) | Reduction::Certified(c) => Ok(PairResult {
            id: p.id(),
            score: Score::Complete(c),
        }),
        Reduction::Residual(r) => align(&r),
    }
}

// Pre-admitted long pairs only. Preserve exhaustion for the mixed caller's
// joint bypass/recovery queue, rather than immediately restarting each job.
pub(crate) fn capped(cpu: &mut CpuScorer, batch: &Batch<'_>) -> Vec<PairResult> {
    parallel(cpu, batch, None, Instant::now(), |p| {
        Ok(PairResult {
            id: p.id(),
            score: excess::bounded_cost(p.query(), p.candidate(), 640)
                .map_or(Score::OverLimit, Score::Complete),
        })
    })
    .unwrap()
}

pub(crate) fn control(cpu: &mut CpuScorer, batch: &Batch<'_>, arm: &str) -> Vec<PairResult> {
    if arm == "wfa2" {
        return cpu.score(batch).unwrap();
    }
    if arm == "cap640" {
        // P3 on the pre-admitted P5B panel, with the same pool as recovery.
        return parallel(
            cpu,
            batch,
            None,
            Instant::now(),
            |p| match excess::bounded_cost(p.query(), p.candidate(), 640) {
                Some(cost) => Ok(PairResult {
                    id: p.id(),
                    score: Score::Complete(cost),
                }),
                None => score_on_worker(p),
            },
        )
        .unwrap();
    }
    assert_eq!(arm, "reduce");
    batch
        .score_with(|pairs| match &mut cpu.0 {
            Execution::Serial(a) => pairs.iter().map(|p| reduced(p, |r| a.align(r))).collect(),
            Execution::Parallel(pool) => pool.install(|| {
                pairs
                    .par_iter()
                    .map(|p| reduced(p, score_on_worker))
                    .collect()
            }),
        })
        .unwrap()
}

pub(crate) fn ordered(results: &[PairResult]) -> Vec<[u32; 2]> {
    results
        .iter()
        .map(|r| match r.score {
            Score::Complete(cost) => [r.id, cost],
            Score::OverLimit => panic!("unresolved ID {}", r.id),
        })
        .collect()
}

fn check_raw(
    d: &fallback::Dispatch,
    batch: &Batch<'_>,
    oracle: &[PairResult],
    limit: u32,
) -> Vec<(usize, u32, Option<u32>)> {
    let mut raw = Vec::new();
    let mut misses = 0;
    for (i, p) in batch.pairs.iter().enumerate() {
        let diff = p.query().len().abs_diff(p.candidate().len());
        if diff != 0 && diff >= limit as usize {
            continue;
        }
        let j = raw.len();
        assert_eq!(d.indices[j], i);
        let result = d.raw[j];
        assert_eq!(result.id, p.id());
        let Score::Complete(cost) = oracle[i].score else {
            unreachable!()
        };
        let status = match result.score {
            Score::Complete(c) => Some(c),
            Score::OverLimit => None,
        };
        assert_eq!(status, (cost <= limit).then_some(cost), "ID {}", p.id());
        misses += usize::from(status.is_none());
        raw.push((i, result.id, status));
    }
    assert_eq!(d.raw.len(), raw.len());
    assert_eq!(d.indices.len(), raw.len());
    assert_eq!(d.batch.submitted, raw.len());
    assert_eq!(d.batch.bypassed, oracle.len() - raw.len());
    assert_eq!(d.batch.gpu_completed, raw.len() - misses);
    assert_eq!(d.batch.recovered, misses);
    raw
}

pub(crate) fn parse(input: &str) -> (usize, Batch<'_>) {
    let mut lines = input.lines();
    let count = lines.next().unwrap().parse::<usize>().unwrap();
    let batch = Batch::new(
        lines
            .map(|line| {
                let mut cols = line.split('\t');
                let id = cols.next().unwrap().parse().unwrap();
                let q = cols.next().unwrap().as_bytes();
                let c = cols.next().unwrap().as_bytes();
                assert!(cols.next().is_none() && q.len().max(c.len()) <= 100_000);
                Pair::new(id, q, c).unwrap()
            })
            .collect(),
    )
    .unwrap();
    (count, batch)
}

#[test]
#[ignore = "requires Metal; use tools/wk_long_metal.py"]
fn measure() {
    assert_eq!(env!("WK_PROFILE"), "release");
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    let (count, batch) = parse(&input);
    let oracle = CpuScorer::new(1).unwrap().score(&batch).unwrap();
    let start = Instant::now();
    let mut cpu = CpuScorer::new(count).unwrap();
    let cpu_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    let mut byte = GpuScorer::with_extension(Extension::Byte).unwrap();
    let byte_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    let mut packed = GpuScorer::with_extension(Extension::TwoBit).unwrap();
    let packed_ns = start.elapsed().as_nanos();
    assert_eq!(device(&byte), device(&packed));
    emit(json!({
        "device":device(&byte), "workers":workers(&cpu), "unit":"ns", "arms":ARMS,
        "setup":[cpu_ns, byte_ns, packed_ns], "oracle":ordered(&oracle),
        "rustc":env!("WK_RUSTC"), "wfa2":env!("WK_WFA2"),
        "input_sha256":crate::digest(Sha256::new_with_prefix(input.as_bytes())),
    }));

    // Two warmups, ten paired trials, then one separate host phase trace.
    // The initial empty-batch probe needs only the latter.
    let first = if oracle.is_empty() { 12 } else { 0 };
    for trial in first..=12 {
        let mut arms = ARMS;
        if (2..12).contains(&trial) {
            arms.rotate_left(((trial - 2) / 2) % ARMS.len());
        }
        if trial % 2 == 1 {
            arms.reverse();
        }
        for arm in arms {
            let gpu = match arm {
                "byte" => &mut byte,
                "two_bit" => &mut packed,
                _ => {
                    let start = Instant::now();
                    let scores = control(&mut cpu, &batch, arm);
                    let wall = start.elapsed().as_nanos();
                    assert_eq!(scores, oracle);
                    emit(json!({"trial":trial,"arm":arm,"wall":wall,"results":ordered(&scores)}));
                    continue;
                }
            };
            let limit = gpu.score_limit();
            let mut phases = Phases::default();
            let start = Instant::now();
            let d = if trial == 12 {
                fallback::route(
                    &batch,
                    limit,
                    true,
                    |_, b| cpu.score(b),
                    |b| gpu.score_profiled(b, &mut phases),
                )
            } else {
                fallback::dispatch(&batch, &mut cpu, gpu, true)
            }
            .unwrap();
            let wall = start.elapsed().as_nanos();
            assert_eq!(d.batch.results, oracle, "{arm} trial {trial}");
            let raw = check_raw(&d, &batch, &oracle, limit);
            let mut row = json!({
                "trial":trial,"arm":arm,"wall":wall,"results":ordered(&d.batch.results),
                "raw":raw,"completed":d.batch.gpu_completed,"bypassed":d.batch.bypassed,
                "recovered":d.batch.recovered,"recovery_ns":d.recovery.as_nanos(),
            });
            if trial == 12 {
                row["trace"] = json!({
                    "phases":phases,"copies":phases.transfers,
                    "bypass_ns":d.cpu.as_nanos(),"gpu_ns":d.gpu.as_nanos(),
                    "merge_ns":d.restore.as_nanos(),
                });
            }
            emit(row);
        }
    }
}
