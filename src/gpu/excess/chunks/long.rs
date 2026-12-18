//! Epic 5 P5B: same tiled shader and chunk validation, long inputs only.
use super::*;
use diag::metal::{check_long, control, emit, limits, ordered, parse};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::io::Read;

mod caller;

const ARMS: [&str; 4] = ["wfa2", "reduce", "cap640", "tiled"];

#[test]
fn private_long_band_and_invalid_replies() {
    let dna = vec![b'A'; 100_001];
    for n in [14_000, 14_001, 100_000, 100_001] {
        for d in [6000, 6001, 10_000, 10_001] {
            let p = Pair::new(42, &dna[..n], &dna[..n - d]).unwrap();
            assert_eq!(
                Study::Long.admits(&p),
                (14_001..=100_000).contains(&n) && (6001..=10_000).contains(&d)
            );
            assert_eq!(Study::Short.admits(&p), diag::excess_eligible(&p));
        }
    }
    let pair = Pair::new(42, &dna[..100_000], &dna[..93_000]).unwrap();
    let batch = Batch::new(vec![pair]).unwrap();
    let mut cpu = CpuScorer::new(1).unwrap();
    let valid = Raw {
        id: 42,
        status: 1,
        cost: 7001,
    };
    for reply in [
        Err(GpuError::Device("lost".into())),
        Ok((vec![], 1)),
        Ok((vec![Raw { id: 0, ..valid }], 1)),
        Ok((
            vec![Raw {
                status: 2,
                cost: 0,
                ..valid
            }],
            1,
        )),
        Ok((
            vec![Raw {
                cost: 7641,
                ..valid
            }],
            1,
        )),
        Ok((
            vec![Raw {
                status: 3,
                cost: 0,
                ..valid
            }],
            1,
        )), // false exhaustion
    ] {
        let mut once = Some(reply);
        assert!(execute_for(Study::Long, &mut cpu, &batch, 1, |_| once.take().unwrap()).is_err());
    }
}

fn call(
    gpu: &mut Tiled,
    cpu: &mut CpuScorer,
    batch: &Batch<'_>,
    chunk: usize,
) -> Result<Call, String> {
    let transport = &mut gpu.transport;
    transport.check_device().map_err(|e| e.to_string())?;
    let output = execute_for(Study::Long, cpu, batch, chunk, |pairs| {
        transport.run(pairs, &mut ())
    })?;
    transport.check_device().map_err(|e| e.to_string())?;
    Ok(output)
}

fn validate(batch: &Batch<'_>, truth: &[PairResult], output: &Call, chunk: usize) {
    assert_eq!(output.results, truth);
    let expected: Vec<_> = batch
        .pairs
        .iter()
        .zip(truth)
        .enumerate()
        .filter_map(|(i, (p, r))| {
            let Score::Complete(c) = r.score else {
                unreachable!()
            };
            let d = p.query().len().abs_diff(p.candidate().len());
            (c as usize > d + CAP as usize).then_some(i)
        })
        .collect();
    assert_eq!(output.misses, expected);
    assert_eq!(output.dispatches, truth.len().div_ceil(chunk));
}

