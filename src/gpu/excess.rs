//! P4 development only. No public backend or change to the total-score limit.
use super::*;
use crate::{
    PairResult, Score,
    bench::extension::Extension,
    cpu::{CpuScorer, diagnostic as diag},
};
use std::time::Instant;

mod pilot;

const LANES: u32 = 256;
const CAP: u32 = 640;
const MAX_PAIRS: usize = 64;
const WORKGROUP_BYTES: u32 = LANES * 8 + 32 + 16 + 16;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Raw {
    id: u32,
    status: u32,
    cost: u32,
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Complete(u32),
    Exhausted,
}

impl Raw {
    fn decode(self, pair: &Pair<'_>, cap: u32) -> Result<Outcome, GpuError> {
        let Self { id, status, cost } = self;
        let a = pair.query().len() as u32;
        let b = pair.candidate().len() as u32;
        let d = a.abs_diff(b);
        let upper = a.min(b) + 1;
        match (id == pair.id(), status) {
            (true, 1) if (d + 1..=d + cap.min(upper)).contains(&cost) => {
                Ok(Outcome::Complete(cost))
            }
            (true, 3) if cost == 0 && cap < upper => Ok(Outcome::Exhausted),
            _ => Err(GpuError::InvalidScore { id, status, cost }),
        }
    }
}

struct Tiled {
    transport: Transport<Raw>,
    cap: u32,
}

fn layout(cap: u32, limits: &wgpu::Limits) -> Result<(u32, u64), GpuError> {
    if !(1..=CAP).contains(&cap) {
        return Err(GpuError::Unavailable(format!("invalid excess cap {cap}")));
    }
    let pitch = 10_000 + 2 * (cap / 2) + 3;
    let bytes = u64::from(pitch) * 7 * 4;
    if LANES > limits.max_compute_workgroup_size_x
        || LANES > limits.max_compute_invocations_per_workgroup
        || WORKGROUP_BYTES > limits.max_compute_workgroup_storage_size
        || MAX_PAIRS as u32 > limits.max_compute_workgroups_per_dimension
        || limits.max_storage_buffers_per_shader_stage < 4
        || bytes * MAX_PAIRS as u64
            > limits
                .max_storage_buffer_binding_size
                .min(limits.max_buffer_size)
    {
        return Err(GpuError::Unavailable(
            "insufficient tiled pipeline limits".into(),
        ));
    }
    Ok((pitch, bytes))
}

impl Tiled {
    fn new(cap: u32) -> Result<Self, GpuError> {
        let (device, queue, _) = open(false)?;
        let (pitch, bytes) = layout(cap, &device.limits())?;
        let shader = format!(
            "const BITS = 2u;\nconst CAP = {cap}u;\nconst LANES = {LANES}u;\nconst PITCH = {pitch}u;\n{}\n{}",
            include_str!("word.wgsl"),
            include_str!("excess.wgsl")
        );
        let mut transport = Transport::new(device, queue, "excess", &shader)?;
        transport.scratch_per_pair = bytes;
        transport.packed.extension = Extension::TwoBit;
        Ok(Self { transport, cap })
    }

    // Preserve every raw miss position. Recover only after the entire
    // submission has been validated, on the intact original pairs.
    fn exact(
        &mut self,
        cpu: &mut CpuScorer,
        batch: &Batch<'_>,
    ) -> Result<(Vec<PairResult>, Vec<usize>), String> {
        if batch.pairs.len() > MAX_PAIRS || !batch.pairs.iter().all(diag::excess_eligible) {
            return Err("outside P4 admission".into());
        }
        let (records, dispatches) = self
            .transport
            .run(&batch.pairs, &mut ())
            .map_err(|e| e.to_string())?;
        if dispatches != usize::from(!batch.pairs.is_empty()) || records.len() != batch.pairs.len()
        {
            return Err("unexpected P4 dispatch or result count".into());
        }
        let mut misses = vec![];
        let mut results = Vec::with_capacity(records.len());
        for (i, (record, pair)) in records.into_iter().zip(&batch.pairs).enumerate() {
            let score = match record.decode(pair, self.cap).map_err(|e| e.to_string())? {
                Outcome::Complete(cost) => Score::Complete(cost),
                Outcome::Exhausted => {
                    misses.push(i);
                    continue;
                }
            };
            results.push(PairResult {
                id: pair.id(),
                score,
            });
        }
        if !misses.is_empty() {
            let retry = Batch::new(misses.iter().map(|&i| batch.pairs[i]).collect())
                .map_err(|e| e.to_string())?;
            let recovered = cpu_scores(cpu, &retry)?;
            for (&i, result) in misses.iter().zip(recovered) {
                results.insert(i, result);
            }
        }
        Ok((results, misses))
    }
}

