use super::{
    GpuError, Transport, open,
    profile::{Timer, Timestamps, Trace},
};
use crate::bench::{
    capacity::LIMITS,
    extension::Extension,
    groups::PAIRS,
    profile::Phases,
    widths::{CONTROL, LANES},
};
use crate::{Batch, BatchError, PairResult, Score};
use bytemuck::{Pod, Zeroable};

// Seven i32 rows, each spanning -S..=S plus two guard cells. Reserve a
// 16-byte block per workgroup variable for the flag and array rounding.
fn score_limit(storage: u32) -> u32 {
    let width = storage.saturating_sub(4 * 16) / (7 * 4);
    let limit = width.saturating_sub(3) / 2;
    limit - limit % 32
}

// WGSL rounds each workgroup variable separately, not each nested Row.
// Keep the original conservative default above for the frozen control.
fn storage_bytes(limit: u32, pairs: u32) -> u32 {
    // Each array contains all slots. Up to four completion words fit in 16 B.
    let row = 4 * (2 * limit + 3) * pairs;
    (3 * row).next_multiple_of(16) + 2 * (2 * row).next_multiple_of(16) + 16
}

fn supports_limit(limit: u32, pairs: u32, storage: u32) -> bool {
    LIMITS.contains(&limit) && PAIRS.contains(&pairs) && storage_bytes(limit, pairs) <= storage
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
    lanes: u32,
    adapter_limits: wgpu::Limits,
    timestamps: Option<Timestamps>,
}

fn supports_width(lanes: u32, limits: &wgpu::Limits) -> bool {
    LANES.contains(&lanes)
        && lanes <= limits.max_compute_workgroup_size_x
        && lanes <= limits.max_compute_invocations_per_workgroup
}

impl GpuScorer {
    pub fn new() -> Result<Self, GpuError> {
        Self::with_workgroup_size(CONTROL)
    }

    /// Experimental one-pair pipeline. Only the lane count and stride change.
    pub fn with_workgroup_size(lanes: u32) -> Result<Self, GpuError> {
        Self::build(false, lanes, None, Extension::Byte, 1)
    }

    /// Compile the same 64-lane shader with a fixed inclusive cost bound.
    pub fn with_score_limit(limit: u32) -> Result<Self, GpuError> {
        Self::with_pairs_per_group(1, limit)
    }

    /// Split 64 lanes evenly among independent alignments at a fixed bound.
    pub fn with_pairs_per_group(pairs: u32, limit: u32) -> Result<Self, GpuError> {
        Self::build(false, CONTROL, Some(limit), Extension::Byte, pairs)
    }

    pub fn pairs_per_group(&self) -> u32 {
        self.transport.pairs_per_group
    }

    pub fn supports_pairs_per_group(&self, pairs: u32, limit: u32) -> bool {
        self.supports_workgroup_size(CONTROL)
            && supports_limit(
                limit,
                pairs,
                self.limits().1.max_compute_workgroup_storage_size,
            )
    }

    /// Compile the selected host encoding and match loop as one configuration.
    pub fn with_extension(extension: Extension) -> Result<Self, GpuError> {
        Self::build(false, CONTROL, None, extension, 1)
    }

    /// Experimental synchronous, single-pair pipeline with an inclusive bound.
    pub fn with_extension_limit(extension: Extension, limit: u32) -> Result<Self, GpuError> {
        Self::build(false, CONTROL, Some(limit), extension, 1)
    }

    pub fn with_extension_profiled(extension: Extension) -> Result<Self, GpuError> {
        Self::build(true, CONTROL, None, extension, 1)
    }

    pub fn extension(&self) -> Extension {
        self.transport.packed.extension
    }

    /// Request compute pass timestamps only when supported by the adapter.
    pub fn new_profiled() -> Result<Self, GpuError> {
        Self::with_extension_profiled(Extension::Byte)
    }

    fn build(
        profiling: bool,
        lanes: u32,
        requested: Option<u32>,
        extension: Extension,
        pairs: u32,
    ) -> Result<Self, GpuError> {
        let (device, queue, adapter_limits) = open(profiling)?;
        let limits = device.limits();
        if !supports_width(lanes, &limits) {
            return Err(GpuError::Unavailable(format!(
                "unsupported workgroup width {lanes} (X limit {}, invocations {})",
                limits.max_compute_workgroup_size_x, limits.max_compute_invocations_per_workgroup
            )));
        }
        let storage = limits.max_compute_workgroup_storage_size;
        let limit = requested.unwrap_or_else(|| score_limit(storage));
        if requested.is_some() && !supports_limit(limit, pairs, storage) {
            return Err(GpuError::Unavailable(format!(
                "unsupported score limit {limit} with {pairs} pairs per group (granted {storage} bytes)"
            )));
        }
        if limit == 0 {
            return Err(GpuError::Unavailable(format!(
                "insufficient workgroup storage ({storage} bytes)"
            )));
        }
        let extend = match extension {
            Extension::Byte => include_str!("byte.wgsl"),
            Extension::Word | Extension::TwoBit => include_str!("word.wgsl"),
        };
        let bits = if extension == Extension::TwoBit { 2 } else { 8 };
        let shader = format!(
            "const LIMIT: i32 = {limit};\nconst LANES = {lanes};\nconst PAIRS = {pairs};\nconst BITS = {bits}u;\n{extend}\n{}",
            include_str!("score.wgsl")
        );
        let mut transport = Transport::new(device, queue, "score", &shader)?;
        transport.pairs_per_group = pairs;
        transport.packed.extension = extension;
        let timestamps = Timestamps::new(&transport.device, &transport.queue);
        transport.check_device()?;
        Ok(Self {
            transport,
            limit,
            lanes,
            adapter_limits,
            timestamps,
        })
    }

