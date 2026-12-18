use std::{
    cell::Cell,
    process::Command,
    rc::Rc,
    time::{Duration, Instant},
};
use wavekernel::{
    Batch, PairResult, Score,
    bench::{
        Engine, Engines, Output, Source, TRIALS, capacity, controls, crossover, extension, groups,
        measure, plan, profile, selection, stream, sweet_spot, widths,
    },
};

#[derive(Clone, Copy, PartialEq)]
enum Scenario {
    Normal,
    AllMiss,
    WrongRaw,
    WrongFinal,
    WrongOrder,
    Error,
}

// No device, WFA2, sleeps or wall-clock thresholds. A call advances the
// simulated clock; validation deliberately costs more than the score itself.
#[derive(Clone)]
struct Double {
    time: Rc<Cell<Instant>>,
    timing: Rc<Cell<bool>>,
    calls: usize,
    input: Option<usize>,
    scenario: Scenario,
    lanes: u32,
    limit: u32,
    extension: extension::Extension,
    group_sweep: bool,
    sweet_spot: bool,
}

impl Double {
    fn new(scenario: Scenario) -> Self {
        Self {
            time: Rc::new(Cell::new(Instant::now())),
            timing: Rc::new(Cell::new(false)),
            calls: 0,
            input: None,
            scenario,
            lanes: widths::CONTROL,
            limit: 10,
            extension: extension::Extension::Byte,
            group_sweep: false,
            sweet_spot: false,
        }
    }
}

impl widths::WidthEngines for Double {
    fn select_width(&mut self, lanes: u32) -> Result<(), String> {
        assert!(!self.timing.get(), "pipeline selection leaked inside timer");
        self.lanes = lanes;
        Ok(())
    }
}

impl crossover::PoolEngines for Double {
    fn select_pool(&mut self, workers: usize) -> Result<(), String> {
        assert!(!self.timing.get());
        assert!(crossover::POOLS.contains(&workers));
        Ok(())
    }
}

#[test]
fn selection_replays_fresh_batches_and_aborts_on_bad_evidence() {
    let plan = selection::plan();
    assert_eq!(plan.len(), 22);
    let run = |i, scenario| selection::measure(&mut Double::new(scenario), plan[i], "Apple M5");
    let rows = run(1, Scenario::Normal).unwrap();
    assert_eq!(rows[0]["route"], "pool");
    assert_eq!(rows[0]["mock"], true);
    assert_eq!(rows[0]["reason"], "outside_m5_window");
    assert_ne!(
        rows[0]["checksum"],
        run(12, Scenario::Normal).unwrap()[0]["checksum"]
    );
    assert_eq!(rows.len(), 1 + 4 * TRIALS);
    for trial in rows[1..].chunks_exact(4) {
        let policy = trial.iter().find(|r| r["method"] == "policy").unwrap();
        assert_eq!(policy["engine"], "pool");
        assert_eq!(policy["metrics"]["repeats"], 2);
        assert_eq!(policy["metrics"]["elapsed_ns"], 2_000_000);
        assert_eq!(policy["metrics"]["fallback_count"], 0);
    }
    for scenario in [
        Scenario::WrongOrder,
        Scenario::WrongRaw,
        Scenario::WrongFinal,
    ] {
        assert!(run(1, scenario).is_err());
    }
    // First policy warmup is the eighth call. A selected GPU error must
    // abort, not turn into a successful CPU result or a preflight skip.
    let error = run(8, Scenario::Error).unwrap_err();
    assert!(error.contains("policy/Metal") && error.contains("injected device error"));
}

