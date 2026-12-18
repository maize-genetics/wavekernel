//! P7: one fixed shape per child, with no score handle in the path measurement.
use super::*;
use std::io::Read;
use wavekernel::cpu::CpuAligner;

pub(super) fn run(args: &[String]) -> Result<()> {
    let [_, length, case, size, workers, arm] = args else {
        return Err("expected scale LENGTH CASE SIZE WORKERS score|path".into());
    };
    let n: usize = length.parse()?;
    let size: usize = size.parse()?;
    let workers: usize = workers.parse()?;
    let single = size == 1 && workers == 1 && matches!(arm.as_str(), "score" | "path");
    let panel =
        case == "1pct" && matches!(size, 8 | 32) && matches!(workers, 1 | 4 | 10) && arm == "score";
    if !matches!(n, 250_000 | 500_000 | 1_000_000)
        || !matches!(
            case.as_str(),
            "identical" | "0.1pct" | "1pct" | "gap" | "opposing" | "5pct"
        )
        || !(single || panel)
    {
        return Err("outside the P7 matrix".into());
    }
    // Fixed-width records: the driver independently hashes the canonical TSV
    // including IDs. Reject short or extra input before creating any aligner.
    let start = Instant::now();
    let mut stdin = std::io::stdin().lock();
    let mut inputs = Vec::with_capacity(size);
    for id in 0..size {
        let mut query = vec![0; n];
        let mut candidate = vec![0; if case == "gap" { n - 5000 } else { n }];
        stdin.read_exact(&mut query)?;
        stdin.read_exact(&mut candidate)?;
        inputs.push(Input {
            id: id as u32,
            query,
            candidate,
        });
    }
    if stdin.read(&mut [0])? != 0 {
        return Err("trailing P7 input".into());
    }
    prepare(&inputs, start)?;
    let start = Instant::now();
    let header = |setup: std::time::Duration| {
        println!(
            "{}",
            json!({
                "command": args, "workers": workers, "unit": "ns", "setup": setup.as_nanos(),
                "profile": env!("WK_PROFILE"), "rustc": env!("WK_RUSTC"), "wfa2": env!("WK_WFA2"),
            })
        );
    };
    if arm == "score" {
        let mut cpu = CpuScorer::new(workers)?;
        header(start.elapsed());
        // Single calls get P1's untimed inline stability check. Batches get
        // one separately recorded repeat, both checked against inline by P7.
        measure(&mut cpu, &inputs, 0, false)?;
        if panel {
            measure(&mut cpu, &inputs, 1, false)?;
        }
    } else {
        let mut aligner = CpuAligner::new()?;
        header(start.elapsed());
        let input = &inputs[0];
        let start = Instant::now();
        let pair = Pair::new(input.id, &input.query, &input.candidate)?;
        let construct = start.elapsed();
        let clock = Instant::now();
        let path = aligner.align(&pair)?;
        let owned = clock.elapsed();
        let clock = Instant::now();
        let record = paths::record(&path, pair, path.cost)?;
        let serialize = clock.elapsed();
        let pipeline = start.elapsed();
        println!(
            "{}",
            json!({
                "trial": 0, "status": "complete", "id": path.id, "cost": path.cost,
                "construct": construct.as_nanos(), "owned": owned.as_nanos(),
                "serialize": serialize.as_nanos(), "pipeline": pipeline.as_nanos(), "path": record,
            })
        );
    }
    Ok(())
}
