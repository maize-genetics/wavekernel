//! Epic 6 P6. Development scores only; no public dispatch policy.
use super::*;
use crate::bench::profile::Phases;
use crate::gpu::profile::Timer;
use serde::Serialize;

const MIXED: [&str; 7] = [
    "wfa2", "reduce", "cap640", "ordinary", "tiled", "split", "overlap",
];

#[derive(Default, Serialize)]
struct Stages {
    group: u128,
    bounded: u128,
    bypass: u128,
    residual: u128,
    restore: u128,
    recovered: Vec<u32>,
    phases: Phases,
}

fn tiled(
    gpu: &mut Tiled,
    batch: &Batch<'_>,
    phases: &mut Phases,
) -> Result<Vec<PairResult>, GpuError> {
    let mut raw = Vec::with_capacity(batch.pairs.len());
    for chunk in batch.pairs.chunks(MAX_PAIRS) {
        let mut timer = Timer::new(phases, None);
        let (records, count) = gpu.transport.run(chunk, &mut timer)?;
        if count != 1 || records.len() != chunk.len() {
            return Err(GpuError::Device("invalid tiled dispatch size".into()));
        }
        for (record, p) in records.into_iter().zip(chunk) {
            let score = match record.decode(p, CAP)? {
                Outcome::Complete(cost) => Score::Complete(cost),
                Outcome::Exhausted => Score::OverLimit,
            };
            raw.push(PairResult { id: p.id(), score });
        }
        timer.mark(|p| &mut p.decoding_ns);
    }
    gpu.transport.check_device()?;
    Ok(raw)
}

fn subset<'a>(batch: &Batch<'a>, positions: &[usize]) -> Batch<'a> {
    Batch {
        pairs: positions.iter().map(|&i| batch.pairs[i]).collect(),
    }
}

fn routed(
    cpu: &mut CpuScorer,
    ordinary: &mut GpuScorer,
    gpu: &mut Tiled,
    batch: &Batch<'_>,
    arm: &str,
) -> (Vec<PairResult>, Vec<PairResult>, Stages) {
    let start = Instant::now();
    let mut times = Stages::default();
    let (sent, bypass): (Vec<_>, Vec<_>) = (0..batch.pairs.len()).partition(|&i| {
        let p = &batch.pairs[i];
        if arm == "ordinary" {
            !p.length_exceeds(ordinary.score_limit())
        } else {
            Study::Long.admits(p)
        }
    });
    let jobs = subset(batch, &sent);
    let mut results = vec![
        PairResult {
            id: 0,
            score: Score::OverLimit
        };
        batch.pairs.len()
    ];
    times.group = start.elapsed().as_nanos();
    let start = Instant::now();
    let raw = match arm {
        "cap640" => diag::metal::capped(cpu, &jobs),
        "ordinary" => ordinary.score_profiled(&jobs, &mut times.phases).unwrap(),
        "tiled" => tiled(gpu, &jobs, &mut times.phases).unwrap(),
        "split" | "overlap" => std::thread::scope(|s| {
            // Only the GPU moves to a helper. All WFA2 calls stay on the
            // same configured pool. A miss cannot join the bypass queue yet.
            let device = s.spawn(|| {
                let start = Instant::now();
                let raw = tiled(gpu, &jobs, &mut times.phases).unwrap();
                (raw, start.elapsed().as_nanos())
            });
            let mut score_bypass = || {
                let start = Instant::now();
                let initial = cpu.score(&subset(batch, &bypass)).unwrap();
                for (&i, result) in bypass.iter().zip(initial) {
                    results[i] = result;
                }
                times.bypass = start.elapsed().as_nanos();
            };
            if arm == "overlap" {
                score_bypass();
            }
            let (raw, ns) = device.join().unwrap();
            if arm == "split" {
                score_bypass();
            }
            times.bounded = ns;
            raw
        }),
        _ => unreachable!(),
    };
    if !matches!(arm, "split" | "overlap") {
        times.bounded = start.elapsed().as_nanos();
    }
    let start = Instant::now();
    assert_eq!(raw.len(), sent.len());
    for (&i, &r) in sent.iter().zip(&raw) {
        assert_eq!(r.id, batch.pairs[i].id());
        results[i] = r;
    }
    let remaining: Vec<_> = (0..results.len())
        .filter(|&i| results[i].score == Score::OverLimit)
        .collect();
    times.restore = start.elapsed().as_nanos();
    if !remaining.is_empty() {
        let start = Instant::now();
        let exact = cpu.score(&subset(batch, &remaining)).unwrap();
        times.residual = start.elapsed().as_nanos();
        let start = Instant::now();
        for (i, result) in remaining.into_iter().zip(exact) {
            results[i] = result;
        }
        for (&i, r) in sent.iter().zip(&raw) {
            if r.score == Score::OverLimit {
                let p = batch.pairs[i];
                let limit = if arm == "ordinary" {
                    ordinary.score_limit() as usize
                } else {
                    p.query().len().abs_diff(p.candidate().len()) + CAP as usize
                };
                assert!(matches!(results[i].score, Score::Complete(c) if c as usize > limit));
                times.recovered.push(r.id);
            }
        }
        times.restore += start.elapsed().as_nanos();
    }
    (results, raw, times)
}

