use serde_json::{Value, json};
use std::{
    ffi::OsString,
    process::{Command, ExitCode},
};
use wavekernel::bench::{self, Source, profile};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Smoke,
    Full,
    ProfileMetal,
}

struct Options {
    mode: Mode,
    workers: usize,
    source: Source,
    verified: bool,
}

impl Options {
    fn plan(&self) -> Vec<bench::Workload> {
        match self.mode {
            Mode::ProfileMetal => profile::plan(),
            _ => bench::plan(self.source, self.mode == Mode::Full),
        }
    }
}

fn options(mut args: impl Iterator<Item = OsString>) -> Option<Options> {
    let mut mode = None;
    let mut workers = None;
    let mut source = Source::Synthetic;
    let mut verified = false;
    while let Some(arg) = args.next() {
        match arg.to_str()? {
            "--smoke" if mode.is_none() => mode = Some(Mode::Smoke),
            "--full" if mode.is_none() => mode = Some(Mode::Full),
            "--profile-metal" if mode.is_none() => mode = Some(Mode::ProfileMetal),
            "--workers" if workers.is_none() => {
                workers = Some(args.next()?.to_str()?.parse().ok()?)
            }
            "--maize" if source == Source::Synthetic => source = Source::MaizeDevelopment,
            "--parity-verified" if !verified => verified = true,
            _ => return None,
        }
    }
    let mode = mode?;
    let workers = workers.unwrap_or(4);
    if workers < 2
        || (verified && mode != Mode::Full)
        || (mode == Mode::ProfileMetal && source != Source::Synthetic)
    {
        return None;
    }
    Some(Options {
        mode,
        workers,
        source,
        verified,
    })
}

