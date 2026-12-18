//! Epic 4 P2. One transport slot; finish readback before reusing scratch.
use super::*;

mod long;

const MAX_CHUNK: u64 = 256;

#[derive(Clone, Copy)]
enum Study {
    Short,
    Long,
}

impl Study {
    fn max_length(self) -> usize {
        match self {
            Self::Short => 14_000,
            Self::Long => 100_000,
        }
    }

    fn admits(self, p: &Pair<'_>) -> bool {
        match self {
            Self::Short => diag::excess_eligible(p),
            Self::Long => {
                let (a, b) = (p.query().len(), p.candidate().len());
                (14_001..=self.max_length()).contains(&a.max(b))
                    && (6001..=10_000).contains(&a.abs_diff(b))
            }
        }
    }
}

pub(super) fn capacity(cap: u32, l: &wgpu::Limits) -> Result<(u32, u64, usize), GpuError> {
    capacity_for(Study::Short, cap, l)
}

fn capacity_for(study: Study, cap: u32, l: &wgpu::Limits) -> Result<(u32, u64, usize), GpuError> {
    let (pitch, scratch) = geometry(cap)?;
    let unsupported = || GpuError::Unavailable("insufficient tiled pipeline limits".into());
    if LANES > l.max_compute_workgroup_size_x
        || l.max_compute_workgroup_size_y == 0
        || l.max_compute_workgroup_size_z == 0
        || LANES > l.max_compute_invocations_per_workgroup
        || WORKGROUP_BYTES > l.max_compute_workgroup_storage_size
        || l.max_bind_groups == 0
        || l.max_bindings_per_bind_group < 4
        || l.max_storage_buffers_per_shader_stage < 4
    {
        return Err(unsupported());
    }
    // Bound products by division *before* packing. Even padding each pair
    // separately fits; the real two-bit payload pads only once per chunk.
    // The bound also covers retained maxima from different submissions.
    let bases = 2 * study.max_length() as u64;
    let packed = bases.div_ceil(16) * 4;
    let binding = l.max_storage_buffer_binding_size.min(l.max_buffer_size);
    let count = MAX_CHUNK
        .min(u64::from(l.max_compute_workgroups_per_dimension))
        .min(binding / scratch)
        .min(binding / size_of::<pack::Input>() as u64)
        .min(binding / size_of::<Raw>() as u64) // also bounds unprofiled readback
        .min(binding / packed)
        .min((i32::MAX as u64 - 1) / bases)
        .min(u64::from(u32::MAX) / (scratch / 4)); // WGSL row indices
    if count == 0 {
        return Err(unsupported());
    }
    Ok((pitch, scratch, count as usize))
}

pub(super) struct Scaler {
    pub metal: Tiled,
    pub chunk: usize,
}

pub(super) struct Call {
    pub results: Vec<PairResult>,
    pub misses: Vec<usize>,
    pub dispatches: usize,
    pub recovery_ns: u128,
}

impl Scaler {
    pub fn new() -> Result<Self, GpuError> {
        let (device, queue, _) = open(false)?;
        let (pitch, bytes, chunk) = capacity(CAP, &device.limits())?;
        let metal = Tiled::build(device, queue, CAP, pitch, bytes)?;
        Ok(Self { metal, chunk })
    }

    pub fn exact(&mut self, cpu: &mut CpuScorer, batch: &Batch<'_>) -> Result<Call, String> {
        let transport = &mut self.metal.transport;
        transport.check_device().map_err(|e| e.to_string())?;
        let call = execute(cpu, batch, self.chunk, |pairs| {
            transport.run(pairs, &mut ())
        })?;
        transport.check_device().map_err(|e| e.to_string())?;
        Ok(call)
    }
}

