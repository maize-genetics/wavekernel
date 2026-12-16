use serde_json::{Value, json};
use std::{
    ffi::OsString,
    process::{Command, ExitCode},
};
use wavekernel::bench::{self, Source};

struct Options {
    full: bool,
    workers: usize,
    source: Source,
    verified: bool,
}

fn options(mut args: impl Iterator<Item = OsString>) -> Option<Options> {
    let mut full = None;
    let mut workers = None;
    let mut source = Source::Synthetic;
    let mut verified = false;
    while let Some(arg) = args.next() {
        match arg.to_str()? {
            "--smoke" if full.is_none() => full = Some(false),
            "--full" if full.is_none() => full = Some(true),
            "--workers" if workers.is_none() => {
                workers = Some(args.next()?.to_str()?.parse().ok()?)
            }
            "--maize" if source == Source::Synthetic => source = Source::MaizeDevelopment,
            "--parity-verified" if !verified => verified = true,
            _ => return None,
        }
    }
    let full = full?;
    let workers = workers.unwrap_or(4);
    if workers < 2 || (verified && !full) {
        return None;
    }
    Some(Options {
        full,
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
        "mode":if config.full {"full"} else {"smoke"}, "source":config.source,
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
    match execute(&config, &mut header) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(reason) => {
            println!("{header}");
            for work in bench::plan(config.source, config.full) {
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
        fallback::ExactScorer,
    };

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
                Engine::Metal => {
                    let scored = self.metal.score(batch).map_err(|e| e.to_string())?;
                    Ok(Output {
                        results: scored.results,
                        raw_gpu: Some(scored.raw_gpu),
                        gpu_completed: scored.gpu_completed,
                        fallback_count: scored.fallback_count,
                        fallback_elapsed: scored.fallback_elapsed,
                    })
                }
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
        println!("{header}");
        let mut engines = Hardware {
            single,
            pool,
            metal,
        };
        let eligible = config.full && config.verified && env!("WK_PROFILE") == "release";
        let mut valid = true;
        for work in bench::plan(config.source, config.full) {
            match bench::measure(&mut engines, work, eligible) {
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
