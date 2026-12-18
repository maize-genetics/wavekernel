use serde_json::{Value, json};
use std::{
    ffi::OsString,
    process::{Command, ExitCode},
};
use wavekernel::bench::{
    self, Source,
    adaptive::{self, Study},
    capacity, controls, crossover, extension, groups, preprocess, profile, selection, stream,
    structural, sweet_spot, widths,
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Smoke,
    Full,
    ProfileMetal,
    WorkgroupSizes,
    ScoreLimits,
    Extensions,
    PairsPerGroup,
    AsyncBatches,
    Crossover,
    CrossoverPlan,
    Selection,
    PackedLimits,
    MetalVariance,
    SweetSpot { round: usize, full: bool },
    Structural { round: usize, large: bool },
    Preprocess { primary: bool, round: usize },
    WorkOrder { diagnostic: bool, excess: bool },
    Wk29 { confirmation: bool },
    Adaptive(Study),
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
            Mode::WorkgroupSizes => widths::plan(),
            Mode::ScoreLimits => capacity::plan(),
            Mode::Extensions => extension::plan(),
            Mode::PairsPerGroup => groups::plan(),
            Mode::AsyncBatches => stream::plan(),
            _ => bench::plan(self.source, self.mode == Mode::Full),
        }
    }
}

fn experiment_round(arg: OsString) -> Option<usize> {
    match arg.to_str()? {
        "1" => Some(1),
        "2" => Some(2),
        _ => None,
    }
}

