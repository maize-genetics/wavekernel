//! Development only. Per-task clocks and counters never run in A or B.
use super::{prescreen, schedule::admit};
use crate::{
    Batch, PairResult, Score,
    cpu::{
        CpuScorer,
        diagnostic::{self as diag, p3},
    },
    digest,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    hint::black_box,
    sync::{Mutex, atomic::AtomicUsize},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

fn ordered(scores: &[PairResult]) -> Vec<[u32; 2]> {
    scores
        .iter()
        .map(|r| {
            let Score::Complete(cost) = r.score else {
                panic!("unresolved result")
            };
            [r.id, cost]
        })
        .collect()
}

fn setup(workers: usize) -> CpuScorer {
    let start = Instant::now();
    let cpu = CpuScorer::new(workers).unwrap();
    println!(
        "{}",
        json!({"type":"setup","workers":workers,"cold_ns":start.elapsed().as_nanos()})
    );
    cpu
}

fn trace(cpu: &mut CpuScorer, batch: &Batch<'_>, truth: &[PairResult]) {
    let workers = diag::workers(cpu);
    // Amortize clock reads over a full pass. This isolates just the length predicate.
    let start = Instant::now();
    let routed: usize = (0..1000)
        .map(|_| {
            black_box(&batch.pairs)
                .iter()
                .filter(|p| p3::POLICY.routes(p))
                .count()
        })
        .sum();
    let route_ns = start.elapsed().as_nanos();
    assert_eq!(routed, 53_000);
    println!(
        "{}",
        json!({"type":"routing","workers":workers,"passes":1000,"elapsed_ns":route_ns})
    );
    for repeat in 0..12 {
        let tasks = diag::Trace::new(workers);
        let counts = diag::Attempts::default();
        let start = Instant::now();
        admit(batch).unwrap();
        let scores = p3::POLICY
            .score(cpu, batch, Some(&tasks), start, &counts)
            .unwrap();
        let elapsed = start.elapsed().as_nanos();
        assert_eq!(scores, truth);
        println!(
            "{}",
            json!({"type":"trace","workers":workers,"repeat":repeat,
            "elapsed_ns":elapsed,"tasks":tasks.tasks().collect::<Vec<_>>()})
        );
    }
    let counters = Mutex::new(Vec::new());
    let scores = diag::parallel(cpu, batch, None, Instant::now(), |p| {
        p3::profile(p, |c| counters.lock().unwrap().push((p.id(), c)))
    })
    .unwrap();
    assert_eq!(scores, truth);
    let mut jobs = counters.into_inner().unwrap();
    jobs.sort_by_key(|(id, _)| *id);
    println!(
        "{}",
        json!({"type":"profile","workers":workers,"jobs":jobs})
    );
}

fn trials(cpu: &mut CpuScorer, work: &str, batch: &Batch<'_>, truth: &[PairResult]) {
    let workers = diag::workers(cpu);
    for repeat in 0..12 {
        let mut order = p3::ARMS;
        order.rotate_left((repeat / 2) % p3::ARMS.len());
        if repeat % 2 != 0 {
            order.reverse();
        }
        for arm in order {
            let routed = AtomicUsize::default();
            let start = Instant::now();
            admit(batch).unwrap();
            let results = diag::parallel(cpu, batch, None, start, |p| p3::score(p, arm, &routed));
            let elapsed_ns = start.elapsed().as_nanos();
            let scores = results.unwrap();
            assert_eq!(scores, truth);
            assert_eq!(routed.into_inner(), 53);
            let hash = digest(Sha256::new_with_prefix(
                serde_json::to_vec(&ordered(&scores)).unwrap(),
            ));
            println!(
                "{}",
                json!({"type":"call","workers":workers,"work":work,"repeat":repeat,
                "arm":arm,"elapsed_ns":elapsed_ns,"routed":53,"scores":hash})
            );
        }
    }
    println!(
        "{}",
        json!({"type":"retained","workers":workers,"work":work,
        "bytes":p3::retained(cpu)})
    );
}

#[test]
#[ignore = "requires locked development bases and a release build"]
fn pilot() {
    let session = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let round = std::env::var("WK_P3_ROUND").unwrap_or_else(|_| "trace".into());
    let plan = std::env::var("WK_P3_PLAN")
        .map(|path| digest(Sha256::new_with_prefix(std::fs::read(path).unwrap())))
        .ok();
    println!(
        "{}",
        json!({"type":"p3","round":round,"unit":"ns","session":session,
        "plan":plan,"profile":env!("WK_PROFILE"),"rustc":env!("WK_RUSTC"),"wfa2":env!("WK_WFA2")})
    );
    let input = prescreen::inputs(false, "mixed").unwrap();
    let (mixed, checksum) = input.prepare().unwrap();
    admit(&mixed).unwrap();
    let ids: Vec<_> = mixed
        .pairs
        .iter()
        .filter(|p| p3::POLICY.routes(p))
        .map(|p| p.id())
        .collect();
    assert_eq!((mixed.pairs.len(), ids.len()), (2048, 53));
    let truth = setup(1).score(&mixed).unwrap();
    println!(
        "{}",
        json!({"type":"oracle","sha256":checksum,"targets":ids,"results":ordered(&truth)})
    );
    let targets = Batch::new(
        mixed
            .pairs
            .iter()
            .copied()
            .filter(|p| p3::POLICY.routes(p))
            .collect(),
    )
    .unwrap();
    let subset: Vec<_> = truth
        .iter()
        .copied()
        .filter(|r| ids.contains(&r.id))
        .collect();
    for workers in [10, 4] {
        let mut cpu = setup(workers);
        match round.as_str() {
            "trace" => trace(&mut cpu, &mixed, &truth),
            "a" | "b" => {
                trials(&mut cpu, "targets", &targets, &subset);
                trials(&mut cpu, "mixed", &mixed, &truth);
            }
            _ => panic!("invalid development round"),
        }
    }
}