fn command(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    let Some(config) = options(args) else {
        eprintln!("Invalid benchmark arguments. Run 'wavekernel --help' for usage.");
        return ExitCode::from(2);
    };
    let mut header = json!({
        "type":"run", "schema":"wavekernel-bench-v1", "mock":false,
        "mode":if config.mode == Mode::Full {"full"} else {"smoke"}, "source":config.source,
        "seed":(config.source == Source::Synthetic).then_some(bench::SEED),
        "workers":config.workers, "trials":bench::TRIALS, "parity_verified":config.verified,
        "engine_workers":{"single":1,"pool":config.workers,"metal_recovery":config.workers},
        "timing":"host_end_to_end", "gpu_execution_ns":null,
        "chip":command("sysctl",&["-n","machdep.cpu.brand_string"]),
        "memory_bytes":command("sysctl",&["-n","hw.memsize"]).and_then(|v| v.parse::<u64>().ok()),
        "os":command("sw_vers",&["-productVersion"]).or_else(||command("uname",&["-sr"])),
        "versions":{"wavekernel":env!("CARGO_PKG_VERSION"),"rustc":env!("WK_RUSTC"),
            "wgpu":env!("WK_WGPU"),"biodiff-wfa2-sys":env!("WK_WFA2")},
        "build":{"target":env!("WK_TARGET"),"profile":env!("WK_PROFILE"),
            "opt_level":env!("WK_OPT_LEVEL"),"debug":env!("WK_DEBUG"),
            "rustflags":env!("WK_CARGO_ENCODED_RUSTFLAGS"),
            "gpu":cfg!(feature="gpu"),"wfa2":cfg!(feature="wfa2"),"maize":cfg!(feature="maize")}
    });
    if config.mode == Mode::ProfileMetal {
        header["schema"] = json!("wavekernel-metal-profile-v1");
        header["mode"] = json!("profile_metal");
        header["source"] = json!([Source::Synthetic, Source::MaizeDevelopment]);
        header["timing"] = json!("paired_host_end_to_end");
        header["timestamp_period_ns"] = Value::Null;
        header.as_object_mut().unwrap().remove("gpu_execution_ns");
    }
    match execute(&config, &mut header) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(reason) => {
            println!("{header}");
            for work in config.plan() {
                println!(
                    "{}",
                    json!({"type":"unavailable","workload":work,"reason":reason})
                );
            }
            eprintln!("{reason}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(all(feature = "gpu", feature = "wfa2")))]
fn execute(_: &Options, _: &mut Value) -> Result<bool, String> {
    Err("bench requires a Metal device and --features gpu,wfa2".into())
}

#[cfg(all(feature = "gpu", feature = "wfa2"))]
use hardware::execute;

#[cfg(all(feature = "gpu", feature = "wfa2"))]
mod hardware {
    use super::*;
    use std::time::Instant;
    use wavekernel::{
        Batch,
        bench::{Engine, Engines, Output},
        cpu::CpuScorer,
        fallback::{ExactBatch, ExactScorer},
    };

    fn output(scored: ExactBatch) -> Output {
        Output {
            results: scored.results,
            raw_gpu: Some(scored.raw_gpu),
            gpu_completed: scored.gpu_completed,
            fallback_count: scored.fallback_count,
            fallback_elapsed: scored.fallback_elapsed,
        }
    }

    struct Hardware {
        single: CpuScorer,
        pool: CpuScorer,
        metal: ExactScorer,
    }

    impl Engines for Hardware {
        fn is_mock(&self) -> bool {
            false
        }
        fn score_limit(&self) -> u32 {
            self.metal.score_limit()
        }

        fn score(&mut self, engine: Engine, batch: &Batch<'_>) -> Result<Output, String> {
            match engine {
                Engine::Single => self
                    .single
                    .score(batch)
                    .map(Output::cpu)
                    .map_err(|e| e.to_string()),
                Engine::Pool => self
                    .pool
                    .score(batch)
                    .map(Output::cpu)
                    .map_err(|e| e.to_string()),
                Engine::Metal => self
                    .metal
                    .score(batch)
                    .map(output)
                    .map_err(|e| e.to_string()),
            }
        }
    }

    pub(super) fn execute(config: &Options, header: &mut Value) -> Result<bool, String> {
        let start = Instant::now();
        let single = CpuScorer::new(1).map_err(|e| e.to_string())?;
        let single_ns = start.elapsed().as_nanos();
        let start = Instant::now();
        let pool = CpuScorer::new(config.workers).map_err(|e| e.to_string())?;
        let pool_ns = start.elapsed().as_nanos();
        let start = Instant::now();
        let metal = ExactScorer::new(config.workers).map_err(|e| e.to_string())?;
        let metal_ns = start.elapsed().as_nanos();
        let info = metal.adapter_info();
        header["adapter"] = json!(info.name);
        header["backend"] = json!(format!("{:?}", info.backend));
        header["score_limit"] = json!(metal.score_limit());
        header["cold_ns"] = json!({"single":single_ns,"pool":pool_ns,"metal":metal_ns});
        let mut instrumented = if config.mode == Mode::ProfileMetal {
            let start = Instant::now();
            let scorer = ExactScorer::new_profiled(config.workers).map_err(|e| e.to_string())?;
            header["cold_ns"]["metal_profiled"] = json!(start.elapsed().as_nanos());
            if scorer.adapter_info() != info || scorer.score_limit() != metal.score_limit() {
                return Err("profiled Metal configuration differs from control".into());
            }
            header["timestamp_period_ns"] = json!(scorer.timestamp_period_ns());
            Some(scorer)
        } else {
            None
        };
        println!("{header}");
        let mut engines = Hardware {
            single,
            pool,
            metal,
        };
        let eligible =
            config.mode == Mode::Full && config.verified && env!("WK_PROFILE") == "release";
        let mut valid = true;
        for work in config.plan() {
            let report = if let Some(scorer) = &mut instrumented {
                profile::measure(&mut engines, work, |batch, phases| {
                    scorer
                        .score_profiled(batch, phases)
                        .map(output)
                        .map_err(|e| e.to_string())
                })
            } else {
                bench::measure(&mut engines, work, eligible)
            };
            match report {
                Ok(records) => {
                    for row in records {
                        if row["valid"] == false {
                            valid = false;
                        }
                        println!("{row}");
                    }
                }
                Err(reason) => {
                    valid = false;
                    println!(
                        "{}",
                        json!({"type":"error","workload":work,"reason":reason})
                    );
                }
            }
        }
        Ok(valid)
    }
}
