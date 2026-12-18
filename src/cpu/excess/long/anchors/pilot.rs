//! Development only. No oracle, prior path, or timing is available to the scheduler.
use super::*;
use std::cmp::Reverse;
use std::sync::atomic::{AtomicUsize, Ordering};

type Schedule = (Vec<PairResult>, Vec<u32>, u128);

fn schedule(
    batch: &Batch<'_>,
    cpu: &mut CpuScorer,
    mode: &str,
) -> Result<Schedule, BatchError<CpuError>> {
    if mode == "ordinary" {
        return Ok((cpu.score(batch)?, vec![], 0));
    }
    let Execution::Parallel(pool) = &cpu.0 else {
        unreachable!()
    };
    let start = Instant::now();
    let mut order = Vec::new();
    for (i, &p) in batch.pairs.iter().enumerate() {
        let key = match mode {
            "length" => p.query().len().abs_diff(p.candidate().len()),
            "chain" => scan(p, true).map_err(BatchError::Backend)?.priority,
            _ => panic!("unknown schedule"),
        };
        order.push((Reverse(key), i));
    }
    order.sort_unstable();
    let feature_ns = start.elapsed().as_nanos();
    // Sorting a Rayon input alone doesn't guarantee the largest jobs start
    // first. Both priority arms use the same queue and thread-local handles.
    let next = AtomicUsize::new(0);
    let results = batch.score_with(|pairs| {
        let chunks = pool.broadcast(|_| {
            let mut local = vec![];
            while let Some(&(_, i)) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
                local.push((i, score_on_worker(&pairs[i])?));
            }
            Ok::<_, CpuError>(local)
        });
        let mut restored = vec![
            PairResult {
                id: 0,
                score: Score::OverLimit
            };
            pairs.len()
        ];
        for chunk in chunks {
            for (i, result) in chunk? {
                restored[i] = result;
            }
        }
        Ok(restored)
    })?;
    Ok((
        results,
        order.iter().map(|&(_, i)| batch.pairs[i].id()).collect(),
        feature_ns,
    ))
}

fn serial(engine: &mut Engine, p: Pair<'_>, mode: &str) -> Result<serde_json::Value, CpuError> {
    let (mut chain_ns, mut build_ns, mut proof_ns, mut recovery_ns) = (0, 0, 0, 0);
    let (mut upper, mut decision, mut features) = (None, None, None);
    let start = Instant::now();
    let (cost, runs) = match mode {
        "plain" | "reduction" | "unmasked" => {
            let result = match mode {
                "unmasked" => screen::unmasked(p, &mut engine.score)?,
                "reduction" => {
                    score_one::<false>(Reduce, p, &mut engine.score, &mut Trace::default())?
                }
                _ => engine.score.align(&p)?,
            };
            assert_eq!(result.id, p.id());
            let Score::Complete(value) = result.score else {
                panic!("incomplete control")
            };
            (Some(value), None)
        }
        "direct_path" => {
            let exact = engine.trace.align(&p)?;
            assert_eq!(exact.id, p.id());
            (Some(exact.cost), Some(exact.runs))
        }
        "candidate" | "score" | "path" => {
            let chain = scan(p, true)?;
            chain_ns = start.elapsed().as_nanos();
            let stage = Instant::now();
            let proposal = candidate(p, &chain.anchors, WIDTH, &mut engine.trace)?;
            build_ns = stage.elapsed().as_nanos();
            upper = proposal.as_ref().map(|c| c.upper);
            if mode == "candidate" {
                features = Some(chain);
                (None, proposal.map(|c| c.runs))
            } else {
                let stage = Instant::now();
                let d = decide(p, proposal.as_ref(), u32::MAX, |pair, limit| {
                    engine.score.bounded(pair, limit)
                })?;
                proof_ns = stage.elapsed().as_nanos();
                decision = Some(d);
                let stage = Instant::now();
                let result = engine.finish(p, proposal, d, mode == "path")?;
                if matches!(d, Decision::Bypass | Decision::Exhausted)
                    || (mode == "path" && matches!(d, Decision::Cheaper(_)))
                {
                    recovery_ns = stage.elapsed().as_nanos();
                }
                (Some(result.cost), result.runs)
            }
        }
        _ => panic!("unknown serial mode"),
    };
    let elapsed = start.elapsed().as_nanos();
    // The unmasked comparison, formatting and independent Python replay
    // are outside the timer. All required native checks are inside.
    let comparison = if mode == "candidate" {
        let stage = Instant::now();
        let unmasked = scan(p, false)?;
        Some((stage.elapsed().as_nanos(), unmasked))
    } else {
        None
    };
    let cigar = runs.map(|r| {
        (
            r.len(),
            r.iter().map(ToString::to_string).collect::<String>(),
        )
    });
    Ok(json!({
        "id":p.id(), "elapsed":elapsed, "cost":cost, "upper":upper, "decision":decision,
        "chain_ns":chain_ns, "build_ns":build_ns, "proof_ns":proof_ns, "recovery_ns":recovery_ns,
        "features":features, "comparison":comparison, "cigar":cigar
    }))
}

