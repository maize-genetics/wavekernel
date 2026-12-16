use crate::bench::profile::Phases;
use std::time::Instant;
use wgpu::BufferUsages as Usage;

pub(super) const QUERY_BYTES: u64 = 2 * wgpu::QUERY_SIZE as u64;

pub(super) struct Timestamps {
    pub set: wgpu::QuerySet,
    pub resolve: wgpu::Buffer,
    period: f32,
}

impl Timestamps {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
            .then(|| Self {
                set: device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("score pass"),
                    ty: wgpu::QueryType::Timestamp,
                    count: 2,
                }),
                resolve: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("score timestamps"),
                    size: QUERY_BYTES,
                    usage: Usage::QUERY_RESOLVE | Usage::COPY_SRC,
                    mapped_at_creation: false,
                }),
                period: queue.get_timestamp_period(),
            })
    }
}

// Monomorphize away all clock reads and query commands on the ordinary path.
pub(super) trait Trace {
    fn mark(&mut self, _phase: fn(&mut Phases) -> &mut u64) {}
    fn transfers(&mut self, _inputs: u64, _bases: u64, _scores: u64) {}
    fn timestamps(&self) -> Option<&Timestamps> {
        None
    }
    fn finish_dispatch(&mut self, _data: &[u8]) {}
}

impl Trace for () {}

pub(super) struct Timer<'a> {
    last: Instant,
    prior_submit_wait_ns: u64,
    phases: &'a mut Phases,
    timestamps: Option<&'a Timestamps>,
}

impl<'a> Timer<'a> {
    pub fn new(phases: &'a mut Phases, timestamps: Option<&'a Timestamps>) -> Self {
        Self {
            last: Instant::now(),
            prior_submit_wait_ns: phases.submission_ns + phases.waiting_ns,
            phases,
            timestamps,
        }
    }
}

impl Trace for Timer<'_> {
    fn transfers(&mut self, inputs: u64, bases: u64, scores: u64) {
        let bytes = &mut self.phases.transfers;
        bytes.input_bytes += inputs;
        bytes.base_bytes += bases;
        bytes.score_bytes += scores;
        if self.timestamps.is_some() {
            bytes.timestamp_bytes += QUERY_BYTES;
        }
    }

    fn mark(&mut self, phase: fn(&mut Phases) -> &mut u64) {
        let now = Instant::now();
        *phase(self.phases) += now.duration_since(self.last).as_nanos() as u64;
        self.last = now;
    }

    fn timestamps(&self) -> Option<&Timestamps> {
        self.timestamps
    }

    fn finish_dispatch(&mut self, data: &[u8]) {
        // The pass cannot start before submit or outlast the map callback.
        // Check each dispatch independently, even within a repeated trial.
        let total = self.phases.submission_ns + self.phases.waiting_ns;
        let window = total - self.prior_submit_wait_ns;
        self.prior_submit_wait_ns = total;
        let ns = self.timestamps.and_then(|t| {
            // A 12-byte score stride need not leave the suffix u64-aligned.
            let ticks = bytemuck::pod_read_unaligned::<[u64; 2]>(data);
            compute_ns(ticks, t.period, window)
        });
        if self.timestamps.is_some() && ns.is_none() {
            self.phases.invalid_timestamp_count += 1;
        }
        record_dispatch(self.phases, ns);
    }
}

// Never report a partial device total if one dispatch is missing.
fn record_dispatch(p: &mut Phases, ns: Option<u64>) {
    p.gpu_compute_ns = if p.dispatches == 0 {
        ns
    } else {
        p.gpu_compute_ns.zip(ns).and_then(|(a, b)| a.checked_add(b))
    };
    p.dispatches += 1;
}

fn compute_ns([start, end]: [u64; 2], period: f32, window: u64) -> Option<u64> {
    if start == 0 || end <= start || end == u64::MAX || !period.is_finite() || period <= 0.0 {
        return None;
    }
    let ns = ((end - start) as f64 * f64::from(period)).round() as u64;
    (ns > 0 && ns <= window).then_some(ns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convert_ticks_before_rounding_and_reject_missing_samples() {
        assert_eq!(compute_ns([100, 103], 2.5, 8), Some(8));
        assert_eq!(compute_ns([100, 103], 2.5, 7), None);
        for ticks in [[0, 0], [0, 8], [10, 10], [10, 9], [10, u64::MAX]] {
            assert_eq!(compute_ns(ticks, 1.0, 100), None);
        }
        assert_eq!(compute_ns([1, 2], 0.0, 100), None);
    }

    #[test]
    fn missing_dispatch_invalidates_the_whole_device_total() {
        let mut phases = Phases::default();
        record_dispatch(&mut phases, Some(7));
        record_dispatch(&mut phases, Some(3));
        assert_eq!(phases.gpu_compute_ns, Some(10));
        record_dispatch(&mut phases, None);
        record_dispatch(&mut phases, Some(8));
        assert_eq!(phases.dispatches, 4);
        assert_eq!(phases.gpu_compute_ns, None);
    }
}
