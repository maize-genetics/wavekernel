//! Epic 4 P1: frozen CPU cutoff comparison. No trace in either decision process.
use super::{prescreen, schedule::admit};
use crate::{
    Batch, PairResult, Score,
    bench::TRIALS,
    cpu::{CpuScorer, diagnostic as diag},
    digest,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const ARMS: [&str; 3] = ["wfa2", "control", "candidate"];
const WARMUPS: usize = 2;
const CONTROL: diag::GapRange = diag::GapRange {
    minimum: 6001,
    cap_below_4000: None,
};
const CANDIDATE: diag::GapRange = diag::GapRange {
    minimum: 2000,
    cap_below_4000: None,
};

fn routes(batch: &Batch<'_>) -> Result<Value, String> {
    let mut control = Vec::new();
    let mut candidate = Vec::new();
    for pair in &batch.pairs {
        let (a, b) = (pair.query().len(), pair.candidate().len());
        let old = CONTROL.routes(pair);
        let new = CANDIDATE.routes(pair);
        if (old && !new)
            || (new != old) != ((2000..=6000).contains(&a.abs_diff(b)) && a.max(b) <= 14000)
        {
            return Err(format!("unexpected assignment for {}", pair.id()));
        }
        if old {
            control.push(pair.id());
        }
        if new {
            candidate.push(pair.id());
        }
    }
    Ok(json!({"wfa2":[], "control":control, "candidate":candidate}))
}

fn ordered(scores: &[PairResult]) -> Result<Vec<[u32; 2]>, String> {
    scores
        .iter()
        .map(|r| match r.score {
            Score::Complete(cost) => Ok([r.id, cost]),
            Score::OverLimit => Err(format!("unresolved ID {}", r.id)),
        })
        .collect()
}

fn trials(
    cpu: &mut CpuScorer,
    work: &str,
    batch: &Batch<'_>,
    oracle: &[PairResult],
    traced: bool,
    emit: &mut impl FnMut(Value),
) -> Result<(), String> {
    let workers = diag::workers(cpu);
    for repeat in 0..WARMUPS + TRIALS {
        let mut order = [0, 1, 2];
        order.rotate_left((repeat / 2) % ARMS.len());
        if repeat % 2 == 1 {
            order.reverse();
        }
        for i in order {
            let trace = (traced && repeat >= WARMUPS).then(|| diag::Trace::new(workers));
            let counts = diag::Attempts::default();
            let start = Instant::now();
            admit(batch)?;
            let result = match i {
                0 => diag::initial(cpu, batch, false, trace.as_ref(), start),
                1 => CONTROL.score(cpu, batch, trace.as_ref(), start, &counts),
                _ => CANDIDATE.score(cpu, batch, trace.as_ref(), start, &counts),
            };
            let elapsed_ns = start.elapsed().as_nanos();
            let scores = result.map_err(|e| e.to_string())?;
            if scores != oracle {
                return Err(format!(
                    "ordered WFA2 mismatch: {work} {workers} {repeat} {}",
                    ARMS[i]
                ));
            }
            let mut row = json!({"type":"trial","work":work,"workers":workers,
                "repeat":repeat,"arm":ARMS[i],"elapsed_ns":elapsed_ns,"attempts":counts,
                "results":ordered(&scores)?});
            if let Some(t) = trace {
                row["tasks"] = json!(t.tasks().collect::<Vec<_>>());
            }
            emit(row);
        }
    }
    Ok(())
}

/// Invoked by tools/p1.py after checking the freeze and launch conditions.
pub fn measure_p1(path: &str, round: &str, mut emit: impl FnMut(Value)) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let plan: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let traced = round == "trace";
    let fresh = plan["mode"] == "confirmation";
    if plan["schema"] != "wavekernel-p1-v1"
        || !(fresh || plan["mode"] == "development")
        || !matches!(round, "a" | "b" | "trace")
        || (fresh && (traced || std::env::var("WK_RESTED").as_deref() != Ok("1")))
    {
        return Err("invalid P1 launch".into());
    }
    let session = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    emit(
        json!({"type":"run","session":session,"plan":digest(Sha256::new_with_prefix(bytes)),
        "round":round,"profile":env!("WK_PROFILE"),"rustc":env!("WK_RUSTC"),"wfa2":env!("WK_WFA2"),
        "unit":"ns","arms":ARMS,"trials":TRIALS,"warmups":WARMUPS}),
    );
    let mut inputs = Vec::new();
    for spec in plan["workloads"].as_array().ok_or("missing workloads")? {
        let work = spec["work"].as_str().ok_or("missing workload")?;
        if traced && work != "mixed" {
            continue;
        }
        let data = if fresh {
            if !matches!(work, "mixed" | "gap_2000_3999" | "gap_4000_6000") {
                return Err("unknown P1 workload".into());
            }
            prescreen::locked_inputs(&format!("data/p1-gaps/{work}.tsv"), spec)?
        } else {
            prescreen::inputs(false, work)?
        };
        inputs.push((work, spec, data));
    }
    // Validate every panel and length-only mask before the first oracle call.
    let mut batches = Vec::new();
    for (work, spec, data) in &inputs {
        let (batch, checksum) = data.prepare()?;
        admit(&batch)?;
        let mask = routes(&batch)?;
        if spec["sha256"] != checksum || spec["n"] != batch.pairs.len() || spec["routes"] != mask {
            return Err(format!("changed input or route: {work}"));
        }
        batches.push((*work, batch, checksum, mask));
    }
    let setup = |workers, emit: &mut dyn FnMut(Value)| {
        let start = Instant::now();
        let cpu = CpuScorer::new(workers).map_err(|e| e.to_string())?;
        emit(json!({"type":"setup","workers":workers,"cold_ns":start.elapsed().as_nanos()}));
        Ok::<_, String>(cpu)
    };
    let mut single = setup(1, &mut emit)?;
    let mut panels = Vec::new();
    for (work, batch, checksum, mask) in batches {
        let truth = single.score(&batch).map_err(|e| e.to_string())?;
        let results = ordered(&truth)?;
        let hash = digest(Sha256::new_with_prefix(
            serde_json::to_vec(&results).unwrap(),
        ));
        emit(
            json!({"type":"oracle","work":work,"sha256":checksum,"routes":mask,
            "results":results,"ordered_sha256":hash}),
        );
        panels.push((work, batch, truth));
    }
    drop(single);
    for workers in [10, 4] {
        let mut cpu = setup(workers, &mut emit)?;
        for (work, batch, truth) in &panels {
            trials(&mut cpu, work, batch, truth, traced, &mut emit)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Pair, cpu::CpuPolicy};

    #[test]
    #[ignore = "requires the locked external mixed development TSV"]
    fn public_policies_on_mixed_development() {
        let data = prescreen::inputs(false, "mixed").unwrap();
        let (batch, _) = data.prepare().unwrap();
        let oracle = CpuScorer::new(1).unwrap().score(&batch).unwrap();
        assert_eq!(oracle.len(), 2048);
        for workers in [4, 10] {
            let mut cpu = CpuScorer::new(workers).unwrap();
            for (policy, expected) in [
                (CpuPolicy::Wfa2, 0),
                (CpuPolicy::Excess6001, 35),
                (CpuPolicy::Excess2000, 53),
            ] {
                let routed = batch.pairs.iter().filter(|p| policy.uses_excess(p)).count();
                assert_eq!(routed, expected);
                assert_eq!(cpu.score_with_policy(&batch, policy).unwrap(), oracle);
            }
        }
    }

    #[test]
    fn cutoff_edges_both_ways() {
        let bases = vec![b'A'; 14001];
        for d in [1999, 2000, 2001, 5999, 6000, 6001, 10000, 10001] {
            for n in [13999, 14000, 14001] {
                let (a, b) = (&bases[..n], &bases[..n - d]);
                for (q, c) in [(a, b), (b, a)] {
                    let p = Pair::new(7, q, c).unwrap();
                    assert!(!CpuPolicy::Wfa2.uses_excess(&p));
                    assert_eq!(CpuPolicy::Excess6001.uses_excess(&p), CONTROL.routes(&p));
                    assert_eq!(CpuPolicy::Excess2000.uses_excess(&p), CANDIDATE.routes(&p));
                    assert_eq!(
                        CONTROL.routes(&p),
                        n <= 14000 && (6001..=10000).contains(&d)
                    );
                    assert_eq!(
                        CANDIDATE.routes(&p),
                        n <= 14000 && (2000..=10000).contains(&d)
                    );
                }
            }
        }
    }

    #[test]
    fn ordered_parity_with_dp_and_intact_long_gaps() {
        let long = vec![b'A'; 6005];
        let mut ref_scores = vec![];
        let mut pairs = vec![];
        for (id, a, b) in [
            (42, &b""[..], &b"AG"[..]),
            (5, b"ACGT", b"AGT"),
            (1, b"C", b"T"),
        ] {
            pairs.push(Pair::new(id, a, b).unwrap());
            ref_scores.push([id, crate::reference::cost(a, b)]);
        }
        pairs.push(Pair::new(3, b"AAAA", &long).unwrap());
        pairs.push(Pair::new(9, &long[..2004], b"AAAA").unwrap());
        ref_scores.extend([[3, 6002], [9, 2001]]);
        let batch = Batch::new(pairs).unwrap();
        let truth = CpuScorer::new(1).unwrap().score(&batch).unwrap();
        assert_eq!(ordered(&truth).unwrap(), ref_scores);
        let mut cpu = CpuScorer::new(4).unwrap();
        trials(&mut cpu, "test", &batch, &truth, false, &mut |row| {
            assert_eq!(row["results"], json!(ref_scores));
            assert_eq!(
                row["attempts"]["excess"],
                routes(&batch).unwrap()[row["arm"].as_str().unwrap()]
                    .as_array()
                    .unwrap()
                    .len()
            );
        })
        .unwrap();
    }
}