#[test]
#[ignore = "requires Metal; use tools/wk_long_tiled.py"]
fn measure() -> Result<(), String> {
    assert_eq!(env!("WK_PROFILE"), "release");
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    let (mode, data) = input.split_once('\n').unwrap();
    let (workers, batch) = parse(data);
    assert!(batch.pairs.iter().all(|p| Study::Long.admits(p)));
    let oracle = CpuScorer::new(1).unwrap().score(&batch).unwrap();
    let truth = ordered(&oracle);
    // Compare each active I/D/M state and cross-tile carry before opening Metal.
    let work: Vec<_> = batch
        .pairs
        .iter()
        .zip(&truth)
        .map(|(p, &[_id, cost])| check_long(p, cost))
        .collect();
    let start = Instant::now();
    let mut cpu = CpuScorer::new(workers).unwrap();
    let cpu_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    let (device, queue, adapter) = open(false).map_err(|e| e.to_string())?;
    let granted = device.limits();
    let (pitch, bytes, capacity) =
        capacity_for(Study::Long, CAP, &granted).map_err(|e| e.to_string())?;
    if capacity < MAX_PAIRS {
        return Err("insufficient capacity for the 64-job long study".into());
    }
    let chunk = MAX_PAIRS;
    let mut gpu = Tiled::build(device, queue, CAP, pitch, bytes).map_err(|e| e.to_string())?;
    let gpu_ns = start.elapsed().as_nanos();
    emit(json!({
        "mode":mode,"workers":diag::workers(&cpu),"unit":"ns","arms":ARMS,"setup":[cpu_ns,gpu_ns],
        "rustc":env!("WK_RUSTC"),"wfa2":env!("WK_WFA2"),"oracle":truth,"work":work,
        "input_sha256":crate::digest(Sha256::new_with_prefix(input.as_bytes())),
        "device":{"name":gpu.transport.device.adapter_info().name,"adapter":limits(&adapter),
            "granted":limits(&granted),"pitch":pitch,"scratch":bytes,"capacity":capacity,
            "chunk":chunk,"lanes":LANES,"cap":CAP,"workgroup_bytes":WORKGROUP_BYTES}
    }));
    if mode == "edges" {
        // Original fixtures, then explicit reuse stress. Repeat the first
        // fixture internally and put the final two fixtures at the endpoints.
        let n = truth.len();
        assert!((3..chunk - 1).contains(&n));
        for size in [n, chunk - 1, chunk, chunk + 1, 2 * chunk + 1, 1] {
            let mut pairs = Vec::new();
            let mut expected = Vec::new();
            for i in 0..size {
                let index = if size == n {
                    i
                } else if size == 1 {
                    0
                } else if i == 0 {
                    n - 2
                } else if i + 1 == size {
                    n - 1
                } else {
                    0
                };
                let id = u32::MAX - i as u32;
                let p = batch.pairs[index];
                pairs.push(Pair::new(id, p.query(), p.candidate()).unwrap());
                expected.push(PairResult {
                    id,
                    score: oracle[index].score,
                });
            }
            let probe = Batch::new(pairs).unwrap();
            let output = call(&mut gpu, &mut cpu, &probe, chunk)?;
            validate(&probe, &expected, &output, chunk);
            emit(
                json!({"size":size,"results":ordered(&output.results),"misses":output.misses,
                        "dispatches":output.dispatches,"recovery_ns":output.recovery_ns}),
            );
        }
    } else {
        assert_eq!(mode, "selected");
        for trial in 0..12usize {
            let mut arms = ARMS;
            arms.rotate_left((trial.saturating_sub(2) / 2) % ARMS.len());
            if trial % 2 == 1 {
                arms.reverse();
            }
            for arm in arms {
                let start = Instant::now();
                let output = if arm == "tiled" {
                    call(&mut gpu, &mut cpu, &batch, chunk)?
                } else {
                    Call {
                        results: control(&mut cpu, &batch, arm),
                        dispatches: 0,
                        misses: vec![],
                        recovery_ns: 0,
                    }
                };
                let wall = start.elapsed().as_nanos();
                if arm == "tiled" {
                    validate(&batch, &oracle, &output, chunk);
                } else {
                    assert_eq!(output.results, oracle);
                }
                emit(
                    json!({"trial":trial,"arm":arm,"wall":wall,"results":ordered(&output.results),
                    "misses":output.misses,"dispatches":output.dispatches,"recovery_ns":output.recovery_ns}),
                );
            }
        }
    }
    let b = gpu.transport.buffers[0].as_ref().unwrap();
    emit(
        json!({"scratch":b.results.size()/size_of::<Raw>() as u64*bytes,
                "inputs":b.inputs.size(),"bases":b.bases.size(),
                "results_bytes":b.results.size(),"readback":b.readback.size()}),
    );
    Ok(())
}