fn options(mut args: impl Iterator<Item = OsString>) -> Option<Options> {
    let mut mode = None;
    let mut workers = None;
    let mut source = Source::Synthetic;
    let mut verified = false;
    let mut evaluation = false;
    while let Some(arg) = args.next() {
        match arg.to_str()? {
            "--smoke" if mode.is_none() => mode = Some(Mode::Smoke),
            "--full" if mode.is_none() => mode = Some(Mode::Full),
            "--profile-metal" if mode.is_none() => mode = Some(Mode::ProfileMetal),
            "--workgroup-sizes" if mode.is_none() => mode = Some(Mode::WorkgroupSizes),
            "--score-limits" if mode.is_none() => mode = Some(Mode::ScoreLimits),
            "--extensions" if mode.is_none() => mode = Some(Mode::Extensions),
            "--pairs-per-group" if mode.is_none() => mode = Some(Mode::PairsPerGroup),
            "--async-batches" if mode.is_none() => mode = Some(Mode::AsyncBatches),
            "--crossover" if mode.is_none() => mode = Some(Mode::Crossover),
            "--crossover-plan" if mode.is_none() => mode = Some(Mode::CrossoverPlan),
            "--selection" if mode.is_none() => mode = Some(Mode::Selection),
            "--packed-limits" if mode.is_none() => mode = Some(Mode::PackedLimits),
            "--metal-variance" if mode.is_none() => mode = Some(Mode::MetalVariance),
            flag @ ("--wk29" | "--wk29-check") if mode.is_none() => {
                mode = Some(Mode::Wk29 {
                    confirmation: flag == "--wk29",
                });
            }
            flag @ ("--sweet-spot" | "--sweet-spot-full") if mode.is_none() => {
                mode = Some(Mode::SweetSpot {
                    round: experiment_round(args.next()?)?,
                    full: flag == "--sweet-spot-full",
                });
            }
            flag @ ("--structural" | "--structural-50k") if mode.is_none() => {
                mode = Some(Mode::Structural {
                    round: experiment_round(args.next()?)?,
                    large: flag == "--structural-50k",
                });
            }
            flag @ ("--preprocess" | "--preprocess-50k") if mode.is_none() => {
                mode = Some(Mode::Preprocess {
                    primary: flag == "--preprocess-50k",
                    round: experiment_round(args.next()?)?,
                });
            }
            "--progressive" if mode.is_none() => mode = Some(Mode::Adaptive(Study::Progressive)),
            "--similarity" if mode.is_none() => mode = Some(Mode::Adaptive(Study::Similarity)),
            "--hybrid" if mode.is_none() => mode = Some(Mode::Adaptive(Study::Hybrid)),
            "--overlap" if mode.is_none() => mode = Some(Mode::Adaptive(Study::Overlap)),
            "--excess-overlap" if mode.is_none() => {
                mode = Some(Mode::Adaptive(Study::ExcessOverlap))
            }
            "--prescreen" if mode.is_none() => mode = Some(Mode::Adaptive(Study::Prescreen)),
            "--index-reuse" if mode.is_none() => mode = Some(Mode::Adaptive(Study::IndexReuse)),
            "--sparse-screen" if mode.is_none() => mode = Some(Mode::Adaptive(Study::SparseScreen)),
            "--selective-screen" if mode.is_none() => {
                mode = Some(Mode::Adaptive(Study::SelectiveScreen))
            }
            "--length-matched" if mode.is_none() => {
                mode = Some(Mode::Adaptive(Study::LengthMatched))
            }
            flag @ ("--work-order" | "--work-order-trace" | "--excess" | "--excess-trace")
                if mode.is_none() =>
            {
                mode = Some(Mode::WorkOrder {
                    diagnostic: flag.ends_with("-trace"),
                    excess: flag.starts_with("--excess"),
                });
            }
            "--evaluation" if !evaluation => evaluation = true,
            "--workers" if workers.is_none() => {
                workers = Some(args.next()?.to_str()?.parse().ok()?)
            }
            "--maize" if source == Source::Synthetic => source = Source::MaizeDevelopment,
            "--parity-verified" if !verified => verified = true,
            _ => return None,
        }
    }
    let mode = match (mode?, evaluation, verified) {
        (Mode::Adaptive(Study::Prescreen), true, true) => {
            Mode::Adaptive(Study::PrescreenEvaluation)
        }
        (Mode::Adaptive(Study::LengthMatched), true, true) => {
            Mode::Adaptive(Study::LengthMatchedEvaluation)
        }
        (
            Mode::WorkOrder {
                diagnostic: false,
                excess: true,
            },
            true,
            true,
        ) => Mode::Adaptive(Study::ExcessEvaluation),
        (Mode::Adaptive(Study::IndexReuse), true, true) => {
            Mode::Adaptive(Study::IndexReuseEvaluation)
        }
        (Mode::Adaptive(Study::SparseScreen), true, true) => {
            Mode::Adaptive(Study::SparseScreenEvaluation)
        }
        (Mode::Adaptive(Study::SelectiveScreen), true, true) => {
            Mode::Adaptive(Study::SelectiveScreenEvaluation)
        }
        (_, true, _) => return None,
        (
            Mode::WorkOrder { .. }
            | Mode::Wk29 { .. }
            | Mode::Adaptive(Study::Overlap | Study::ExcessOverlap),
            _,
            false,
        ) => {
            return None;
        }
        (mode, false, _) => mode,
    };
    if matches!(
        mode,
        Mode::Crossover
            | Mode::CrossoverPlan
            | Mode::Selection
            | Mode::PackedLimits
            | Mode::MetalVariance
            | Mode::SweetSpot { .. }
            | Mode::Structural { .. }
            | Mode::Preprocess { .. }
            | Mode::WorkOrder { .. }
            | Mode::Wk29 { .. }
            | Mode::Adaptive(_)
    ) && workers.is_some()
    {
        return None;
    }
    let workers = workers.unwrap_or(
        if matches!(
            mode,
            Mode::Selection
                | Mode::PackedLimits
                | Mode::MetalVariance
                | Mode::Structural { .. }
                | Mode::Preprocess { .. }
                | Mode::WorkOrder { .. }
                | Mode::Wk29 { .. }
                | Mode::Adaptive(_)
        ) {
            selection::WORKERS
        } else {
            4
        },
    );
    if workers < 2
        || (verified && matches!(mode, Mode::Smoke | Mode::ProfileMetal | Mode::CrossoverPlan))
        || (!matches!(mode, Mode::Smoke | Mode::Full) && source != Source::Synthetic)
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
    let Some(mut config) = options(args) else {
        eprintln!("Invalid benchmark arguments. Run 'wavekernel --help' for usage.");
        return ExitCode::from(2);
    };
    if config.mode == Mode::CrossoverPlan {
        println!("{}", crossover::manifest());
        return ExitCode::SUCCESS;
    }
    if let Mode::Wk29 { confirmation } = config.mode {
        if !cfg!(all(feature = "gpu", feature = "wfa2", feature = "maize"))
            || env!("WK_PROFILE") != "release"
            || !std::env::var("WK_BENCH_HOST").is_ok_and(|h| !h.trim().is_empty())
            || (std::env::var("WK_RESTED").as_deref() == Ok("1")) != confirmation
        {
            eprintln!(
                "WK29 requires release --all-features, WK_BENCH_HOST and WK_RESTED=1 only for a rested --wk29 launch"
            );
            return ExitCode::FAILURE;
        }
        // One process, one attestation and one RSS measurement. Each block
        // drops its pools and pipelines before constructing the next.
        let blocks = [
            config.mode,
            Mode::Adaptive(Study::OverlapConfirmation),
            Mode::Adaptive(Study::ExcessConfirmation),
            Mode::Adaptive(Study::ExcessEvaluation),
            Mode::Adaptive(Study::SelectiveScreenEvaluation),
        ];
        for mode in blocks.into_iter().take(if confirmation { 5 } else { 2 }) {
            config.mode = mode;
            let status = run_block(&config, Some(confirmation));
            if status != ExitCode::SUCCESS {
                return status;
            }
        }
        return ExitCode::SUCCESS;
    }
    run_block(&config, None)
}