#[test]
#[ignore = "strict development panel only; tools/wk_long_anchors.py"]
fn measure() -> Result<(), Box<dyn Error>> {
    assert_eq!(env!("WK_PROFILE"), "release");
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let (header, data) = input.split_once('\n').unwrap();
    let (workers, mode) = header.split_once(' ').unwrap();
    let workers = workers.parse::<usize>()?;
    let mut pairs = Vec::new();
    for (i, line) in data.lines().enumerate() {
        let mut fields = line.split('\t');
        let id = fields.next().unwrap().parse::<u32>()?;
        let q = fields.next().unwrap().as_bytes();
        let c = fields.next().unwrap().as_bytes();
        assert!(fields.next().is_none() && id as usize == i);
        assert!(q.len() == 100_000 && c.len() <= 100_000);
        pairs.push(Pair::new(id, q, c)?);
    }
    assert_eq!(pairs.len(), 16);
    let batch = Batch::new(pairs)?;
    let digest = crate::digest(Sha256::new_with_prefix(data.as_bytes()));
    let start = Instant::now();
    let mut row = if workers == 1 {
        let mut engine = Engine::new()?;
        let setup = start.elapsed().as_nanos();
        let cases = batch
            .pairs
            .iter()
            .map(|&p| serial(&mut engine, p, mode))
            .collect::<Result<Vec<_>, _>>()?;
        json!({"setup":setup, "cases":cases})
    } else {
        assert!(matches!(workers, 4 | 10));
        let mut cpu = CpuScorer::new(workers)?;
        let setup = start.elapsed().as_nanos();
        let start = Instant::now();
        let (scores, order, feature_ns) = schedule(&batch, &mut cpu, mode)?;
        let elapsed = start.elapsed().as_nanos();
        json!({"setup":setup, "elapsed":elapsed, "feature_ns":feature_ns,
               "order":order, "results":ordered(&scores)})
    };
    row["workers"] = json!(workers);
    row["mode"] = json!(mode);
    row["unit"] = json!("ns");
    row["input_sha256"] = json!(digest);
    println!("P2 {row}");
    Ok(())
}

#[test]
fn priority_is_not_an_id_and_order_is_restored() {
    let batch = Batch::new(vec![
        Pair::new(88, b"ACA", b"AAA").unwrap(),
        Pair::new(2, b"A", b"AAAAAA").unwrap(),
        Pair::new(31, b"AAAAAA", b"A").unwrap(),
    ])
    .unwrap();
    let mut cpu = CpuScorer::new(4).unwrap();
    for mode in ["length", "chain"] {
        let (got, order, _) = schedule(&batch, &mut cpu, mode).unwrap();
        assert_eq!(order, [2, 31, 88]);
        assert_eq!(got, cpu.score(&batch).unwrap());
    }
}