#[test]
fn crossover_plan_is_bounded_and_separate_from_the_frozen_matrix() {
    use crossover::Case;
    let output = Command::new(env!("CARGO_BIN_EXE_wavekernel"))
        .args(["bench", "--crossover-plan"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let manifest: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(manifest, crossover::manifest());
    assert_ne!(manifest["development_seed"], manifest["confirmation_seed"]);
    let all = crossover::plan();
    assert_eq!(all.len(), 311);
    let selected: Vec<_> = all.into_iter().filter(|c| c.skip().is_none()).collect();
    assert_eq!(selected.len(), 77);
    for length in [150, 500, 1000, 2000, 5000, 10000, 25000] {
        for rate in [10, 100, 200, 500, 1000, 1500] {
            assert!(selected.iter().any(|c| matches!(c.case,
                Case::Grouped { length: n, edit_bps } if n == length && edit_bps == rate)));
        }
    }
    for n in [1, 32, 256, 2048, 8192, 32768, 131072] {
        assert!(selected.iter().any(|c| c.pairs == n));
    }
    let controls: Vec<_> = selected
        .iter()
        .filter_map(|c| match c.case {
            Case::Control { workload } => Some(workload),
            _ => None,
        })
        .collect();
    assert_eq!(
        serde_json::json!(controls),
        serde_json::json!(profile::plan())
    );
}

#[test]
fn crossover_freezes_pool_reseeds_and_disqualifies_bad_evidence() {
    let cell = crossover::Cell {
        case: crossover::Case::Grouped {
            length: 150,
            edit_bps: 10,
        },
        pairs: 256,
    };
    let run = |scenario, frozen| crossover::measure(&mut Double::new(scenario), cell, frozen, true);
    let dev = run(Scenario::Normal, None).unwrap();
    assert_eq!(dev.selected_pool, 2); // exact ties prefer the smaller pool
    assert_eq!(dev.records.len(), 72);
    assert_eq!(
        dev.records[0]["checksum"],
        run(Scenario::Normal, None).unwrap().records[0]["checksum"]
    );
    let replay = run(Scenario::Normal, Some(dev.selected_pool)).unwrap();
    assert_ne!(replay.records[0]["checksum"], dev.records[0]["checksum"]);
    assert_eq!(replay.records[0]["phase"], "confirmation");
    assert_eq!(replay.records[0]["frozen_pool"], 2);
    assert_eq!(replay.records.len(), 42);
    assert_eq!(replay.records[1]["cpu_workers"], 1);
    assert_eq!(replay.records[2]["cpu_workers"], 2);
    assert_eq!(replay.records[3]["cpu_workers"], 4);
    assert_eq!(replay.records[4]["recovery_workers"], 4);
    assert_eq!(replay.records[5]["engine"], "metal");
    assert_eq!(replay.records[4]["gpu_completed"], 128 * 4);
    assert_eq!(run(Scenario::Normal, Some(4)).unwrap().records.len(), 32);
    assert!(run(Scenario::Normal, Some(1)).is_err());
    for scenario in [
        Scenario::Normal,
        Scenario::AllMiss,
        Scenario::WrongRaw,
        Scenario::WrongFinal,
        Scenario::Error,
    ] {
        let report = run(scenario, Some(4)).unwrap();
        let last = report.records.last().unwrap();
        assert_eq!(last["eligible"], false);
        assert_eq!(last["all_fallback"], scenario == Scenario::AllMiss);
        assert_eq!(
            report.valid,
            matches!(scenario, Scenario::Normal | Scenario::AllMiss)
        );
        if report.valid {
            assert_eq!(last["statistics"][0]["outcome"], "inconclusive");
        } else {
            assert!(last["statistics"].is_null());
        }
    }
}

impl capacity::CapacityEngines for Double {
    fn select_limit(&mut self, limit: u32) -> Result<(), String> {
        assert!(!self.timing.get(), "pipeline selection leaked inside timer");
        self.limit = limit;
        Ok(())
    }
}

impl controls::ControlEngines for Double {
    fn select_pipeline(
        &mut self,
        encoding: extension::Extension,
        limit: u32,
    ) -> Result<(), String> {
        assert!(!self.timing.get());
        self.extension = encoding;
        self.limit = limit;
        Ok(())
    }
}

#[test]
fn sweet_spot_checks_both_bounds_and_fresh_inputs() {
    let cell = sweet_spot::plan()[0];
    let run = |scenario, seed| {
        let mut fake = Double::new(scenario);
        fake.sweet_spot = true;
        sweet_spot::measure(&mut fake, cell, seed)
    };
    let a = run(Scenario::Normal, sweet_spot::SEEDS[0]).unwrap();
    let b = run(Scenario::Normal, sweet_spot::SEEDS[1]).unwrap();
    assert_ne!(a["checksum"], b["checksum"]);
    assert_eq!(a["over_128"], 500);
    assert_eq!(a["over_288"], 0);
    assert_eq!(a["mock"], true);
    let trials = a["trials"].as_array().unwrap();
    assert_eq!(trials.len(), 4 * TRIALS);
    for trial in trials {
        let m = &trial["metrics"];
        let method = trial["method"].as_str().unwrap();
        assert_eq!(m["elapsed_ns"], 2_000_000);
        assert_eq!(m["repeats"], if method.starts_with("gpu") { 4 } else { 2 });
        assert_eq!(
            m["fallback_count"],
            if method == "gpu128" { 2000 } else { 0 }
        );
    }
    for scenario in [
        Scenario::WrongRaw,
        Scenario::WrongFinal,
        Scenario::WrongOrder,
        Scenario::Error,
    ] {
        assert!(run(scenario, sweet_spot::SEEDS[0]).is_err());
    }
}

#[test]
fn fixed_controls_cross_bounds_without_mixing_diagnostics() {
    let matrix = controls::plan(false);
    let variance = controls::plan(true);
    assert_eq!(matrix.len(), 9);
    assert_eq!(variance.len(), 3);
    assert_eq!(
        serde_json::json!(matrix[1..3]),
        serde_json::json!(variance[..2])
    );
    let methods = controls::methods(false);
    assert_eq!(methods.len(), 9);
    assert_eq!(controls::methods(true)[1], controls::BASELINE);
    let mut small = matrix[5];
    small.cell.pairs = 32;
    let crossover::Case::Control { workload } = &mut small.cell.case else {
        panic!()
    };
    workload.pairs = 32;
    let run = |scenario| {
        let mut fake = Double::new(scenario);
        fake.limit = capacity::CONTROL;
        controls::measure(&mut fake, small, &methods, |_, _| {
            panic!("profiling in WK20")
        })
    };
    let rows = run(Scenario::Normal).unwrap();
    assert_eq!(rows.len(), 1 + TRIALS * 9);
    for trial in rows[1..].chunks_exact(9) {
        for (position, row) in trial.iter().enumerate() {
            assert_eq!(row["position"], position);
            assert!(row["phases"].is_null());
            let misses = if row["method"]["limit"] == 32 { 16 } else { 0 };
            assert_eq!(row["metrics"]["fallback_count"], misses);
        }
    }
    for scenario in [
        Scenario::WrongRaw,
        Scenario::WrongOrder,
        Scenario::WrongFinal,
        Scenario::Error,
    ] {
        assert!(run(scenario).is_err());
    }
}

impl extension::ExtensionEngines for Double {
    fn select_extension(&mut self, variant: extension::Extension) -> Result<(), String> {
        assert!(!self.timing.get());
        self.extension = variant;
        Ok(())
    }
}

impl groups::GroupEngines for Double {
    fn select_pairs(&mut self, pairs: u32) -> Result<(), String> {
        assert!(!self.timing.get());
        assert!(groups::PAIRS.contains(&pairs));
        self.group_sweep = true;
        Ok(())
    }
}

impl stream::StreamEngines for Double {
    fn stream(&mut self, depth: usize, batches: &[Batch<'_>]) -> Result<stream::Run, String> {
        assert!(self.timing.get());
        let n = batches.len();
        let peak = depth.min(n);
        let mut outputs = vec![];
        for batch in batches {
            self.input = None; // each call is a different rotation
            outputs.push(self.score(Engine::Metal, batch)?);
        }
        self.time.set(self.time.get() + Duration::from_micros(100)); // fill and drain
        Ok(stream::Run {
            outputs,
            stats: stream::Stats {
                submissions: n,
                peak_depth: peak,
                peak_buffer_bytes: 1000 * peak as u64,
                peak_upload_bytes: 500 * peak as u64,
                packing_bytes: 512,
                batch_ns: vec![500_000 * peak as u64; n],
            },
        })
    }
}

impl Engines for Double {
    fn now(&self) -> Instant {
        self.timing.set(!self.timing.get());
        self.time.get()
    }

    fn score_limit(&self) -> u32 {
        assert!(!self.timing.get(), "validation leaked inside timer");
        self.time.set(self.time.get() + Duration::from_secs(1));
        self.limit
    }

    fn score(&mut self, engine: Engine, batch: &Batch<'_>) -> Result<Output, String> {
        assert_eq!(self.timing.get(), self.calls != 0, "oracle must be untimed");
        self.calls += 1;
        let micros = match engine {
            Engine::Single => 2000,
            Engine::Pool => 1000,
            Engine::Metal if self.lanes == 32 => 250,
            Engine::Metal if self.limit == 32 => 250,
            Engine::Metal if self.extension == extension::Extension::Word => 250,
            Engine::Metal => 500,
        };
        self.time
            .set(self.time.get() + Duration::from_micros(micros));
        let results = batch
            .score_with::<()>(|pairs| {
                let ptr = pairs.as_ptr() as usize;
                if !self.group_sweep {
                    assert_eq!(*self.input.get_or_insert(ptr), ptr);
                }
                Ok(pairs
                    .iter()
                    .map(|p| PairResult {
                        id: p.id(),
                        score: Score::Complete(if self.sweet_spot {
                            128 + p.id() % 2
                        } else if self.limit != 10 {
                            assert!(!p.query().contains(&b'T'));
                            p.candidate().iter().filter(|&&b| b == b'T').count() as u32
                        } else if self.scenario == Scenario::AllMiss || p.id() % 2 == 1 {
                            11
                        } else {
                            1
                        }),
                    })
                    .collect())
            })
            .unwrap();
        let mut output = Output::cpu(results);
        if engine == Engine::Metal {
            let mut raw = output.results.clone();
            for r in &mut raw {
                if matches!(r.score, Score::Complete(c) if c > self.limit) {
                    r.score = Score::OverLimit;
                    output.fallback_count += 1;
                } else {
                    output.gpu_completed += 1;
                }
            }
            output.fallback_elapsed = Duration::from_nanos(100 * output.fallback_count as u64);
            if self.calls > 7 {
                match self.scenario {
                    Scenario::WrongRaw => raw[0].score = Score::Complete(2),
                    Scenario::WrongFinal => output.results[0].score = Score::Complete(2),
                    Scenario::WrongOrder => {
                        raw.swap(0, 1);
                        output.results.swap(0, 1);
                    }
                    Scenario::Error => return Err("injected device error".into()),
                    _ => {}
                }
            }
            output.raw_gpu = Some(raw);
        }
        Ok(output)
    }
}

#[test]
fn repeatable_smoke_schema_timing_and_order() {
    let smoke = plan(Source::Synthetic, false);
    assert_eq!(smoke.len(), 3);
    let checksums = [
        "9e88c075f929e7714f69f421774282d4ae47dd10184150525303c40887217f49",
        "41f15e102754ed700dac0d8bd02cbd86732dad4e9dbb6c6484656effc09dbfed",
        "05486d2e8d5c95222aced2f781c190541d34694ba79c59e9d16c680f99960023",
    ];
    for (work, checksum) in smoke.into_iter().zip(checksums) {
        let mut fake = Double::new(Scenario::Normal);
        let report = measure(&mut fake, work, true).unwrap();
        assert_eq!(
            report,
            measure(&mut Double::new(Scenario::Normal), work, true).unwrap()
        );
        assert_eq!(fake.calls, 1 + 6 + TRIALS * (1 + 2 + 4));
        assert_eq!(report.len(), 2 + TRIALS * 3);
        let first = &report[0];
        assert_eq!(first["type"], "workload");
        assert_eq!(first["optimal_costs"].as_array().unwrap().len(), work.pairs);
        assert_eq!(first["checksum"], checksum);
        let mut orders = vec![];
        for (i, rows) in report[1..report.len() - 1].chunks_exact(3).enumerate() {
            let mut order = vec![];
            for (position, row) in rows.iter().enumerate() {
                assert_eq!(row["mock"], true);
                assert_eq!(row["type"], "trial");
                assert_eq!(row["trial"], i);
                assert_eq!(row["position"], position);
                assert_eq!(row["checksum"], first["checksum"]);
                assert_eq!(row["workload"], first["workload"]);
                assert_eq!(row["elapsed_ns"], 2_000_000);
                assert_eq!(row["raw_disagreements"], 0);
                assert_eq!(row["disagreements"], 0);
                assert!(row["error"].is_null());
                let engine = row["engine"].as_str().unwrap();
                order.push(engine);
                let repeats = match engine {
                    "single" => 1,
                    "pool" => 2,
                    "metal" => 4,
                    _ => panic!(),
                };
                assert_eq!(row["repeats"], repeats);
                assert_eq!(row["latency_ns"], 2_000_000. / repeats as f64);
                assert_eq!(
                    row["pairs_per_second"],
                    500. * repeats as f64 * work.pairs as f64
                );
                if engine == "metal" {
                    let misses = (work.pairs / 2) * repeats;
                    assert_eq!(row["fallback_count"], misses);
                    assert_eq!(row["fallback_ns"], misses * 100);
                    assert_eq!(row["gpu_completed"], work.pairs * repeats - misses);
                    assert_eq!(
                        row["gpu_completion_fraction"],
                        if work.pairs == 1 { 1. } else { 0.5 }
                    );
                }
            }
            orders.push(order);
        }
        for block in orders.chunks_exact(2) {
            assert!(block[0].iter().eq(block[1].iter().rev()));
            let mut engines = block[0].clone();
            engines.sort();
            assert_eq!(engines, ["metal", "pool", "single"]);
        }
        let summary = report.last().unwrap();
        assert_eq!(summary["valid"], true);
        assert_eq!(summary["eligible"], false);
        let stats = &summary["statistics"];
        assert_eq!(stats["comparisons"][1]["ratio"]["median"], 2.0);
        assert_eq!(stats["comparisons"][1]["outcome"], "inconclusive");
        assert_eq!(stats["engines"][2]["latency_ns"]["q1"], 500_000.);
        assert_eq!(stats["engines"][2]["latency_ns"]["q3"], 500_000.);
    }
}

#[test]
fn incorrect_failed_and_all_fallback_trials_cannot_win() {
    for scenario in [
        Scenario::WrongRaw,
        Scenario::WrongFinal,
        Scenario::Error,
        Scenario::AllMiss,
    ] {
        let report = measure(
            &mut Double::new(scenario),
            plan(Source::Synthetic, false)[0],
            true,
        )
        .unwrap();
        let summary = report.last().unwrap();
        let metal = report.iter().find(|r| r["engine"] == "metal").unwrap();
        assert_eq!(summary["eligible"], false);
        if scenario == Scenario::AllMiss {
            assert_eq!(metal["gpu_completed"], 0);
            assert_eq!(summary["all_fallback"], true);
            assert_eq!(summary["valid"], true);
            assert_eq!(
                summary["statistics"]["comparisons"][1]["outcome"],
                "inconclusive"
            );
        } else {
            assert_eq!(summary["valid"], false);
            assert!(summary["statistics"].is_null());
            match scenario {
                Scenario::WrongRaw => assert_eq!(metal["raw_disagreements"], 4),
                Scenario::WrongFinal => assert_eq!(metal["disagreements"], 4),
                _ => assert_eq!(metal["error"], "injected device error"),
            }
        }
    }
}

#[test]
fn full_matrix_and_separate_frozen_inputs() {
    let synthetic = plan(Source::Synthetic, true);
    let maize = plan(Source::MaizeDevelopment, true);
    assert_eq!(synthetic.len(), 25);
    assert_eq!(maize.len(), 15);
    for n in [1, 32, 256, 2048, 8192] {
        let cells: Vec<_> = synthetic
            .iter()
            .filter(|w| w.pairs == n)
            .map(|w| (w.length, w.edit_percent))
            .collect();
        assert_eq!(
            cells,
            [
                (Some(150), Some(1)),
                (Some(150), Some(5)),
                (Some(1000), Some(1)),
                (Some(1000), Some(5)),
                (None, None)
            ]
        );
    }
    for w in maize {
        assert!(w.edit_percent.is_none());
        let available = if w.layout == "mixed" {
            matches!(w.pairs, 32 | 256)
        } else {
            w.pairs <= 160
        };
        assert_eq!(w.inputs().is_ok(), available);
        let report = measure(&mut Double::new(Scenario::Normal), w, false).unwrap();
        assert_eq!(report[0]["workload"]["source"], "maize_development");
        if !available {
            assert_eq!(report.len(), 1);
            assert_eq!(report[0]["type"], "unavailable");
        } else {
            assert_eq!(
                report[0]["optimal_costs"].as_array().unwrap().len(),
                w.pairs
            );
        }
    }
}

#[test]
fn metal_profile_pairs_identical_inputs_and_keeps_missing_timestamps_null() {
    let workloads = profile::plan();
    assert_eq!(workloads.len(), 3);
    for (work, rate) in workloads[..2].iter().zip([1, 5]) {
        assert_eq!(work.source, Source::Synthetic);
        assert_eq!(
            (work.pairs, work.length, work.edit_percent),
            (8192, Some(1000), Some(rate))
        );
    }
    let maize = workloads[2];
    assert_eq!(
        (maize.source, maize.pairs, maize.layout),
        (Source::MaizeDevelopment, 256, "mixed")
    );
    for scenario in [
        Scenario::Normal,
        Scenario::WrongRaw,
        Scenario::WrongFinal,
        Scenario::WrongOrder,
    ] {
        let mut control = Double::new(Scenario::Normal);
        let mut instrumented = control.clone();
        instrumented.calls = 1; // the control alone provides the untimed oracle
        instrumented.scenario = scenario;
        let records = profile::measure(&mut control, maize, |batch, phases| {
            phases.dispatches += 1;
            phases.packing_ns += 100;
            instrumented
                .time
                .set(instrumented.time.get() + Duration::from_micros(50));
            instrumented.score(Engine::Metal, batch)
        })
        .unwrap();
        assert_eq!(control.input, instrumented.input);
        assert_eq!(control.calls, 1 + 2 + 4 * TRIALS);
        assert_eq!(instrumented.calls, control.calls);
        assert_eq!(records.len(), 2 + 2 * TRIALS);
        let summary = records.last().unwrap();
        assert_eq!(summary["eligible"], false);
        if scenario != Scenario::Normal {
            assert_eq!(summary["valid"], false);
            assert!(summary["statistics"].is_null());
            continue;
        }
        assert_eq!(summary["valid"], true);
        assert_eq!(summary["statistics"]["overhead_ns"]["median"], 50_000.0);
        for (i, row) in records[1..records.len() - 1].iter().enumerate() {
            let on = (i / 2 + i % 2) % 2 == 1;
            assert_eq!(row["profiling"], on);
            assert_eq!(row["repeats"], 4);
            assert_eq!(row["fallback_count"], 512);
            assert_eq!(row["fallback_ns"], 51_200);
            if on {
                assert_eq!(row["phases"]["dispatches"], 4);
                assert_eq!(row["phases"]["packing_ns"], 400);
                assert_eq!(
                    row["phases"].get("gpu_compute_ns"),
                    Some(&serde_json::Value::Null)
                );
            } else {
                assert!(row["phases"].is_null());
            }
        }
    }
}

#[test]
fn workgroup_replay_pairs_widths_and_rejects_incomplete_evidence() {
    let work = widths::plan();
    assert_eq!(
        work.iter()
            .map(|w| (w.source, w.length, w.edit_percent, w.pairs))
            .collect::<Vec<_>>(),
        [
            (Source::Synthetic, Some(150), Some(1), 8192),
            (Source::Synthetic, Some(150), Some(5), 8192),
            (Source::Synthetic, Some(1000), Some(5), 8192),
            (Source::MaizeDevelopment, Some(150), None, 32),
            (Source::MaizeDevelopment, None, None, 256),
        ]
    );
    let mut fake = Double::new(Scenario::Normal);
    let records = widths::measure(&mut fake, work[3], &widths::LANES, true).unwrap();
    assert_eq!(fake.calls, 1 + 4 * (2 + 8 * TRIALS));
    assert_eq!(records.len(), 2 + 4 * TRIALS);
    let mut previous = vec![];
    for (trial, rows) in records[1..records.len() - 1].chunks_exact(4).enumerate() {
        let mut order = vec![];
        for (position, row) in rows.iter().enumerate() {
            let lanes = row["lanes"].as_u64().unwrap() as u32;
            order.push(lanes);
            assert_eq!(row["position"], position);
            assert_eq!(row["trial"], trial);
            assert_eq!(row["repeats"], 8);
            assert_eq!(
                row["latency_ns"],
                if lanes == 32 { 250_000.0 } else { 500_000.0 }
            );
            assert_eq!(row["checksum"], records[0]["checksum"]);
        }
        if trial % 2 == 1 {
            assert!(order.iter().eq(previous.iter().rev()));
        }
        previous = order.clone();
        order.sort_unstable();
        assert_eq!(order, widths::LANES);
    }
    let summary = records.last().unwrap();
    assert_eq!(summary["valid"], true);
    assert_eq!(summary["eligible"], false);
    assert_eq!(summary["statistics"][1]["ratio"]["median"], 2.0);
    assert_eq!(summary["statistics"][1]["outcome"], "inconclusive");
    assert_eq!(summary["statistics"][2]["outcome"], "baseline");
    assert!(widths::measure(&mut fake, work[3], &[16, 32], true).is_err());
    for scenario in [Scenario::WrongOrder, Scenario::Error, Scenario::AllMiss] {
        let rows =
            widths::measure(&mut Double::new(scenario), work[3], &[16, 32, 64], true).unwrap();
        let summary = rows.last().unwrap();
        assert_eq!(summary["eligible"], false);
        assert_eq!(summary["valid"], scenario == Scenario::AllMiss);
        assert_eq!(
            summary["statistics"].is_null(),
            scenario != Scenario::AllMiss
        );
    }
}

#[test]
fn score_limits_pair_identical_inputs_and_account_for_recovery() {
    let plan = capacity::plan();
    assert_eq!(plan.len(), 15);
    assert_eq!(plan[0].edit_percent, Some(1));
    assert_eq!(plan[1].edit_percent, Some(5));
    for (i, mut work) in plan.into_iter().enumerate().skip(2) {
        assert_eq!(work.pairs, 2048);
        work.pairs = 32;
        let mut fake = Double::new(Scenario::Normal);
        fake.limit = capacity::CONTROL;
        let records = capacity::measure(&mut fake, work, &capacity::LIMITS, true).unwrap();
        let summary = records.last().unwrap();
        assert_eq!(summary["valid"], true);
        assert_eq!(summary["eligible"], false);
        assert_eq!(summary["all_fallback"], i == 14);
        for (index, limit) in capacity::LIMITS.into_iter().enumerate() {
            let expected = if i < 3 + 3 * index {
                0
            } else {
                [1, 16, 32][(i - 3) % 3]
            };
            let stats = &summary["statistics"][index];
            assert_eq!(stats["score_limit"], limit);
            assert_eq!(stats["gpu_completed"], 32 - expected);
            assert_eq!(stats["fallback_count"], expected);
            assert_eq!(stats["fallback_ns"]["median"], (expected * 100) as f64);
            assert_eq!(stats["eligible"], false);
            assert_eq!(
                stats["outcome"],
                if limit == 288 {
                    "baseline"
                } else {
                    "inconclusive"
                }
            );
        }
        assert_eq!(records.len(), 2 + 4 * TRIALS);
        for row in &records[1..records.len() - 1] {
            assert_eq!(row["checksum"], records[0]["checksum"]);
            assert_eq!(row["repeats"], 8);
            assert_eq!(row["raw_disagreements"], 0);
            assert_eq!(row["disagreements"], 0);
        }
    }
}

#[test]
fn extension_trials_separate_diagnostics_and_require_complete_timestamps() {
    let work = extension::plan();
    assert_eq!(work.len(), 4);
    assert_eq!(work[0].layout, "identical");
    assert_eq!(work[0].edit_percent, Some(0));
    for scenario in [Scenario::Normal, Scenario::WrongRaw, Scenario::WrongOrder] {
        let mut ordinary = Double::new(Scenario::Normal);
        let mut diagnostic = ordinary.clone();
        diagnostic.calls = 1;
        diagnostic.scenario = scenario;
        let rows = extension::measure(&mut ordinary, work[3], true, |variant, batch, phases| {
            diagnostic.extension = variant;
            phases.dispatches += 1;
            phases.packing_ns += 100;
            phases.transfers.base_bytes += if variant == extension::Extension::TwoBit {
                64
            } else {
                256
            };
            if variant != extension::Extension::TwoBit {
                *phases.gpu_compute_ns.get_or_insert(0) += 400;
            }
            diagnostic
                .time
                .set(diagnostic.time.get() + Duration::from_micros(100));
            diagnostic.score(Engine::Metal, batch)
        })
        .unwrap();
        assert_eq!(ordinary.input, diagnostic.input);
        let summary = rows.last().unwrap();
        assert_eq!(summary["eligible"], false);
        assert_eq!(summary["valid"], scenario == Scenario::Normal);
        if scenario != Scenario::Normal {
            assert!(summary["statistics"].is_null());
            continue;
        }
        assert_eq!(rows.len(), 2 + 6 * TRIALS);
        let stats = &summary["statistics"];
        assert_eq!(stats[1]["latency_ns"]["median"], 250_000.0);
        assert_eq!(stats[1]["ratio"]["median"], 2.0);
        assert_eq!(stats[1]["outcome"], "inconclusive");
        assert_eq!(stats[1]["gpu_compute_ns"]["median"], 400.0);
        assert!(stats[2]["gpu_compute_ns"].is_null());
        assert_eq!(stats[2]["packing_ns"]["median"], 100.0);
        for (i, row) in rows[1..rows.len() - 1].iter().enumerate() {
            let on = (i / 6 + i % 6) % 2 == 1;
            assert_eq!(row["profiling"], on);
            assert_eq!(row["repeats"], 8);
            if on {
                let bytes = if row["extension"] == "two_bit" {
                    64
                } else {
                    256
                };
                assert_eq!(row["transfers"]["base_bytes"], bytes * 8);
            } else {
                assert!(row["phases"].is_null() && row["transfers"].is_null());
            }
        }
    }
}

#[test]
fn shared_groups_pair_orders_restore_results_and_record_individual_latencies() {
    let workloads = groups::plan();
    assert_eq!(workloads.len(), 5);
    let mut work = workloads[2];
    assert_eq!(work.layout, "alternating");
    work.pairs = 32;
    let mut engine = Double::new(Scenario::Normal);
    engine.limit = groups::LIMIT;
    let run = |mut e: Double, pairs: &[u32]| groups::measure(&mut e, work, pairs, true);
    let rows = run(engine.clone(), &groups::PAIRS).unwrap();
    assert_eq!(rows.len(), 2 + TRIALS * 6);
    let summary = rows.last().unwrap();
    assert_eq!(summary["valid"], true);
    assert_eq!(summary["eligible"], false);
    for (i, stats) in summary["statistics"].as_array().unwrap().iter().enumerate() {
        assert_eq!(stats["pairs_per_group"], groups::PAIRS[i % 3]);
        assert_eq!(stats["grouped"], i >= 3);
        assert_eq!(stats["gpu_completed"], 16);
        assert_eq!(stats["fallback_count"], 16);
        assert_eq!(stats["p95_batch_ns"], 250_000);
        assert_eq!(
            stats["outcome"],
            if i == 0 { "baseline" } else { "inconclusive" }
        );
    }
    for row in &rows[1..rows.len() - 1] {
        assert_eq!(row["batch_ns"].as_array().unwrap().len(), 10);
        assert_eq!(row["fallback_count"], 160);
        if row["grouped"] == false {
            assert_eq!(row["grouping_ns"], 0);
        }
    }
    assert!(run(engine.clone(), &[2, 4]).is_err());
    assert!(run(engine.clone(), &[1, 3]).is_err());
    assert!(run(engine.clone(), &[1, 2, 2]).is_err());
    engine.scenario = Scenario::WrongOrder;
    let rows = run(engine, &[1]).unwrap();
    assert_eq!(rows.last().unwrap()["valid"], false);
}

#[test]
fn stream_totals_include_fill_and_drain_not_summed_batch_latencies() {
    let plan = stream::plan();
    assert_eq!(plan.len(), 4);
    assert_eq!(plan[0].source, Source::MaizeDevelopment);
    assert_eq!(plan[1].layout, "controlled");
    let mut work = plan[2];
    work.pairs = 32;
    let run = |scenario| stream::measure(&mut Double::new(scenario), work, true);
    let rows = run(Scenario::Normal).unwrap();
    assert_eq!(rows.len(), 1 + 2 * (TRIALS * 2 + 1));
    for (section, count) in rows[1..]
        .chunks_exact(2 * TRIALS + 1)
        .zip([1, stream::BATCHES])
    {
        for (i, row) in section[..2 * TRIALS].iter().enumerate() {
            let depth = (i / 2 + i % 2) % 2 + 1;
            assert_eq!(row["depth"], depth);
            assert_eq!(row["batches"], count);
            assert_eq!(row["stream"]["peak_depth"], depth.min(count));
            assert_eq!(row["fallback_count"], 16 * count);
            assert_eq!(row["elapsed_ns"], 500_000 * count + 100_000);
            assert_eq!(row["raw_disagreements"], 0);
            assert_eq!(row["disagreements"], 0);
        }
        let summary = section.last().unwrap();
        assert_eq!(summary["valid"], true);
        assert_eq!(summary["eligible"], false);
        assert_eq!(summary["statistics"]["outcome"], "inconclusive");
        assert_eq!(
            summary["statistics"]["depths"][1]["batch_ns"]["p95"],
            500_000 * count.min(2)
        );
    }
    for scenario in [
        Scenario::WrongOrder,
        Scenario::WrongRaw,
        Scenario::WrongFinal,
        Scenario::Error,
    ] {
        assert!(run(scenario).is_err());
    }
    let rows = run(Scenario::AllMiss).unwrap();
    assert_eq!(rows.last().unwrap()["all_fallback"], true);
}

#[test]
fn invalid_bench_arguments_are_usage_errors() {
    for args in [
        &["bench"][..],
        &["bench", "--smoke", "--full"],
        &["bench", "--workers", "1", "--full"],
        &["bench", "--smoke", "--parity-verified"],
        &["bench", "--profile-metal", "--full"],
        &["bench", "--profile-metal", "--maize"],
        &["bench", "--profile-metal", "--parity-verified"],
        &["bench", "--workgroup-sizes", "--maize"],
        &["bench", "--workgroup-sizes", "--profile-metal"],
        &["bench", "--workgroup-sizes", "--full"],
        &["bench", "--score-limits", "--maize"],
        &["bench", "--score-limits", "--workgroup-sizes"],
        &["bench", "--score-limits", "--full"],
        &["bench", "--extensions", "--maize"],
        &["bench", "--extensions", "--score-limits"],
        &["bench", "--extensions", "--profile-metal"],
        &["bench", "--pairs-per-group", "--extensions"],
        &["bench", "--pairs-per-group", "--maize"],
        &["bench", "--async-batches", "--maize"],
        &["bench", "--async-batches", "--full"],
        &["bench", "--crossover", "--workers", "4"],
        &["bench", "--crossover", "--maize"],
        &["bench", "--crossover", "--profile-metal"],
        &["bench", "--crossover-plan", "--parity-verified"],
        &["bench", "--selection", "--workers", "4"],
        &["bench", "--selection", "--maize"],
        &["bench", "--selection", "--crossover"],
        &["bench", "--packed-limits", "--workers", "4"],
        &["bench", "--metal-variance", "--maize"],
        &["bench", "--packed-limits", "--metal-variance"],
        &["bench", "--wk29"],
        &["bench", "--wk29-check"],
        &["bench", "--wk29", "--parity-verified", "--workers", "4"],
        &["bench", "--wk29", "--parity-verified", "--evaluation"],
        &["bench", "--wk29", "--parity-verified", "--wk29-check"],
        &["bench", "--progressive", "--similarity"],
        &["bench", "--similarity", "--maize"],
        &["bench", "--hybrid", "--workers", "4"],
        &["bench", "--overlap"],
        &["bench", "--overlap", "--parity-verified", "--evaluation"],
        &["bench", "--overlap", "--parity-verified", "--workers", "4"],
        &["bench", "--excess-overlap"],
        &[
            "bench",
            "--excess-overlap",
            "--parity-verified",
            "--evaluation",
        ],
        &[
            "bench",
            "--excess-overlap",
            "--parity-verified",
            "--workers",
            "4",
        ],
        &["bench", "--prescreen", "--maize"],
        &["bench", "--prescreen", "--evaluation"],
        &["bench", "--length-matched", "--evaluation"],
        &["bench", "--length-matched", "--workers", "4"],
        &["bench", "--length-matched", "--prescreen"],
        &["bench", "--index-reuse", "--evaluation"],
        &["bench", "--index-reuse", "--workers", "4"],
        &["bench", "--sparse-screen", "--evaluation"],
        &["bench", "--sparse-screen", "--workers", "4"],
        &["bench", "--sparse-screen", "--prescreen"],
        &["bench", "--selective-screen", "--evaluation"],
        &["bench", "--selective-screen", "--workers", "4"],
        &["bench", "--selective-screen", "--sparse-screen"],
        &["bench", "--hybrid", "--evaluation", "--parity-verified"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_wavekernel"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn wk29_never_opens_final_groups_without_attestation() {
    let output = Command::new(env!("CARGO_BIN_EXE_wavekernel"))
        .args(["bench", "--wk29", "--parity-verified"])
        .env("WK_BENCH_HOST", "test")
        .env_remove("WK_RESTED")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("WK_RESTED"));
}

#[cfg(not(all(feature = "gpu", feature = "wfa2")))]
#[test]
fn no_backends_means_unavailable_not_fake_timings() {
    for mode in [
        "--packed-limits",
        "--metal-variance",
        "--progressive",
        "--similarity",
        "--hybrid",
        "--prescreen",
        "--length-matched",
        "--index-reuse",
        "--sparse-screen",
        "--selective-screen",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_wavekernel"))
            .args(["bench", mode])
            .output()
            .unwrap();
        assert!(!output.status.success());
        let rows: Vec<serde_json::Value> = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["engine_workers"]["pool"], 10);
        if mode == "--length-matched" {
            assert_eq!(rows[0]["workers"], serde_json::json!([4, 10]));
            for method in ["pool", "metal", "length_bypass"] {
                assert_eq!(rows[0]["engine_workers"][method], 10);
                assert_eq!(rows[0]["engine_workers"][format!("{method}4")], 4);
            }
        } else if mode == "--index-reuse" {
            assert_eq!(rows[0]["engine_workers"]["metal_recovery"], 10);
            assert_eq!(rows[0]["plan"].as_array().unwrap().len(), 25);
        } else if matches!(mode, "--sparse-screen" | "--selective-screen") {
            assert_eq!(rows[0]["engine_workers"]["metal_recovery"], 10);
            assert_eq!(rows[0]["plan"].as_array().unwrap().len(), 9);
            let diagnostics = if mode == "--selective-screen" { 6 } else { 3 };
            assert_eq!(
                rows[0]["offline_only"].as_array().unwrap().len(),
                diagnostics
            );
        } else {
            assert_eq!(rows[0]["engine_workers"]["metal_recovery"], 4);
        }
        assert_eq!(rows[1]["type"], "unavailable");
    }
    for mode in [
        "--work-order",
        "--work-order-trace",
        "--overlap",
        "--excess-overlap",
        "--excess",
        "--excess-trace",
    ] {
        let run = |options: &[&str]| {
            Command::new(env!("CARGO_BIN_EXE_wavekernel"))
                .args(["bench", mode])
                .args(options)
                .output()
                .unwrap()
        };
        for invalid in [
            &[][..],
            &["--evaluation"],
            &["--parity-verified", "--workers", "2"],
        ] {
            assert_eq!(run(invalid).status.code(), Some(2));
        }
        let evaluation = run(&["--parity-verified", "--evaluation"]);
        if mode == "--excess" {
            assert_eq!(evaluation.status.code(), Some(1));
            let text = String::from_utf8(evaluation.stdout).unwrap();
            let h: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
            assert_eq!(h["mode"], "excess_evaluation");
            assert_eq!(
                h["plan"],
                serde_json::json!([{"gaps":{"evaluation":true,"cell":"mixed"}}])
            );
            assert_eq!(h["methods"].as_array().unwrap().len(), 11);
            assert_eq!(h["engine_workers"]["excess_bypass4"], 4);
            assert_eq!(h["engine_workers"]["excess_pool"], 10);
        } else {
            assert_eq!(evaluation.status.code(), Some(2));
        }
        let output = run(&["--parity-verified"]);
        assert!(!output.status.success());
        let rows: Vec<serde_json::Value> = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        if mode == "--excess-overlap" {
            assert_eq!(rows[0]["mode"], "excess_overlap");
            assert_eq!(rows[0]["engine_workers"]["metal_recovery"], 10);
            assert_eq!(rows[0]["plan"].as_array().unwrap().len(), 4);
            assert_eq!(rows[0]["methods"].as_array().unwrap().len(), 12);
        } else if mode == "--overlap" {
            assert_eq!(rows[0]["mode"], "overlap");
            assert_eq!(rows[0]["engine_workers"]["metal_recovery"], 10);
            assert_eq!(rows[0]["engine_workers"]["split_shared_pool"], 10);
            assert_eq!(rows[0]["plan"].as_array().unwrap().len(), 12);
            assert_eq!(rows[0]["methods"].as_array().unwrap().len(), 7);
        } else {
            let schema = if mode.starts_with("--excess") {
                "wavekernel-excess-v1"
            } else {
                "wavekernel-work-order-v1"
            };
            assert_eq!(rows[0]["schema"], schema);
            assert_eq!(rows[0]["diagnostic"], mode.ends_with("-trace"));
            assert_eq!(rows[0]["workers"], serde_json::json!([4, 10]));
        }
        assert_eq!(rows[1]["type"], "unavailable");
    }
    let selection = Command::new(env!("CARGO_BIN_EXE_wavekernel"))
        .args(["bench", "--selection", "--parity-verified"])
        .output()
        .unwrap();
    assert!(!selection.status.success());
    let rows: Vec<serde_json::Value> = String::from_utf8(selection.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows[0]["schema"], "wavekernel-selection-v1");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["type"], "unavailable");

    let crossover = Command::new(env!("CARGO_BIN_EXE_wavekernel"))
        .args(["bench", "--crossover", "--parity-verified"])
        .output()
        .unwrap();
    assert!(!crossover.status.success());
    let rows: Vec<serde_json::Value> = String::from_utf8(crossover.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows[0]["schema"], "wavekernel-crossover-v1");
    assert_eq!(rows.len(), 312);
    assert!(rows[1..].iter().all(|r| r["type"] == "unavailable"));

    let stream = Command::new(env!("CARGO_BIN_EXE_wavekernel"))
        .args(["bench", "--async-batches"])
        .output()
        .unwrap();
    assert!(!stream.status.success());
    let rows: Vec<serde_json::Value> = String::from_utf8(stream.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows[0]["schema"], "wavekernel-async-batches-v1");
    assert_eq!(rows.len(), 5);
    assert!(rows[1..].iter().all(|r| r["type"] == "unavailable"));

    let extensions = Command::new(env!("CARGO_BIN_EXE_wavekernel"))
        .args(["bench", "--extensions"])
        .output()
        .unwrap();
    assert!(!extensions.status.success());
    let rows: Vec<serde_json::Value> = String::from_utf8(extensions.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows[0]["schema"], "wavekernel-extensions-v1");
    assert_eq!(rows.len(), 5);
    assert!(rows[1..].iter().all(|row| row["type"] == "unavailable"));

    let limits = Command::new(env!("CARGO_BIN_EXE_wavekernel"))
        .args(["bench", "--score-limits"])
        .output()
        .unwrap();
    assert!(!limits.status.success());
    let rows: Vec<serde_json::Value> = String::from_utf8(limits.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows[0]["schema"], "wavekernel-score-limits-v1");
    assert_eq!(rows.len(), 16);
    assert!(rows[1..].iter().all(|row| row["type"] == "unavailable"));

    let widths = Command::new(env!("CARGO_BIN_EXE_wavekernel"))
        .args(["bench", "--workgroup-sizes"])
        .output()
        .unwrap();
    assert!(!widths.status.success());
    let rows: Vec<serde_json::Value> = String::from_utf8(widths.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows[0]["schema"], "wavekernel-workgroup-sizes-v1");
    assert_eq!(rows.len(), 6);
    assert!(rows[1..].iter().all(|row| row["type"] == "unavailable"));

    let profile = Command::new(env!("CARGO_BIN_EXE_wavekernel"))
        .args(["bench", "--profile-metal"])
        .output()
        .unwrap();
    assert!(!profile.status.success());
    let rows: Vec<serde_json::Value> = String::from_utf8(profile.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows[0]["schema"], "wavekernel-metal-profile-v1");
    assert_eq!(rows.len(), 4);
    assert!(rows[1..].iter().all(|row| row["type"] == "unavailable"));

    let output = Command::new(env!("CARGO_BIN_EXE_wavekernel"))
        .args(["bench", "--full"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let records: Vec<serde_json::Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(records[0]["schema"], "wavekernel-bench-v1");
    assert_eq!(records.len(), 26);
    assert!(
        records[1..]
            .iter()
            .all(|r| r["type"] == "unavailable" && r["reason"].is_string())
    );
}
