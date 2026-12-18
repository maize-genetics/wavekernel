//! Unrested P2 development matrix. The source map is frozen outside the
//! timer. Neither the planner nor either scorer receives an oracle cost.
use super::*;
use crate::bench::adaptive::Work;
use chunks::{Call, Scaler};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
struct Plan {
    schema: String,
    checksums: [String; 2],
    sources: Vec<(u32, usize, usize, u32)>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    jobs: Vec<(u32, usize)>, // unique runtime ID, index into ordered sources
}

fn cost(r: &PairResult) -> u32 {
    let Score::Complete(cost) = r.score else {
        panic!("unresolved score")
    };
    cost
}

fn measure(
    case: &Case,
    sources: &[(Pair<'_>, u32)],
    cpu: &mut CpuScorer,
    scaler: &mut Scaler,
) -> Result<(), String> {
    let mut pairs = Vec::new();
    let mut truth = Vec::new();
    let mut expected = Vec::new();
    for &(id, index) in &case.jobs {
        let (p, cost) = sources[index];
        if cost > p.query().len().abs_diff(p.candidate().len()) as u32 + CAP {
            expected.push(pairs.len());
        }
        pairs.push(Pair::new(id, p.query(), p.candidate()).unwrap());
        truth.push(PairResult {
            id,
            score: Score::Complete(cost),
        });
    }
    let batch = Batch::new(pairs).unwrap();
    for repeat in 0..12 {
        let mut order = ["cpu", "metal"];
        order.rotate_left((repeat / 2) % 2);
        if repeat % 2 == 1 {
            order.reverse();
        }
        for arm in order {
            let start = Instant::now();
            let call = if arm == "cpu" {
                Call {
                    results: cpu_scores(cpu, &batch)?,
                    misses: vec![],
                    dispatches: 0,
                    recovery_ns: 0,
                }
            } else {
                scaler.exact(cpu, &batch)?
            };
            let elapsed_ns = start.elapsed().as_nanos();
            assert_eq!(call.results, truth);
            if arm == "metal" {
                assert_eq!(call.misses, expected);
            }
            let scores: Vec<_> = call.results.iter().map(|r| (r.id, cost(r))).collect();
            let digest = crate::digest(Sha256::new_with_prefix(
                serde_json::to_vec(&scores).unwrap(),
            ));
            println!(
                "{}",
                json!({
                    "type":"call", "case":case.name, "repeat":repeat, "arm":arm,
                    "elapsed_ns":elapsed_ns, "dispatches":call.dispatches, "scores":digest,
                    "misses":call.misses, "recovery_ns":call.recovery_ns
                })
            );
        }
    }
    // Actual retained allocations, not cumulative bytes submitted.
    let slot = scaler.metal.transport.buffers[0].as_ref().unwrap();
    let count = slot.results.size() / size_of::<Raw>() as u64;
    println!(
        "{}",
        json!({"type":"retained", "case":case.name,
        "scratch":count * scaler.metal.transport.scratch_per_pair,
        "bases":slot.bases.size(), "inputs":slot.inputs.size(),
        "results":slot.results.size(), "readback":slot.readback.size()})
    );
    Ok(())
}

#[test]
#[ignore = "use tools/p2.py dev with the locked development TSVs and Metal"]
fn tiled_scaling() -> Result<(), String> {
    let session = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let bytes = std::fs::read(std::env::var("WK_P2_PLAN").unwrap()).unwrap();
    let plan: Plan = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(plan.schema, "wavekernel-p2-dev-v1");
    let start = Instant::now();
    let mut single = CpuScorer::new(1).unwrap();
    let single_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    let mut cpu = CpuScorer::new(10).unwrap();
    let pool_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    let mut scaler = Scaler::new().map_err(|e| e.to_string())?;
    let metal_ns = start.elapsed().as_nanos();
    let device = &scaler.metal.transport.device;
    let l = device.limits();
    println!(
        "\n{}",
        json!({
            "type":"p2", "session":session, "profile":env!("WK_PROFILE"), "rustc":env!("WK_RUSTC"),
            "plan":crate::digest(Sha256::new_with_prefix(&bytes)), "unit":"ns",
            "wgpu":env!("WK_WGPU"), "wfa2":env!("WK_WFA2"), "adapter":device.adapter_info().name,
            "workers":10, "lanes":LANES, "cap":CAP, "chunk":scaler.chunk,
            "workgroup_bytes":WORKGROUP_BYTES, "scratch_per_pair":scaler.metal.transport.scratch_per_pair,
            "limits":{"storage":l.max_compute_workgroup_storage_size, "buffer":l.max_buffer_size,
                "binding":l.max_storage_buffer_binding_size, "x":l.max_compute_workgroup_size_x,
                "invocations":l.max_compute_invocations_per_workgroup, "groups":l.max_compute_workgroups_per_dimension,
                "bindings":l.max_bindings_per_bind_group,"buffers":l.max_storage_buffers_per_shader_stage},
            "cold_ns":{"single":single_ns,"pool":pool_ns,"metal":metal_ns}
        })
    );

    let inputs = ["mixed", "gap_6001_10000"].map(|cell| {
        Work::Gaps {
            evaluation: false,
            cell,
        }
        .inputs()
    });
    let mut sources = Vec::new();
    let mut verify = |batch: Batch<'_>| -> Result<Vec<u32>, String> {
        let scores = single.score(&batch).map_err(|e| e.to_string())?;
        assert_eq!(scores.len(), batch.pairs.len());
        for (p, r) in batch.pairs.iter().zip(&scores) {
            assert_eq!(p.id(), r.id);
            assert!(!p.query().starts_with(p.candidate()) && !p.candidate().starts_with(p.query()));
        }
        Ok(scores.iter().map(cost).collect())
    };
    for (input, checksum) in inputs.iter().zip(plan.checksums) {
        let (batch, actual) = input.as_ref().map_err(Clone::clone)?.prepare()?;
        assert_eq!(checksum, actual);
        let targets: Vec<_> = batch
            .pairs
            .into_iter()
            .filter(diag::excess_eligible)
            .collect();
        let costs = verify(Batch::new(targets.clone()).unwrap())?;
        sources.extend(targets.into_iter().zip(costs));
    }
    let mut distinct = std::collections::HashSet::new();
    for (p, _) in &sources {
        let (a, b) = (p.query(), p.candidate());
        assert!(distinct.insert(if a.len() < b.len() { (a, b) } else { (b, a) }));
    }
    // Disjoint repeated motifs; verify the actual optimum in both directions.
    let short = b"AC".repeat(320);
    let long = b"GT".repeat(3400);
    let mut edges = vec![];
    for (m, d) in [(638, 6142), (639, 6143), (640, 6144)] {
        let (a, b) = (&short[..m], &long[..m + d]);
        for (q, c) in [(a, b), (b, a)] {
            edges.push(Pair::new(edges.len() as u32, q, c).unwrap());
        }
    }
    let costs = verify(Batch::new(edges.clone()).unwrap())?;
    sources.extend(edges.into_iter().zip(costs));
    let oracle: Vec<_> = sources
        .iter()
        .map(|(p, c)| (p.id(), p.query().len(), p.candidate().len(), *c))
        .collect();
    assert_eq!(oracle, plan.sources);
    println!("{}", json!({"type":"oracle","sources":oracle}));
    for case in &plan.cases {
        measure(case, &sources, &mut cpu, &mut scaler)?;
        // Stop between sizes on excessive live RSS. /usr/bin/time -l also
        // checks the process peak, including transient allocations, at exit.
        let usage = std::process::Command::new("/bin/ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .map_err(|e| e.to_string())?;
        let kib = std::str::from_utf8(&usage.stdout)
            .unwrap()
            .trim()
            .parse::<u64>()
            .unwrap();
        assert!(
            usage.status.success() && (1..=1 << 20).contains(&kib),
            "RSS {kib} KiB"
        );
    }
    Ok(())
}