fn run_block(config: &Options, series: Option<bool>) -> ExitCode {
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
    if let Some(confirmation) = series {
        header["wk29"] = json!(if confirmation {
            "confirmation"
        } else {
            "check"
        });
    }
    if matches!(
        config.mode,
        Mode::ProfileMetal
            | Mode::WorkgroupSizes
            | Mode::Extensions
            | Mode::PairsPerGroup
            | Mode::AsyncBatches
    ) {
        header["source"] = json!([Source::Synthetic, Source::MaizeDevelopment]);
        header["timing"] = json!("paired_host_end_to_end");
    }
    if matches!(
        config.mode,
        Mode::WorkgroupSizes | Mode::ScoreLimits | Mode::AsyncBatches
    ) {
        header["pairs_per_workgroup"] = json!(1);
        header["encoding"] = json!("byte");
        header["profiling"] = json!(false);
    }
    if let Mode::SweetSpot { round, full } = config.mode {
        header["schema"] = json!("wavekernel-sweet-spot-v1");
        header["mode"] = json!("sweet_spot");
        header["round"] = json!(round);
        header["full"] = json!(full);
        header["seed"] = json!(sweet_spot::SEEDS[round - 1]);
        header["methods"] = json!(sweet_spot::METHODS);
        header["workers"] = json!([4, 10]);
        header["engine_workers"] =
            json!({"single":1,"pool":[4,10],"metal_recovery":crossover::RECOVERY});
        header["timing"] = json!("paired_host_end_to_end");
        header["warmups"] = json!(2);
        header["encoding"] = json!("two_bit");
        header["lanes"] = json!(widths::CONTROL);
        header["pairs_per_workgroup"] = json!(1);
    } else if let Mode::Structural { round, large } = config.mode {
        header["schema"] = json!("wavekernel-structural-v1");
        header["mode"] = json!("structural");
        header["source"] = json!("synthetic_and_b73_development_segments");
        header["round"] = json!(round);
        header["large"] = json!(large);
        header["seed"] = json!(structural::SEEDS[round - 1]);
        header["backbone_bp"] = json!(structural::BACKBONE);
        header["timing"] = json!("paired_host_end_to_end");
        header["engine_workers"]["metal_recovery"] = json!(crossover::RECOVERY);
        header["warmups"] = json!(2);
        header["lanes"] = json!(widths::CONTROL);
        header["pairs_per_workgroup"] = json!(1);
    } else if let Mode::Preprocess { primary, round } = config.mode {
        header["schema"] = json!("wavekernel-preprocess-v1");
        header["mode"] = json!(if primary { "primary" } else { "pilot" });
        header["round"] = json!(round);
        header["seed"] = json!(preprocess::SEEDS[round - 1]);
        header["backbone"] = json!(preprocess::BACKBONE);
        header["plan"] = json!(preprocess::plan(primary, round));
        header["methods"] = json!(preprocess::METHODS);
        header["timing"] = json!("paired_host_end_to_end");
        header["engine_workers"]["metal_recovery"] = json!(crossover::RECOVERY);
        header["engine_workers"]["preprocess"] = json!(config.workers);
        header["warmups"] = json!(2);
        header["encoding"] = json!(extension::Extension::TwoBit);
    } else if let Mode::WorkOrder { diagnostic, excess } = config.mode {
        header["schema"] = json!(if excess {
            "wavekernel-excess-v1"
        } else {
            "wavekernel-work-order-v1"
        });
        header["mode"] = json!(if excess { "excess" } else { "work_order" });
        header["diagnostic"] = json!(diagnostic);
        header["source"] = json!("maize_gaps_development_mixed");
        header["seed"] = Value::Null;
        header["workers"] = json!([crossover::RECOVERY, config.workers]);
        header["engine_workers"] = json!({"single":1,"pool":[4,10],"length_bypass":[4,10]});
        header["limits"] = json!([capacity::CONTROL]);
        header["max_pairs"] = json!(adaptive::MAX_PAIRS);
        header["max_bases"] = json!(adaptive::MAX_BASES);
        header["timing"] = json!("paired_host_end_to_end");
        header["warmups"] = json!(2);
        header["revision"] = json!(command("git", &["rev-parse", "HEAD"]));
        header["modified"] = json!(command("git", &["status", "--porcelain", "--", "src"]));
    } else if let Mode::Wk29 { confirmation } = config.mode {
        header["schema"] = json!("wavekernel-wk29-rank-v1");
        header["mode"] = json!("wk29_rank");
        header["source"] = json!(if confirmation {
            "wk24_confirmation"
        } else {
            "wk24_development"
        });
        header["timing"] = json!("paired_host_end_to_end");
        header["seed"] = Value::Null;
        header["warmups"] = json!(2);
        header["workers"] = json!([1, 4, 10]);
        header["engine_workers"] = json!({"cpu":[1,4,10],"metal":1});
        header["revision"] = json!(command("git", &["rev-parse", "HEAD"]));
        header["modified"] = json!(command("git", &["status", "--porcelain", "--", "src"]));
    } else if let Mode::Adaptive(study) = config.mode {
        header["schema"] = json!("wavekernel-adaptive-v1");
        header["mode"] = json!(study);
        header["methods"] = json!(study.methods());
        header["plan"] = json!(adaptive::plan(study));
        header["limits"] = json!(study.limits());
        header["source"] = json!(match study {
            Study::Progressive | Study::OverlapConfirmation => "synthetic",
            Study::ExcessOverlap => "maize_gaps_development_mixed_and_synthetic",
            Study::ExcessConfirmation => "wk29_gaps_confirmation",
            Study::Prescreen
            | Study::LengthMatched
            | Study::SparseScreen
            | Study::SelectiveScreen => "maize_gaps_development",
            Study::IndexReuse | Study::Overlap => "maize_gaps_and_wk24_development_and_synthetic",
            Study::PrescreenEvaluation
            | Study::LengthMatchedEvaluation
            | Study::ExcessEvaluation
            | Study::IndexReuseEvaluation
            | Study::SparseScreenEvaluation
            | Study::SelectiveScreenEvaluation => "maize_gaps_evaluation",
            _ => "synthetic_and_wk24_development",
        });
        header["seed"] = Value::Null;
        header["max_pairs"] = json!(adaptive::MAX_PAIRS);
        header["max_bases"] = json!(adaptive::MAX_BASES);
        header["timing"] = json!("paired_host_end_to_end");
        header["engine_workers"]["metal_recovery"] = json!(crossover::RECOVERY);
        header["engine_workers"]["split_shared_pool"] = json!(config.workers);
        if study.matched() {
            let four = crossover::RECOVERY;
            let ten = config.workers;
            header["workers"] = json!([four, ten]);
            header["engine_workers"] = json!({
                "single":1, "pool4":four, "metal4":four, "length_bypass4":four,
                "pool":ten, "metal":ten, "length_bypass":ten
            });
            if study.excess() {
                header["engine_workers"]["excess_pool4"] = json!(four);
                header["engine_workers"]["excess_bypass4"] = json!(four);
                header["engine_workers"]["excess_pool"] = json!(ten);
                header["engine_workers"]["excess_bypass"] = json!(ten);
            }
        }
        if study.shared_recovery() {
            header["engine_workers"]["metal_recovery"] = json!(config.workers);
        }
        if !study.offline_methods().is_empty() {
            header["offline_only"] = json!(study.offline_methods());
        }
        if study.matched() || study.shared_recovery() {
            header["revision"] = json!(command("git", &["rev-parse", "HEAD"]));
            header["modified"] = json!(command("git", &["status", "--porcelain", "--", "src"]));
        }
        header["warmups"] = json!(2);
    } else if matches!(config.mode, Mode::PackedLimits | Mode::MetalVariance) {
        let variance = config.mode == Mode::MetalVariance;
        header["schema"] = json!("wavekernel-controls-v1");
        header["mode"] = json!(if variance {
            "metal_variance"
        } else {
            "packed_limits"
        });
        header["plan"] = json!(controls::plan(variance));
        header["requested"] = json!(controls::methods(variance));
        header["seed"] = Value::Null;
        header["timing"] = json!("paired_host_end_to_end");
        header["engine_workers"]["metal_recovery"] = json!(crossover::RECOVERY);
        header["lanes"] = json!(widths::CONTROL);
        header["pairs_per_workgroup"] = json!(1);
        header["warmups"] = json!(2);
    } else if config.mode == Mode::Selection {
        header["schema"] = json!("wavekernel-selection-v1");
        header["mode"] = json!("selection");
        header["plan"] = json!(selection::plan());
        header["seed"] = Value::Null;
        header["timing"] = json!("paired_host_end_to_end");
        header["engine_workers"]["metal_recovery"] = json!(crossover::RECOVERY);
        header["profiling"] = json!(false);
    } else if config.mode == Mode::Crossover {
        header["schema"] = json!("wavekernel-crossover-v1");
        header["mode"] = json!("crossover");
        header["plan"] = crossover::manifest();
        header["seed"] = Value::Null;
        header["source"] = json!([Source::Synthetic, Source::MaizeDevelopment]);
        header["timing"] = json!("paired_host_end_to_end");
        header["workers"] = json!(crossover::POOLS);
        header["engine_workers"] = json!({"single":1, "pool":crossover::POOLS,
            "metal_recovery":crossover::RECOVERY});
        header["profiling"] = json!(false);
    } else if config.mode == Mode::AsyncBatches {
        header["schema"] = json!("wavekernel-async-batches-v1");
        header["mode"] = json!("async_batches");
        header["depths"] = json!([1, 2]);
        header["batch_counts"] = json!([1, stream::BATCHES]);
        header["lanes"] = json!(widths::CONTROL);
        header["timing"] = json!("host_fill_to_drain");
    } else if config.mode == Mode::PairsPerGroup {
        header["schema"] = json!("wavekernel-pairs-per-group-v1");
        header["mode"] = json!("pairs_per_group");
        header["requested_pairs_per_group"] = json!(groups::PAIRS);
        header["lanes"] = json!(widths::CONTROL);
        header["score_limit"] = json!(groups::LIMIT);
        header["encoding"] = json!("byte");
        header["profiling"] = json!(false);
    } else if config.mode == Mode::Extensions {
        header["schema"] = json!("wavekernel-extensions-v1");
        header["mode"] = json!("extensions");
        header["extensions"] = json!(extension::VARIANTS);
        header["lanes"] = json!(widths::CONTROL);
        header["pairs_per_workgroup"] = json!(1);
        header["timestamp_period_ns"] = Value::Null;
        header.as_object_mut().unwrap().remove("gpu_execution_ns");
    } else if config.mode == Mode::ScoreLimits {
        header["schema"] = json!("wavekernel-score-limits-v1");
        header["mode"] = json!("score_limits");
        header["timing"] = json!("paired_host_end_to_end");
        header["requested_limits"] = json!(capacity::LIMITS);
        header["control_limit"] = json!(capacity::CONTROL);
        header["lanes"] = json!(widths::CONTROL);
    } else if config.mode == Mode::WorkgroupSizes {
        header["schema"] = json!("wavekernel-workgroup-sizes-v1");
        header["mode"] = json!("workgroup_sizes");
        header["requested_lanes"] = json!(widths::LANES);
        header["control_lanes"] = json!(widths::CONTROL);
    } else if config.mode == Mode::ProfileMetal {
        header["schema"] = json!("wavekernel-metal-profile-v1");
        header["mode"] = json!("profile_metal");
        header["timestamp_period_ns"] = Value::Null;
        header.as_object_mut().unwrap().remove("gpu_execution_ns");
    }
    match execute(config, &mut header) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(reason) => {
            println!("{header}");
            if matches!(
                config.mode,
                Mode::Selection
                    | Mode::PackedLimits
                    | Mode::MetalVariance
                    | Mode::SweetSpot { .. }
                    | Mode::Structural { .. }
                    | Mode::Preprocess { .. }
                    | Mode::WorkOrder { .. }
                    | Mode::Wk29 { .. }
                    | Mode::Adaptive(_)
            ) {
                println!("{}", json!({"type":"unavailable","reason":reason}));
            } else if config.mode == Mode::Crossover {
                for cell in crossover::plan() {
                    println!(
                        "{}",
                        json!({"type":"unavailable","workload":cell,
                        "reason":cell.skip().unwrap_or(&reason)})
                    );
                }
            } else {
                for work in config.plan() {
                    println!(
                        "{}",
                        json!({"type":"unavailable","workload":work,"reason":reason})
                    );
                }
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
    mod adaptive_run;
    mod controls_run;
    mod wk29_rank;
    use super::*;
    use std::time::Instant;
    use wavekernel::{
        Batch,
        bench::{Engine, Engines, Output},
        cpu::CpuScorer,
        fallback::{ExactBatch, ExactScorer},
        gpu::{GpuError, GpuScorer},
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
        pool_workers: usize,
        other_pools: Vec<(usize, CpuScorer)>,
        metal: ExactScorer,
        variants: Vec<ExactScorer>,
    }

    impl crossover::PoolEngines for Hardware {
        fn select_pool(&mut self, workers: usize) -> Result<(), String> {
            if self.pool_workers != workers {
                let (count, pool) = self
                    .other_pools
                    .iter_mut()
                    .find(|(n, _)| *n == workers)
                    .ok_or_else(|| format!("missing {workers}-worker pool"))?;
                std::mem::swap(&mut self.pool_workers, count);
                std::mem::swap(&mut self.pool, pool);
            }
            Ok(())
        }
    }

    impl Hardware {
        fn select(
            &mut self,
            lanes: u32,
            limit: u32,
            pairs: u32,
            extension: extension::Extension,
        ) -> Result<(), String> {
            let matches = |s: &ExactScorer| {
                s.gpu().workgroup_size() == lanes
                    && s.score_limit() == limit
                    && s.gpu().pairs_per_group() == pairs
                    && s.gpu().extension() == extension
            };
            if !matches(&self.metal) {
                let next = self
                    .variants
                    .iter_mut()
                    .find(|s| matches(s))
                    .ok_or_else(|| {
                        format!(
                            "no compiled pipeline for {lanes} lanes, S={limit}, {pairs} pairs/group, {extension:?}"
                        )
                    })?;
                std::mem::swap(&mut self.metal, next);
            }
            Ok(())
        }
    }

    impl widths::WidthEngines for Hardware {
        fn select_width(&mut self, lanes: u32) -> Result<(), String> {
            self.select(
                lanes,
                self.metal.score_limit(),
                1,
                extension::Extension::Byte,
            )
        }
    }

    impl capacity::CapacityEngines for Hardware {
        fn select_limit(&mut self, limit: u32) -> Result<(), String> {
            self.select(widths::CONTROL, limit, 1, extension::Extension::Byte)
        }
    }

    impl groups::GroupEngines for Hardware {
        fn select_pairs(&mut self, pairs: u32) -> Result<(), String> {
            self.select(
                widths::CONTROL,
                groups::LIMIT,
                pairs,
                extension::Extension::Byte,
            )
        }
    }

    impl stream::StreamEngines for Hardware {
        fn stream(&mut self, depth: usize, batches: &[Batch<'_>]) -> Result<stream::Run, String> {
            let scorer = match depth {
                1 => &mut self.metal,
                2 => self
                    .variants
                    .first_mut()
                    .ok_or("missing depth-two scorer")?,
                _ => return Err("unsupported stream depth".into()),
            };
            stream::score(scorer, batches, depth)
        }
    }

    impl extension::ExtensionEngines for Hardware {
        fn select_extension(&mut self, variant: extension::Extension) -> Result<(), String> {
            if self.metal.gpu().extension() != variant {
                let next = self
                    .variants
                    .iter_mut()
                    .find(|s| s.gpu().extension() == variant)
                    .ok_or_else(|| format!("no compiled pipeline for {variant:?}"))?;
                std::mem::swap(&mut self.metal, next);
            }
            Ok(())
        }
    }

    fn prepare_extensions(
        engines: &mut Hardware,
        workers: usize,
        header: &mut Value,
    ) -> Result<Vec<ExactScorer>, String> {
        let control = engines.metal.gpu();
        let (adapter, device) = control.limits();
        header["adapter_limits"] = limits(adapter);
        header["device_limits"] = limits(&device);
        header["workgroup_storage_bytes"] = json!(control.workgroup_storage_bytes());
        let mut profiled = Vec::new();
        for variant in extension::VARIANTS {
            for on in [false, true] {
                if !on && variant == control.extension() {
                    continue;
                }
                let start = Instant::now();
                let gpu = if on {
                    GpuScorer::with_extension_profiled(variant)
                } else {
                    GpuScorer::with_extension(variant)
                }
                .map_err(|e| e.to_string())?;
                if gpu.adapter_info() != control.adapter_info()
                    || gpu.limits() != control.limits()
                    || gpu.score_limit() != control.score_limit()
                    || gpu.workgroup_size() != control.workgroup_size()
                    || gpu.extension() != variant
                {
                    return Err(format!("inconsistent Metal configuration for {variant:?}"));
                }
                let scorer = ExactScorer::with_gpu(gpu, workers).map_err(|e| e.to_string())?;
                let elapsed = start.elapsed().as_nanos();
                let suffix = if on { "_profiled" } else { "" };
                let name = json!(variant);
                header["cold_ns"][format!("metal_{}{suffix}", name.as_str().unwrap())] =
                    json!(elapsed);
                if on {
                    let period = json!(scorer.timestamp_period_ns());
                    if !profiled.is_empty() && period != header["timestamp_period_ns"] {
                        return Err("inconsistent Metal timestamp support".into());
                    }
                    header["timestamp_period_ns"] = period;
                    profiled.push(scorer);
                } else {
                    engines.variants.push(scorer);
                }
            }
        }
        Ok(profiled)
    }

    fn limits(l: &wgpu::Limits) -> Value {
        json!({
            "max_compute_workgroup_size_x":l.max_compute_workgroup_size_x,
            "max_compute_invocations_per_workgroup":l.max_compute_invocations_per_workgroup,
            "max_compute_workgroup_storage_size":l.max_compute_workgroup_storage_size,
            "max_compute_workgroups_per_dimension":l.max_compute_workgroups_per_dimension,
            "max_buffer_size":l.max_buffer_size,
            "max_storage_buffer_binding_size":l.max_storage_buffer_binding_size
        })
    }

    fn prepare_variants(
        engines: &mut Hardware,
        config: &Options,
        header: &mut Value,
    ) -> Result<Vec<u32>, String> {
        let control = engines.metal.gpu();
        let (adapter, device) = control.limits();
        header["adapter_limits"] = limits(adapter);
        header["device_limits"] = limits(&device);
        let mut supported = vec![];
        let mut skipped = vec![];
        let (settings, key): (&[u32], _) = match config.mode {
            Mode::ScoreLimits => (&capacity::LIMITS, "supported_limits"),
            Mode::PairsPerGroup => (&groups::PAIRS, "supported_pairs_per_group"),
            _ => (&widths::LANES, "supported_lanes"),
        };
        for &value in settings {
            let (lanes, limit, pairs) = match config.mode {
                Mode::ScoreLimits => (widths::CONTROL, value, 1),
                Mode::PairsPerGroup => (widths::CONTROL, groups::LIMIT, value),
                _ => (value, control.score_limit(), 1),
            };
            if config.mode == Mode::ScoreLimits && !control.supports_score_limit(limit) {
                skipped.push(
                    json!({"score_limit":limit,"reason":"exceeds granted workgroup storage"}),
                );
                continue;
            }
            if !control.supports_workgroup_size(lanes) {
                skipped.push(json!({"lanes":lanes,"reason":"exceeds device workgroup limits"}));
                continue;
            }
            if config.mode == Mode::PairsPerGroup && !control.supports_pairs_per_group(pairs, limit)
            {
                skipped.push(json!({"pairs_per_group":pairs,"score_limit":limit,"reason":"exceeds granted workgroup storage"}));
                continue;
            }
            let gpu = if lanes != control.workgroup_size()
                || limit != control.score_limit()
                || pairs != 1
            {
                let start = Instant::now();
                let gpu = if config.mode == Mode::WorkgroupSizes {
                    GpuScorer::with_workgroup_size(lanes)
                } else {
                    GpuScorer::with_pairs_per_group(pairs, limit)
                }
                .map_err(|e| e.to_string())?;
                if gpu.adapter_info() != control.adapter_info()
                    || gpu.limits() != control.limits()
                    || gpu.score_limit() != limit
                    || gpu.workgroup_size() != lanes
                    || gpu.pairs_per_group() != pairs
                {
                    return Err(format!(
                        "inconsistent Metal configuration at {lanes} lanes, S={limit}"
                    ));
                }
                engines
                    .variants
                    .push(ExactScorer::with_gpu(gpu, config.workers).map_err(|e| e.to_string())?);
                header["cold_ns"][format!("metal_{value}")] = json!(start.elapsed().as_nanos());
                engines.variants.last().unwrap().gpu()
            } else {
                control
            };
            if config.mode != Mode::WorkgroupSizes {
                header["workgroup_storage_bytes"][value.to_string()] =
                    json!(gpu.workgroup_storage_bytes());
            }
            supported.push(value);
        }
        header[key] = json!(supported);
        header["skipped"] = json!(skipped);
        if config.mode == Mode::ScoreLimits && !supported.contains(&capacity::CONTROL) {
            return Err("S=288 control exceeds granted workgroup storage".into());
        }
        Ok(supported)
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

    fn record_pipeline(gpu: &GpuScorer, header: &mut Value) {
        let (adapter, device) = gpu.limits();
        header["adapter_limits"] = limits(adapter);
        header["device_limits"] = limits(&device);
        header["encoding"] = json!(gpu.extension());
        header["lanes"] = json!(gpu.workgroup_size());
        header["pairs_per_workgroup"] = json!(gpu.pairs_per_group());
    }

    fn run_crossover(
        engines: &mut Hardware,
        header: &mut Value,
        verified: bool,
    ) -> Result<bool, String> {
        record_pipeline(engines.metal.gpu(), header);
        let cold = header["cold_ns"].as_object_mut().unwrap();
        let historical = cold.remove("pool").unwrap();
        cold.insert(format!("pool_{}", engines.pool_workers), historical);
        for workers in crossover::POOLS {
            if workers == engines.pool_workers {
                continue;
            }
            let start = Instant::now();
            let pool = CpuScorer::new(workers).map_err(|e| e.to_string())?;
            cold.insert(format!("pool_{workers}"), json!(start.elapsed().as_nanos()));
            engines.other_pools.push((workers, pool));
        }
        println!("{header}");
        // Queue replays behind the entire development sweep.
        let mut queue: std::collections::VecDeque<_> = crossover::plan()
            .into_iter()
            .map(|cell| (cell, None))
            .collect();
        while let Some((cell, pool)) = queue.pop_front() {
            if let Some(reason) = cell.skip() {
                println!(
                    "{}",
                    json!({"type":"unavailable","workload":cell,"reason":reason})
                );
                continue;
            }
            let report = match crossover::measure(engines, cell, pool, verified) {
                Ok(report) => report,
                Err(reason) => {
                    println!(
                        "{}",
                        json!({"type":"error","workload":cell,"reason":reason})
                    );
                    return Ok(false);
                }
            };
            for row in report.records {
                println!("{row}");
            }
            if !report.valid {
                return Ok(false);
            }
            if pool.is_none() && !matches!(cell.case, crossover::Case::Control { .. }) {
                queue.push_back((cell, Some(report.selected_pool)));
            }
        }
        Ok(true)
    }

    pub(super) fn execute(config: &Options, header: &mut Value) -> Result<bool, String> {
        if let Mode::Wk29 { confirmation } = config.mode {
            controls_run::session(header, confirmation)?;
            if header["chip"] != "Apple M5" || !header["revision"].is_string() {
                return Err("WK29 requires Apple M5 and a source revision".into());
            }
            let before = controls_run::telemetry("ordinary", "before");
            let rows = wk29_rank::run(confirmation, header)?;
            println!("{header}");
            println!("{before}");
            for row in rows {
                println!("{row}");
            }
            println!("{}", controls_run::telemetry("ordinary", "after"));
            return Ok(true);
        }
        let start = Instant::now();
        let single = CpuScorer::new(1).map_err(|e| e.to_string())?;
        let single_ns = start.elapsed().as_nanos();
        let start = Instant::now();
        let pool = CpuScorer::new(config.workers).map_err(|e| e.to_string())?;
        let pool_ns = start.elapsed().as_nanos();
        if matches!(config.mode, Mode::Adaptive(_) | Mode::WorkOrder { .. }) {
            header["cold_ns"] = json!({"single":single_ns,"pool":pool_ns});
            return adaptive_run::execute(config.mode, header, single, pool);
        }
        let start = Instant::now();
        let controls_mode = matches!(
            config.mode,
            Mode::PackedLimits | Mode::MetalVariance | Mode::Structural { .. }
        );
        let metal = if controls_mode || matches!(config.mode, Mode::Preprocess { .. }) {
            let gpu = if config.mode == Mode::PackedLimits {
                GpuScorer::with_extension_limit(extension::Extension::Byte, capacity::LIMITS[0])
            } else {
                GpuScorer::with_extension_limit(extension::Extension::TwoBit, capacity::CONTROL)
            }
            .map_err(|e| e.to_string())?;
            ExactScorer::with_gpu(gpu, crossover::RECOVERY)
        } else if matches!(config.mode, Mode::SweetSpot { .. }) {
            let gpu = GpuScorer::with_extension_limit(extension::Extension::TwoBit, 288)
                .map_err(|e| e.to_string())?;
            ExactScorer::with_gpu(gpu, crossover::RECOVERY)
        } else if matches!(config.mode, Mode::Crossover | Mode::Selection) {
            let gpu = match GpuScorer::with_extension(extension::Extension::TwoBit) {
                Ok(gpu) => gpu,
                Err(error @ GpuError::Unavailable(_)) => return Err(error.to_string()),
                Err(error) if config.mode == Mode::Selection => {
                    println!("{header}");
                    println!(
                        "{}",
                        json!({"type":"error","stage":"device_setup","reason":error.to_string()})
                    );
                    eprintln!("{error}");
                    return Ok(false);
                }
                Err(error) => return Err(error.to_string()),
            };
            ExactScorer::with_gpu(gpu, crossover::RECOVERY)
        } else if config.mode == Mode::PairsPerGroup {
            let gpu =
                GpuScorer::with_pairs_per_group(1, groups::LIMIT).map_err(|e| e.to_string())?;
            ExactScorer::with_gpu(gpu, config.workers)
        } else {
            ExactScorer::new(config.workers)
        }
        .map_err(|e| e.to_string())?;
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
        let mut engines = Hardware {
            single,
            pool,
            pool_workers: config.workers,
            other_pools: vec![],
            metal,
            variants: Vec::new(),
        };
        let eligible = config.verified && env!("WK_PROFILE") == "release";
        if let Mode::SweetSpot { round, full } = config.mode {
            let gpu = GpuScorer::with_extension_limit(extension::Extension::TwoBit, 128)
                .map_err(|e| e.to_string())?;
            if gpu.adapter_info() != info {
                return Err("GPU configurations use different devices".into());
            }
            engines
                .variants
                .push(ExactScorer::with_gpu(gpu, crossover::RECOVERY).map_err(|e| e.to_string())?);
            engines
                .other_pools
                .push((10, CpuScorer::new(10).map_err(|e| e.to_string())?));
            header.as_object_mut().unwrap().remove("score_limit");
            header["limits"] = json!([128, 288]);
            controls_run::session(header, false)?;
            println!("{header}");
            println!("{}", controls_run::telemetry("ordinary", "before"));
            let mut cells = sweet_spot::plan();
            if round == 2 {
                cells.reverse();
            }
            for cell in cells {
                if !full && let Some(reason) = sweet_spot::deferred(cell) {
                    println!("{}", json!({"type":"deferred","cell":cell,"reason":reason}));
                    continue;
                }
                match sweet_spot::measure(&mut engines, cell, sweet_spot::SEEDS[round - 1]) {
                    Ok(row) => println!("{row}"),
                    Err(reason) => {
                        println!("{}", json!({"type":"error","cell":cell,"reason":reason}));
                        eprintln!("{reason}");
                        return Ok(false);
                    }
                }
            }
            println!("{}", controls_run::telemetry("ordinary", "after"));
            return Ok(true);
        }
        if let Mode::Preprocess { primary, round } = config.mode {
            let workers = rayon::ThreadPoolBuilder::new()
                .num_threads(config.workers)
                .build()
                .map_err(|e| e.to_string())?;
            controls_run::session(header, false)?;
            println!("{header}");
            println!("{}", controls_run::telemetry("ordinary", "before"));
            for cell in preprocess::plan(primary, round) {
                let seed = preprocess::SEEDS[round - 1];
                match preprocess::measure(&mut engines, &workers, cell, seed) {
                    Ok(rows) => {
                        for row in rows {
                            println!("{row}");
                        }
                    }
                    Err(reason) => {
                        println!("{}", json!({"type":"error","cell":cell,"reason":reason}));
                        eprintln!("{reason}");
                        return Ok(false);
                    }
                }
            }
            println!("{}", controls_run::telemetry("ordinary", "after"));
            return Ok(true);
        }
        if controls_mode {
            return controls_run::execute(&mut engines, header, config.mode);
        }
        if config.mode == Mode::Crossover {
            return run_crossover(&mut engines, header, eligible);
        }
        if config.mode == Mode::Selection {
            record_pipeline(engines.metal.gpu(), header);
            let adapter = engines.metal.adapter_info().name;
            if adapter != "Apple M5" {
                return Err(format!("no WK19 profile for {adapter}"));
            }
            println!("{header}");
            for evaluation in selection::plan() {
                match selection::measure(&mut engines, evaluation, &adapter) {
                    Ok(records) => {
                        for row in records {
                            println!("{row}");
                        }
                    }
                    Err(reason) => {
                        println!(
                            "{}",
                            json!({"type":"error","evaluation":evaluation,"reason":reason})
                        );
                        eprintln!("{reason}");
                        return Ok(false);
                    }
                }
            }
            return Ok(true);
        }
        if config.mode == Mode::AsyncBatches {
            // Separate caches so the reference never retains the second buffer set.
            let start = Instant::now();
            let second = ExactScorer::new(config.workers).map_err(|e| e.to_string())?;
            header["cold_ns"]["metal_depth_two"] = json!(start.elapsed().as_nanos());
            let (adapter, device) = engines.metal.gpu().limits();
            if second.adapter_info() != info
                || second.score_limit() != engines.metal.score_limit()
                || second.gpu().limits() != (adapter, device.clone())
            {
                return Err("stream Metal configuration differs from control".into());
            }
            header["adapter_limits"] = limits(adapter);
            header["device_limits"] = limits(&device);
            engines.variants.push(second);
        }
        let mut extensions = if config.mode == Mode::Extensions {
            Some(prepare_extensions(&mut engines, config.workers, header)?)
        } else {
            None
        };
        let supported = if matches!(
            config.mode,
            Mode::WorkgroupSizes | Mode::ScoreLimits | Mode::PairsPerGroup
        ) {
            Some(prepare_variants(&mut engines, config, header)?)
        } else {
            None
        };
        println!("{header}");
        let mut valid = true;
        for work in config.plan() {
            let report = if config.mode == Mode::AsyncBatches {
                stream::measure(&mut engines, work, eligible)
            } else if let Some(profiled) = &mut extensions {
                extension::measure(&mut engines, work, eligible, |variant, batch, phases| {
                    profiled[variant as usize]
                        .score_profiled(batch, phases)
                        .map(output)
                        .map_err(|e| e.to_string())
                })
            } else if let Some(settings) = &supported {
                match config.mode {
                    Mode::ScoreLimits => capacity::measure(&mut engines, work, settings, eligible),
                    Mode::PairsPerGroup => groups::measure(&mut engines, work, settings, eligible),
                    _ => widths::measure(&mut engines, work, settings, eligible),
                }
            } else if let Some(scorer) = &mut instrumented {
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