fn cpu_scores(cpu: &mut CpuScorer, batch: &Batch<'_>) -> Result<Vec<PairResult>, String> {
    diag::excess_initial(cpu, batch, None, Instant::now()).map_err(|e| e.to_string())
}

#[test]
fn invalid_limits_and_results_are_not_misses() {
    let mut limits = wgpu::Limits::default();
    for cap in [0, CAP + 1, u32::MAX] {
        assert!(layout(cap, &limits).is_err());
    }
    assert_eq!(layout(CAP, &limits).unwrap(), (10_643, 298_004));
    limits.max_storage_buffer_binding_size = 298_004 * 64 - 1;
    assert!(layout(CAP, &limits).is_err());
    let p = Pair::new(7, b"AC", &[b'A'; 6003]).unwrap();
    for (id, status, cost) in [
        (7, 0, 0),
        (7, 2, 0),
        (8, 3, 0),
        (7, 3, 1),
        (7, 1, 6001),
        (7, 1, 6004),
    ] {
        assert!(Raw { id, status, cost }.decode(&p, 2).is_err());
    }
}

#[test]
#[ignore = "requires Metal"]
fn tiled_metal_edges() -> Result<(), String> {
    let mut metal = Tiled::new(2).map_err(|e| e.to_string())?;
    let mut cpu = CpuScorer::new(10).unwrap();
    let mut single = CpuScorer::new(1).unwrap();
    assert_eq!(
        metal.exact(&mut cpu, &Batch::new(vec![]).unwrap())?,
        (vec![], vec![])
    );
    for d in [6001, 6141, 6142, 6143, 6144, 10_000] {
        let gap = vec![b'T'; d];
        let short = b"ACGT".repeat(1000);
        let terminal = [short.as_slice(), &gap].concat();
        let leading = [gap.as_slice(), &short].concat();
        let exact = [b"A".as_slice(), &gap, b"G"].concat();
        let miss = vec![b'T'; d + 2];
        let cases = [
            (b"AC".as_slice(), miss.as_slice()),
            (&short, &terminal),
            (&short, &leading),
            (b"AC", &exact),
            (b"", &gap),
        ];
        let pairs = cases
            .iter()
            .enumerate()
            .flat_map(|(i, &(a, b))| {
                [
                    Pair::new(u32::MAX - i as u32, a, b).unwrap(),
                    Pair::new(i as u32, b, a).unwrap(),
                ]
            })
            .collect();
        let batch = Batch::new(pairs).unwrap();
        let truth = single.score(&batch).unwrap();
        assert_eq!(cpu_scores(&mut cpu, &batch)?, truth);
        assert_eq!(metal.exact(&mut cpu, &batch)?, (truth, vec![0, 1]));
    }
    let p = Pair::new(1, b"", &[b'A'; 6000]).unwrap();
    assert!(
        metal
            .exact(&mut cpu, &Batch::new(vec![p]).unwrap())
            .is_err()
    );
    // No free matches: e = m + 1. Straddle the pilot cap, with misses
    // between and after completions, on repeated calls to the same buffers.
    let mut metal = Tiled::new(CAP).map_err(|e| e.to_string())?;
    let a = [b'A'; 640];
    let b = [b'C'; 6641];
    let batch = Batch::new(vec![
        Pair::new(7, &a[..639], &b[..6640]).unwrap(),
        Pair::new(2, &a, &b).unwrap(),
        Pair::new(9, &b[..6640], &a[..639]).unwrap(),
        Pair::new(3, &b, &a).unwrap(),
    ])
    .unwrap();
    let truth = single.score(&batch).unwrap();
    assert_eq!(cpu_scores(&mut cpu, &batch)?, truth);
    for _ in 0..2 {
        let (scores, misses) = metal.exact(&mut cpu, &batch)?;
        assert_eq!(misses, [1, 3]);
        assert_eq!(scores, truth);
    }
    Ok(())
}
