use super::{
    GpuError, Transport, open,
    profile::{Timer, Timestamps, Trace},
};
use crate::bench::profile::Phases;
use crate::{Batch, BatchError, PairResult, Score};
use bytemuck::{Pod, Zeroable};

// Seven i32 rows, each spanning -S..=S plus two guard cells. Reserve a
// 16-byte block per workgroup variable for the flag and array rounding.
fn score_limit(storage: u32) -> u32 {
    let width = storage.saturating_sub(4 * 16) / (7 * 4);
    let limit = width.saturating_sub(3) / 2;
    limit - limit % 32
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RawScore {
    id: u32,
    status: u32,
    cost: u32,
}

impl RawScore {
    fn decode(self, limit: u32) -> Result<PairResult, GpuError> {
        let Self { id, status, cost } = self;
        let score = match status {
            1 if cost <= limit => Score::Complete(cost),
            2 if cost == 0 => Score::OverLimit,
            _ => return Err(GpuError::InvalidScore { id, status, cost }),
        };
        Ok(PairResult { id, score })
    }
}

/// Bounded global affine-gap alignment on Metal. Never invokes CPU recovery.
pub struct GpuScorer {
    transport: Transport<RawScore>,
    limit: u32,
    timestamps: Option<Timestamps>,
}

impl GpuScorer {
    pub fn new() -> Result<Self, GpuError> {
        Self::build(false)
    }

    /// Request compute pass timestamps only when supported by the adapter.
    pub fn new_profiled() -> Result<Self, GpuError> {
        Self::build(true)
    }

    fn build(profiling: bool) -> Result<Self, GpuError> {
        let (device, queue) = open(profiling)?;
        let storage = device.limits().max_compute_workgroup_storage_size;
        let limit = score_limit(storage);
        if limit == 0 {
            return Err(GpuError::Unavailable(format!(
                "insufficient workgroup storage ({storage} bytes)"
            )));
        }
        let shader = format!(
            "const LIMIT: i32 = {limit};\n{}",
            include_str!("score.wgsl")
        );
        let transport = Transport::new(device, queue, "score", &shader)?;
        let timestamps = Timestamps::new(&transport.device, &transport.queue);
        transport.check_device()?;
        Ok(Self {
            transport,
            limit,
            timestamps,
        })
    }

    /// The highest exact cost supported by this pipeline, inclusive.
    pub fn score_limit(&self) -> u32 {
        self.limit
    }

    pub fn adapter_info(&self) -> wgpu::AdapterInfo {
        self.transport.device.adapter_info()
    }

    pub fn score(&mut self, batch: &Batch<'_>) -> Result<Vec<PairResult>, BatchError<GpuError>> {
        self.transport.score_batch(batch, self.limit, &mut ())
    }

    pub fn timestamp_period_ns(&self) -> Option<f32> {
        self.timestamps
            .as_ref()
            .map(|_| self.transport.queue.get_timestamp_period())
    }

    /// Accumulate phases across calls. Without timestamp support only the host is timed.
    pub fn score_profiled(
        &mut self,
        batch: &Batch<'_>,
        phases: &mut Phases,
    ) -> Result<Vec<PairResult>, BatchError<GpuError>> {
        let mut timer = Timer::new(phases, self.timestamps.as_ref());
        self.transport.score_batch(batch, self.limit, &mut timer)
    }
}

impl Transport<RawScore> {
    fn score_batch(
        &mut self,
        batch: &Batch<'_>,
        limit: u32,
        trace: &mut impl Trace,
    ) -> Result<Vec<PairResult>, BatchError<GpuError>> {
        let scores = batch.score_with(|pairs| {
            let (results, _) = self.run(pairs, trace)?;
            results.into_iter().map(|r| r.decode(limit)).collect()
        })?;
        trace.mark(|p| &mut p.decoding_ns);
        Ok(scores)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workgroup_budget_includes_guards_and_scratch() {
        assert_eq!(score_limit(0), 0);
        assert_eq!(score_limit(16_384), 288);
        for storage in 2048..=32_768 {
            let limit = score_limit(storage);
            let row = 4 * (2 * limit + 3);
            let matches = (3 * row).next_multiple_of(16);
            let gaps = (2 * row).next_multiple_of(16);
            assert!(matches + 2 * gaps + 16 <= storage);
        }
    }

    #[test]
    fn malformed_results_are_not_capacity_misses() {
        for (status, cost) in [(0, 0), (1, 33), (2, 32), (3, 0)] {
            let raw = RawScore {
                id: 7,
                status,
                cost,
            };
            assert!(matches!(raw.decode(32), Err(GpuError::InvalidScore { .. })));
        }
    }
}