fn execute(
    cpu: &mut CpuScorer,
    batch: &Batch<'_>,
    chunk: usize,
    submit: impl FnMut(&[Pair<'_>]) -> Result<(Vec<Raw>, usize), GpuError>,
) -> Result<Call, String> {
    execute_for(Study::Short, cpu, batch, chunk, submit)
}

fn execute_for(
    study: Study,
    cpu: &mut CpuScorer,
    batch: &Batch<'_>,
    chunk: usize,
    mut submit: impl FnMut(&[Pair<'_>]) -> Result<(Vec<Raw>, usize), GpuError>,
) -> Result<Call, String> {
    if chunk == 0 || !batch.pairs.iter().all(|p| study.admits(p)) {
        return Err("outside tiled admission".into());
    }
    let mut results = vec![
        PairResult {
            id: 0,
            score: Score::OverLimit
        };
        batch.pairs.len()
    ];
    let mut misses = Vec::new();
    let mut dispatches = 0;
    let mut offset = 0;
    for pairs in batch.pairs.chunks(chunk) {
        let (records, count) = submit(pairs).map_err(|e| e.to_string())?;
        if count != 1 || records.len() != pairs.len() {
            return Err("unexpected tiled dispatch or response count".into());
        }
        dispatches += count;
        for (record, pair) in records.into_iter().zip(pairs) {
            match record.decode(pair, CAP).map_err(|e| e.to_string())? {
                Outcome::Complete(cost) => {
                    results[offset] = PairResult {
                        id: pair.id(),
                        score: Score::Complete(cost),
                    };
                }
                Outcome::Exhausted => misses.push(offset),
            }
            // Exactly one record per input; offset never exceeds batch.len().
            offset += 1;
        }
    }
    let mut recovery_ns = 0;
    if !misses.is_empty() {
        let start = Instant::now();
        let retry = Batch::new(misses.iter().map(|&i| batch.pairs[i]).collect())
            .map_err(|e| e.to_string())?;
        let recovered = match study {
            Study::Short => cpu_scores(cpu, &retry)?,
            Study::Long => cpu.score(&retry).map_err(|e| e.to_string())?,
        };
        if recovered.len() != misses.len() {
            return Err("incomplete recovery".into());
        }
        for (&i, result) in misses.iter().zip(recovered) {
            let pair = batch.pairs[i];
            let (a, b) = (pair.query().len(), pair.candidate().len());
            let Score::Complete(cost) = result.score else {
                return Err("unresolved recovery".into());
            };
            if result.id != pair.id()
                || !(a.abs_diff(b) + CAP as usize + 1..=a.max(b) + 1).contains(&(cost as usize))
            {
                return Err("inconsistent exhaustion or recovery".into());
            }
            results[i] = result;
        }
        recovery_ns = start.elapsed().as_nanos();
    }
    Ok(Call {
        results,
        misses,
        dispatches,
        recovery_ns,
    })
}

#[test]
fn limits_and_partial_chunks() {
    let mut limits = wgpu::Limits::default();
    let (pitch, bytes, chunk) = capacity(CAP, &limits).unwrap();
    assert_eq!((pitch, bytes, chunk), (10_643, 298_004, 256));
    assert_eq!(limits.max_storage_buffer_binding_size / bytes, 450);
    let mut cpu = CpuScorer::new(10).unwrap();
    for n in [
        0usize, 1, 63, 64, 65, 255, 256, 257, 449, 450, 451, 512, 1024,
    ] {
        let batch = Batch::new(
            (0..n)
                .map(|i| Pair::new(u32::MAX - i as u32, b"", &[b'C'; 6001]).unwrap())
                .collect(),
        )
        .unwrap();
        let mut sizes = vec![];
        let call = execute(&mut cpu, &batch, chunk, |pairs| {
            sizes.push(pairs.len());
            Ok((
                pairs
                    .iter()
                    .map(|p| Raw {
                        id: p.id(),
                        status: 1,
                        cost: 6002,
                    })
                    .collect(),
                1,
            ))
        })
        .unwrap();
        assert_eq!(call.dispatches, n.div_ceil(256));
        assert_eq!(
            sizes,
            (0..n)
                .step_by(256)
                .map(|i| 256.min(n - i))
                .collect::<Vec<_>>()
        );
        assert_eq!(call.results, cpu_scores(&mut cpu, &batch).unwrap());
        assert!(call.misses.is_empty());
    }
    limits.max_storage_buffer_binding_size = 4 * bytes - 1;
    assert_eq!(capacity(CAP, &limits).unwrap().2, 3);
    limits.max_buffer_size = 2 * bytes;
    assert_eq!(capacity(CAP, &limits).unwrap().2, 2);
    limits.max_compute_workgroups_per_dimension = 1;
    assert_eq!(capacity(CAP, &limits).unwrap().2, 1);
    limits.max_buffer_size = bytes - 1;
    assert!(capacity(CAP, &limits).is_err());
    assert!(
        capacity(
            CAP,
            &wgpu::Limits {
                max_compute_workgroup_storage_size: WORKGROUP_BYTES - 1,
                ..Default::default()
            }
        )
        .is_err()
    );
}

#[test]
fn misses_cross_chunk_boundaries_and_must_actually_exhaust() {
    let mut cpu = CpuScorer::new(10).unwrap();
    let short = &[b'A'; 640];
    let hard = &[b'C'; 6641];
    let easy = &[b'A'; 6641];
    let batch = Batch::new(vec![
        Pair::new(17, short, easy).unwrap(),
        Pair::new(31, hard, short).unwrap(),
        Pair::new(2, short, hard).unwrap(),
        Pair::new(1, easy, short).unwrap(),
        Pair::new(0, short, hard).unwrap(),
    ])
    .unwrap();
    let call = execute(&mut cpu, &batch, 2, |pairs| {
        let records = pairs
            .iter()
            .map(|p| {
                let id = p.id();
                if id == 17 || id == 1 {
                    Raw {
                        id,
                        status: 1,
                        cost: 6002,
                    }
                } else {
                    Raw {
                        id,
                        status: 3,
                        cost: 0,
                    }
                }
            })
            .collect();
        Ok((records, 1))
    })
    .unwrap();
    assert_eq!(call.misses, [1, 2, 4]);
    assert_eq!(call.results, cpu_scores(&mut cpu, &batch).unwrap());
    assert!(
        execute(&mut cpu, &batch, 1, |pairs| {
            Ok((
                vec![Raw {
                    id: pairs[0].id(),
                    status: 3,
                    cost: 0,
                }],
                1,
            ))
        })
        .is_err()
    );
}

#[test]
fn invalid_late_chunk_fails_the_entire_call() {
    let mut cpu = CpuScorer::new(10).unwrap();
    let first = Pair::new(99, &[b'A'; 640], &[b'C'; 6641]).unwrap();
    let last = Pair::new(4, b"", &[b'T'; 6001]).unwrap();
    let batch = Batch::new(vec![first, last]).unwrap();
    let miss = Raw {
        id: 99,
        status: 3,
        cost: 0,
    };
    let ok = Raw {
        id: 4,
        status: 1,
        cost: 6002,
    };
    for bad in [
        Err(GpuError::Device("lost".into())),
        Ok((vec![], 1)),
        Ok((vec![ok, ok], 1)),
        Ok((vec![ok], 2)),
        Ok((vec![miss], 1)),
        Ok((vec![Raw { status: 0, ..ok }], 1)),
        Ok((vec![Raw { cost: 6003, ..ok }], 1)),
        Ok((vec![Raw { id: 4, ..miss }], 1)),
    ] {
        let mut replies = [Ok((vec![miss], 1)), bad].into_iter();
        assert!(execute(&mut cpu, &batch, 1, |_| replies.next().unwrap()).is_err());
    }
    let outside = Pair::new(7, b"", &[b'A'; 6000]).unwrap();
    let batch = Batch::new(vec![first, outside]).unwrap();
    assert!(
        execute(&mut cpu, &batch, 1, |_| panic!(
            "submitted before admission"
        ))
        .is_err()
    );
}
