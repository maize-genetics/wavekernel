//! Unrested target-only P4 development pilot. Never selects a backend.
use super::*;
use crate::bench::adaptive::Work;
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
#[ignore = "requires M5 Metal and locked development TSVs"]
fn tiled_pilot() -> Result<(), String> {
    let session = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let start = Instant::now();
    let mut single = CpuScorer::new(1).unwrap();
    let single_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    let mut cpu = CpuScorer::new(10).unwrap();
    let pool_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    let mut metal = Tiled::new(CAP).map_err(|e| e.to_string())?;
    let metal_ns = start.elapsed().as_nanos();
    let device = &metal.transport.device;
    let limits = device.limits();
    println!(
        "\n{}",
        json!({
            "type":"p4", "session":session, "profile":env!("WK_PROFILE"), "rustc":env!("WK_RUSTC"),
            "wgpu":env!("WK_WGPU"), "wfa2":env!("WK_WFA2"), "adapter":device.adapter_info().name,
            "workers":10, "lanes":LANES, "cap":CAP, "warmups":2, "trials":10,
            "workgroup_bytes":WORKGROUP_BYTES, "scratch_per_pair":metal.transport.scratch_per_pair,
            "limits":{"storage":limits.max_compute_workgroup_storage_size,
                "buffer":limits.max_buffer_size, "binding":limits.max_storage_buffer_binding_size,
                "x":limits.max_compute_workgroup_size_x, "invocations":limits.max_compute_invocations_per_workgroup,
                "groups":limits.max_compute_workgroups_per_dimension},
            "cold_ns":{"single":single_ns, "pool":pool_ns, "metal":metal_ns}
        })
    );
    for cell in ["mixed", "gap_6001_10000"] {
        let inputs = Work::Gaps {
            evaluation: false,
            cell,
        }
        .inputs()?;
        let (batch, checksum) = inputs.prepare()?;
        let targets: Vec<_> = batch
            .pairs
            .into_iter()
            .filter(diag::excess_eligible)
            .collect();
        let sizes: &[usize] = if cell == "mixed" { &[35, 1, 8] } else { &[64] };
        assert_eq!(targets.len(), sizes[0]);
        // The traffic model counts a sweep for every target. An excess of
        // one alone doesn't distinguish an internal gap from a prefix.
        assert!(targets.iter().all(
            |p| !p.query().starts_with(p.candidate()) && !p.candidate().starts_with(p.query())
        ));
        let full = Batch::new(targets).unwrap();
        let truth = single.score(&full).map_err(|e| e.to_string())?;
        let costs: Vec<_> = truth
            .iter()
            .map(|r| {
                let Score::Complete(cost) = r.score else {
                    panic!("incomplete oracle")
                };
                (r.id, cost)
            })
            .collect();
        println!(
            "{}",
            json!({"type":"panel", "cell":cell, "checksum":checksum, "scores":costs})
        );
        for &n in sizes {
            let batch = Batch::new(full.pairs[..n].to_vec()).unwrap();
            let expected: Vec<_> = batch
                .pairs
                .iter()
                .enumerate()
                .filter_map(|(i, p)| {
                    let d = p.query().len().abs_diff(p.candidate().len()) as u32;
                    (costs[i].1 > d + CAP).then_some(i)
                })
                .collect();
            for repeat in 0..12 {
                let mut order = ["cpu", "metal"];
                order.rotate_left((repeat / 2) % 2);
                if repeat % 2 == 1 {
                    order.reverse();
                }
                for arm in order {
                    let start = Instant::now();
                    let (scores, misses) = if arm == "cpu" {
                        (cpu_scores(&mut cpu, &batch)?, vec![])
                    } else {
                        metal.exact(&mut cpu, &batch)?
                    };
                    let elapsed_ns = start.elapsed().as_nanos();
                    assert_eq!(scores, truth[..n]);
                    if arm == "metal" {
                        assert_eq!(misses, expected);
                    }
                    println!(
                        "{}",
                        json!({"type":"call", "n":n, "repeat":repeat, "arm":arm,
                        "elapsed_ns":elapsed_ns, "misses":misses, "verified":true})
                    );
                }
            }
        }
    }
    Ok(())
}