#[test]
#[ignore = "requires Metal; tools/wk_long_dispatch.py"]
fn measure() {
    assert_eq!(env!("WK_PROFILE"), "release");
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    let (mode, data) = input.split_once('\n').unwrap();
    let (workers, batch) = parse(data);
    let arms = match mode {
        "strict" => MIXED.as_slice(),
        "synthetic" => ARMS.as_slice(),
        _ => panic!("unexpected workload"),
    };
    let truth = CpuScorer::new(1).unwrap().score(&batch).unwrap();
    let start = Instant::now();
    let mut cpu = CpuScorer::new(workers).unwrap();
    let cpu_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    let mut ordinary = GpuScorer::with_extension(Extension::TwoBit).unwrap();
    let ordinary_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    let (device, queue, adapter) = open(false).unwrap();
    let granted = device.limits();
    let (pitch, bytes, capacity) = capacity_for(Study::Long, CAP, &granted).unwrap();
    assert!(capacity >= MAX_PAIRS);
    let mut gpu = Tiled::build(device, queue, CAP, pitch, bytes).unwrap();
    let gpu_ns = start.elapsed().as_nanos();
    emit(json!({
        "mode":mode,"workers":diag::workers(&cpu),"unit":"ns","arms":arms,
        "setup":[cpu_ns,ordinary_ns,gpu_ns],"oracle":ordered(&truth),
        "rustc":env!("WK_RUSTC"),"wfa2":env!("WK_WFA2"),
        "input_sha256":crate::digest(Sha256::new_with_prefix(data.split_once('\n').unwrap().1)),
        "ordinary":diag::metal::device(&ordinary),
        "device":{"name":gpu.transport.device.adapter_info().name,"adapter":limits(&adapter),
            "granted":limits(&granted),"pitch":pitch,"scratch":bytes,"capacity":capacity,
            "chunk":MAX_PAIRS,"lanes":LANES,"cap":CAP,"workgroup_bytes":WORKGROUP_BYTES}
    }));
    for trial in 0..12usize {
        let mut order = arms.to_vec();
        order.rotate_left((trial.saturating_sub(2) / 2) % arms.len());
        if trial % 2 == 1 {
            order.reverse();
        }
        for arm in order {
            let start = Instant::now();
            let (scores, raw, times) = match arm {
                "wfa2" | "reduce" => (control(&mut cpu, &batch, arm), vec![], Stages::default()),
                _ => routed(&mut cpu, &mut ordinary, &mut gpu, &batch, arm),
            };
            let wall = start.elapsed().as_nanos();
            assert_eq!(scores, truth);
            let raw: Vec<_> = raw
                .iter()
                .map(|r| match r.score {
                    Score::Complete(c) => [r.id, 1, c],
                    Score::OverLimit => [r.id, if arm == "ordinary" { 2 } else { 3 }, 0],
                })
                .collect();
            emit(
                json!({"trial":trial,"arm":arm,"wall":wall,"results":ordered(&scores),
                        "raw":raw,"stages":times,"copies":times.phases.transfers}),
            );
        }
    }
    let b = gpu.transport.buffers[0].as_ref().unwrap();
    emit(
        json!({"scratch":b.results.size()/size_of::<Raw>() as u64*bytes,
                "inputs":b.inputs.size(),"bases":b.bases.size(),
                "results_bytes":b.results.size(),"readback":b.readback.size()}),
    );
}
