//! P3B. First isolate submission granularity on the same eligible attempts.
use super::*;
use wavekernel::bench::profile::Phases;

fn bounded_cost(r: PairResult) -> Option<u32> {
    match r.score {
        Score::Complete(c) => Some(c),
        Score::OverLimit => None,
    }
}

fn dispatch(
    gpu: &mut GpuScorer,
    groups: &[Group],
    refs: &[Reference],
) -> Result<(bool, Vec<Option<u32>>)> {
    // The untimed preparation uses only the exact first cost for exclusions.
    // Both layouts carry identical globally unique IDs in identical order.
    let mut split = Vec::new();
    let mut flat = Vec::new();
    let mut expected = Vec::new();
    for (g, r) in groups.iter().zip(refs) {
        let base = flat.len();
        for ((q, c), &cost) in g.full.pairs.iter().zip(&r.full).skip(1) {
            let pair = Pair::new(flat.len().try_into()?, q, c)?;
            if !pair.length_exceeds(r.full[0]) {
                flat.push(pair);
                expected.push((cost <= LIMIT).then_some(cost));
            }
        }
        if base < flat.len() {
            split.push(Batch::new(flat[base..].to_vec())?);
        }
    }
    let flat = [Batch::new(flat)?];
    let mut wins = 0;
    let mut records = Vec::new();
    for round in 0..TRIALS + 2 {
        let mut walls = [0; 2];
        let mut order = [0, 1];
        order.rotate_left((round.saturating_sub(2) / 2) % 2);
        if round % 2 != 0 {
            order.reverse();
        }
        for i in order {
            let batches = if i == 0 { &split[..] } else { &flat[..] };
            let mut phases = Phases::default();
            let start = Instant::now();
            let results = batches
                .iter()
                .map(|b| gpu.score_profiled(b, &mut phases))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            walls[i] = ns(start);
            let raw: Vec<_> = results.into_iter().flatten().map(bounded_cost).collect();
            if raw != expected || phases.dispatches != batches.len() {
                return Err("dispatch probe: status, cost or dispatch count mismatch".into());
            }
            if round >= 2 {
                records.push((round - 2, i == 1, walls[i], phases, raw));
            }
        }
        if round >= 2 && walls[0] as f64 / walls[1] as f64 > 1.05 {
            wins += 1;
        }
    }
    for (trial, flat, elapsed_ns, phases, raw) in records {
        println!(
            "{}",
            json!({"type":"dispatch","trial":trial,"flat":flat,
            "elapsed_ns":elapsed_ns,"phases":phases,"raw":raw})
        );
    }
    Ok((wins >= 8, expected))
}

fn metal_call<'a>(
    gpu: &mut GpuScorer,
    ranker: &mut Ranker,
    groups: &'a [Group],
    per_query: bool,
    raw: &mut Vec<Vec<PairResult>>,
) -> Result<Call<'a>> {
    let start = Instant::now();
    let mut answers = Vec::with_capacity(groups.len());
    let size = if per_query { 1 } else { groups.len() };
    for chunk in groups.chunks(size) {
        let inputs = chunk
            .iter()
            .map(|g| batch(&g.full))
            .collect::<Result<Vec<_>>>()?;
        let result = ranker.metal_groups(&inputs, gpu)?;
        if result.minima.len() != chunk.len() {
            return Err("missing Metal group".into());
        }
        raw.push(result.raw_gpu);
        for (g, best) in chunk.iter().zip(result.minima) {
            answers.push(assemble(&g.full, best, Metal, None));
        }
    }
    Ok(Call {
        elapsed_ns: ns(start),
        answers,
    })
}

fn measure(
    gpu: &mut GpuScorer,
    groups: &[Group],
    refs: &[Reference],
    expected: &[Option<u32>],
) -> Result<()> {
    let mut cpus = Vec::new();
    let mut cold = Vec::new();
    for w in WORKERS {
        let start = Instant::now();
        cpus.push(Scheduler::new(w)?);
        cold.push(ns(start));
    }
    let start = Instant::now();
    let mut ranker = Ranker::new()?;
    println!(
        "{}",
        json!({"type":"setup", "ranker_ns":ns(start),
        "workers":WORKERS,"cpu_ns":cold,"batches":BATCHES})
    );
    // The two Metal arms use the same code and one inline WFA2 worker.
    // Only the number of groups per bounded submission changes.
    let arms = [
        ("fixed", 1),
        ("fixed", 4),
        ("fixed", 10),
        ("per_query", 1),
        ("batched", 1),
    ];
    for batch_size in BATCHES {
        let mut records = Vec::new();
        for round in 0..TRIALS + 2 {
            let trial = round.saturating_sub(2);
            let mut order = arms;
            order.rotate_left((trial / 2) % arms.len());
            if round % 2 == 1 {
                order.reverse();
            }
            for (position, (method, workers)) in order.into_iter().enumerate() {
                let mut results = Vec::new();
                let mut calls = Vec::new();
                for chunk in groups.chunks(batch_size) {
                    let call = if method == "fixed" {
                        let i = WORKERS.iter().position(|&w| w == workers).unwrap();
                        cpus[i].call(chunk, Fixed, false)?
                    } else {
                        metal_call(gpu, &mut ranker, chunk, method == "per_query", &mut results)?
                    };
                    calls.push(call);
                }
                verify(&calls, refs)?;
                let raw: Vec<Vec<_>> = results
                    .into_iter()
                    .map(|v| v.into_iter().map(bounded_cost).collect())
                    .collect();
                if method != "fixed" && !raw.iter().flatten().eq(expected) {
                    return Err("raw Metal ranking status mismatch".into());
                }
                if round >= 2 {
                    records.push((trial, position, method, workers, calls, raw));
                }
            }
        }
        for (trial, position, method, workers, calls, raw) in records {
            println!(
                "{}",
                json!({"type":"ranking","batch":batch_size,"trial":trial,
                "position":position,"method":method,"workers":workers,"calls":calls,"raw":raw})
            );
        }
    }
    Ok(())
}

pub(crate) fn run(ranking: bool) -> Result<()> {
    let groups = maize(development::groups()?)?;
    let refs = references(&groups)?;
    let start = Instant::now();
    let mut gpu = GpuScorer::with_extension_limit(Extension::TwoBit, LIMIT)?;
    let setup_ns = ns(start);
    let adapter = gpu.adapter_info();
    println!(
        "{}",
        json!({
            "schema":if ranking {"wk-rank-metal-v1"} else {"wk-rank-dispatch-v1"},
            "manifest":development::DEVELOPMENT,
            "split":"development","bp":1000,"references":refs,"limit":gpu.score_limit(),
            "lanes":gpu.workgroup_size(),"pairs_per_group":gpu.pairs_per_group(),
            "extension":gpu.extension(),"backend":format!("{:?}",adapter.backend),
            "adapter":adapter.name,"setup_ns":setup_ns,"warmups":2,"trials":TRIALS,
            "profile":env!("WK_PROFILE"),"rustc":env!("WK_RUSTC"),
            "wfa2":env!("WK_WFA2"),"wgpu":env!("WK_WGPU")
        })
    );
    let (material, expected) = dispatch(&mut gpu, &groups, &refs)?;
    println!("{}", json!({"type":"gate","material":material}));
    if ranking && material {
        measure(&mut gpu, &groups, &refs, &expected)?;
    }
    Ok(())
}
