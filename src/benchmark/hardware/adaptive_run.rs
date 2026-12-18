use super::*;
use extension::Extension;

pub(super) fn execute(
    mode: Mode,
    header: &mut Value,
    mut single: CpuScorer,
    mut pool: CpuScorer,
) -> Result<bool, String> {
    controls_run::session(header, true)?;
    let start = Instant::now();
    let mut recovery = CpuScorer::new(crossover::RECOVERY).map_err(|e| e.to_string())?;
    header["cold_ns"]["recovery"] = json!(start.elapsed().as_nanos());
    let mut pipelines = Vec::<GpuScorer>::new();
    let limits = match mode {
        Mode::Adaptive(study) => study.limits(),
        Mode::WorkOrder { .. } => &[capacity::CONTROL],
        _ => unreachable!(),
    };
    for &limit in limits {
        let start = Instant::now();
        let gpu =
            GpuScorer::with_extension_limit(Extension::TwoBit, limit).map_err(|e| e.to_string())?;
        header["cold_ns"][format!("metal_{limit}")] = json!(start.elapsed().as_nanos());
        if gpu.score_limit() != limit
            || gpu.extension() != Extension::TwoBit
            || gpu.workgroup_size() != widths::CONTROL
            || gpu.pairs_per_group() != 1
            || pipelines.first().is_some_and(|first| {
                first.adapter_info() != gpu.adapter_info() || first.limits() != gpu.limits()
            })
        {
            return Err(format!("inconsistent Metal configuration at S={limit}"));
        }
        header["workgroup_storage_bytes"][limit.to_string()] = json!(gpu.workgroup_storage_bytes());
        pipelines.push(gpu);
    }
    let info = pipelines[0].adapter_info();
    header["adapter"] = json!(info.name);
    header["backend"] = json!(format!("{:?}", info.backend));
    record_pipeline(&pipelines[0], header);
    println!("{header}");
    println!("{}", controls_run::telemetry("ordinary", "before"));
    if let Mode::WorkOrder { diagnostic, excess } = mode {
        let measure = if excess {
            adaptive::measure_excess
        } else {
            adaptive::measure_work_order
        };
        let result = measure(
            diagnostic,
            &mut single,
            &mut recovery,
            &mut pool,
            &mut pipelines[0],
            |row| println!("{row}"),
        );
        if let Err(reason) = result {
            println!("{}", json!({"type":"error","reason":reason}));
            return Ok(false);
        }
        println!("{}", controls_run::telemetry("ordinary", "after"));
        return Ok(true);
    }
    let Mode::Adaptive(study) = mode else {
        unreachable!()
    };
    for work in adaptive::plan(study) {
        let rows = adaptive::measure_hardware(
            study,
            work,
            &mut single,
            &mut pool,
            &mut recovery,
            &mut pipelines,
        );
        match rows {
            Ok(rows) => {
                for mut row in rows {
                    if row["type"] == "collapse_diagnostic" {
                        // Process snapshot after the cell, not a per-arm peak.
                        let pid = std::process::id().to_string();
                        row["post_cell_rss_kib"] = json!(
                            command("ps", &["-o", "rss=", "-p", &pid])
                                .and_then(|s| s.trim().parse::<u64>().ok())
                        );
                    }
                    println!("{row}");
                }
            }
            Err(reason) => {
                println!("{}", json!({"type":"error","work":work,"reason":reason}));
                return Ok(false);
            }
        }
    }
    println!("{}", controls_run::telemetry("ordinary", "after"));
    Ok(true)
}