    /// The highest exact cost supported by this pipeline, inclusive.
    pub fn score_limit(&self) -> u32 {
        self.limit
    }

    pub fn supports_score_limit(&self, limit: u32) -> bool {
        supports_limit(
            limit,
            self.pairs_per_group(),
            self.transport
                .device
                .limits()
                .max_compute_workgroup_storage_size,
        )
    }

    /// Workgroup storage charged against the granted device limit.
    pub fn workgroup_storage_bytes(&self) -> u32 {
        storage_bytes(self.limit, self.pairs_per_group())
    }

    pub fn adapter_info(&self) -> wgpu::AdapterInfo {
        self.transport.device.adapter_info()
    }

    pub fn workgroup_size(&self) -> u32 {
        self.lanes
    }

    pub fn supports_workgroup_size(&self, lanes: u32) -> bool {
        supports_width(lanes, &self.transport.device.limits())
    }

    /// Adapter capabilities, then the limits actually granted to the scorer.
    pub fn limits(&self) -> (&wgpu::Limits, wgpu::Limits) {
        (&self.adapter_limits, self.transport.device.limits())
    }

    pub fn score(&mut self, batch: &Batch<'_>) -> Result<Vec<PairResult>, BatchError<GpuError>> {
        self.transport.score_batch(batch, self.limit, &mut ())
    }

    #[cfg(feature = "wfa2")]
    pub(crate) fn stream(
        &mut self,
        batches: &[Batch<'_>],
        depth: usize,
        mut deliver: impl FnMut(&Batch<'_>, Vec<PairResult>) -> Result<(), String>,
    ) -> Result<crate::bench::stream::Stats, String> {
        let limit = self.limit;
        self.transport.stream(batches, depth, |index, records| {
            let batch = &batches[index];
            let scores = batch
                .score_with(|_| records.into_iter().map(|r| r.decode(limit)).collect())
                .map_err(|e| e.to_string())?;
            deliver(batch, scores)
        })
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
    fn widths_require_both_x_and_invocation_capacity() {
        let mut limits = wgpu::Limits::default();
        for width in LANES {
            assert!(supports_width(width, &limits));
        }
        for width in [0, 17, 256] {
            assert!(!supports_width(width, &limits));
        }
        limits.max_compute_workgroup_size_x = 64;
        assert!(!supports_width(128, &limits));
        assert!(supports_width(64, &limits));
        limits.max_compute_invocations_per_workgroup = 32;
        assert!(!supports_width(64, &limits));
        assert!(supports_width(32, &limits));
    }

    #[test]
    fn workgroup_budget_includes_guards_and_scratch() {
        assert_eq!(score_limit(0), 0);
        assert_eq!(score_limit(16_384), 288);
        for storage in 2048..=32_768 {
            let limit = score_limit(storage);
            assert!(storage_bytes(limit, 1) <= storage);
        }
    }

    #[test]
    fn fixed_limits_require_exact_rounded_storage() {
        for (limit, bytes) in [(32, 1920), (64, 3712), (128, 7296), (288, 16256)] {
            assert_eq!(storage_bytes(limit, 1), bytes);
            assert!(supports_limit(limit, 1, bytes));
            assert!(!supports_limit(limit, 1, bytes - 1));
        }
        for invalid in [0, 33, 256, u32::MAX] {
            assert!(!supports_limit(invalid, 1, u32::MAX));
        }
        for pairs in [0, 3, 8, u32::MAX] {
            assert!(!supports_limit(32, pairs, u32::MAX));
        }
        for (pairs, bytes) in [(2, 3776), (4, 7520)] {
            assert_eq!(storage_bytes(32, pairs), bytes);
            assert!(supports_limit(32, pairs, bytes));
            assert!(!supports_limit(32, pairs, bytes - 1));
        }
        assert!(supports_limit(128, 2, 16384));
        assert!(!supports_limit(128, 4, 16384));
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
