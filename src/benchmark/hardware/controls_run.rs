use super::*;
use controls::{ControlEngines, Method};
use extension::Extension;
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::time::{SystemTime, UNIX_EPOCH};

impl ControlEngines for Hardware {
    fn select_pipeline(&mut self, extension: Extension, limit: u32) -> Result<(), String> {
        self.select(widths::CONTROL, limit, 1, extension)
    }
}

pub(super) fn telemetry(condition: &str, point: &str) -> Value {
    // Non-privileged observations, never inside a trial. Missing is not zero.
    let read = |program, args: &[&str]| command(program, args).filter(|s| !s.is_empty());
    json!({
        "type":"telemetry", "condition":condition, "point":point,
        "power_source":read("pmset", &["-g", "batt"])
            .and_then(|text| text.lines().next().map(str::to_owned)),
        "power_settings":read("pmset", &["-g", "custom"]),
        "thermal":read("pmset", &["-g", "therm"]),
        "memory_pressure":read("memory_pressure", &["-Q"])
    })
}

pub(super) fn session(header: &mut Value, attest_rest: bool) -> Result<(), String> {
    let exe = std::env::current_exe()
        .and_then(std::fs::read)
        .map_err(|e| e.to_string())?;
    let mut digest = String::with_capacity(64);
    for byte in Sha256::digest(exe) {
        write!(digest, "{byte:02x}").unwrap();
    }
    header["binary_sha256"] = json!(digest);
    header["host_label"] = json!(std::env::var("WK_BENCH_HOST").ok());
    header["rested"] = json!(attest_rest && std::env::var("WK_RESTED").as_deref() == Ok("1"));
    // WK29 runs several blocks in one process. Never count a block
    // boundary as a separate rested launch.
    static SESSION: std::sync::OnceLock<u128> = std::sync::OnceLock::new();
    header["session"] = json!(SESSION.get_or_init(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    }));
    Ok(())
}

pub(super) fn execute(
    engines: &mut Hardware,
    header: &mut Value,
    mode: Mode,
) -> Result<bool, String> {
    let variance = mode == Mode::MetalVariance;
    let requested = if matches!(mode, Mode::Structural { .. }) {
        structural::METHODS.to_vec()
    } else {
        controls::methods(variance)
    };
    let gpu = engines.metal.gpu();
    let (adapter, device) = gpu.limits();
    header["adapter_limits"] = limits(adapter);
    header["device_limits"] = limits(&device);
    header.as_object_mut().unwrap().remove("score_limit");
    session(header, variance)?;
    let mut methods = Vec::new();
    let mut skipped = Vec::new();
    let mut profiled = None;
    for method in requested {
        let (encoding, bound) = match method {
            Method::Pool => {
                methods.push(method);
                continue;
            }
            Method::Metal { extension, limit } => (extension, limit),
            Method::Profiled => (Extension::TwoBit, capacity::CONTROL),
        };
        if !gpu.supports_score_limit(bound) {
            skipped.push(json!({"method":method,"reason":"exceeds granted workgroup storage"}));
            continue;
        }
        let on = method == Method::Profiled;
        let storage = if !on && (encoding, bound) == (gpu.extension(), gpu.score_limit()) {
            gpu.workgroup_storage_bytes()
        } else {
            let start = Instant::now();
            let next = if on {
                GpuScorer::with_extension_profiled(encoding)
            } else {
                GpuScorer::with_extension_limit(encoding, bound)
            }
            .map_err(|e| e.to_string())?;
            if next.adapter_info() != gpu.adapter_info()
                || next.limits() != gpu.limits()
                || next.workgroup_size() != widths::CONTROL
                || next.pairs_per_group() != 1
                || next.score_limit() != bound
                || next.extension() != encoding
            {
                return Err(format!("inconsistent Metal pipeline: {method:?}"));
            }
            let bytes = next.workgroup_storage_bytes();
            let scorer =
                ExactScorer::with_gpu(next, crossover::RECOVERY).map_err(|e| e.to_string())?;
            header["cold_ns"][format!("metal_{}", methods.len())] =
                json!(start.elapsed().as_nanos());
            if on {
                header["timestamp_period_ns"] = json!(scorer.timestamp_period_ns());
                profiled = Some(scorer);
            } else {
                engines.variants.push(scorer);
            }
            bytes
        };
        header["workgroup_storage_bytes"][bound.to_string()] = json!(storage);
        methods.push(method);
    }
    header["methods"] = json!(methods);
    header["skipped"] = json!(skipped);
    if let Mode::Structural { round, large } = mode {
        if methods != structural::METHODS {
            return Err("structural benchmark requires both Metal limits".into());
        }
        let mut plan = structural::plan(large);
        if round == 2 {
            plan.reverse();
        }
        header["plan"] = json!(plan);
        println!("{header}");
        println!("{}", telemetry("ordinary", "before"));
        for work in plan {
            for record in structural::measure(engines, work, structural::SEEDS[round - 1])? {
                println!("{record}");
            }
        }
        println!("{}", telemetry("ordinary", "after"));
        return Ok(true);
    }
    println!("{header}");
    let conditions: &[&str] = if variance {
        &["initial", "sustained"]
    } else {
        &["ordinary"]
    };
    for &condition in conditions {
        if condition == "sustained" {
            match controls::sustain(engines) {
                Ok(row) => println!("{row}"),
                Err(reason) => {
                    println!(
                        "{}",
                        json!({"type":"error","stage":"conditioning","reason":reason})
                    );
                    return Ok(false);
                }
            }
        }
        println!("{}", telemetry(condition, "before"));
        for control in controls::plan(variance) {
            let records = controls::measure(engines, control, &methods, |batch, phases| {
                profiled
                    .as_mut()
                    .ok_or("no profiled pipeline")?
                    .score_profiled(batch, phases)
                    .map(output)
                    .map_err(|e| e.to_string())
            });
            match records {
                Ok(rows) => {
                    for row in rows {
                        println!("{row}");
                    }
                }
                Err(reason) => {
                    println!(
                        "{}",
                        json!({"type":"error","control":control,"reason":reason})
                    );
                    return Ok(false);
                }
            }
        }
        println!("{}", telemetry(condition, "after"));
    }
    Ok(true)
}
