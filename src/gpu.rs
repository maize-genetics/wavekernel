//! Ordered Metal transport and bounded, GPU-only alignment.

#[cfg(all(test, feature = "wfa2"))]
mod excess;
mod pack;
mod profile;
mod score;
#[cfg(any(feature = "wfa2", test))]
mod stream;

pub use score::GpuScorer;

use crate::{Batch, Pair};
use bytemuck::{Pod, Zeroable};
use pack::Packed;
use pollster::block_on;
use profile::{QUERY_BYTES, Trace};
use std::{
    marker::PhantomData,
    sync::{Arc, OnceLock, mpsc},
};
use wgpu::{BufferUsages as Usage, util::StagingBelt};

#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("a hardware Metal adapter on Apple silicon is required: {0}")]
    Unavailable(String),
    #[error("Metal device error: {0}")]
    Device(String),
    #[error("pair {0} cannot fit in one Metal dispatch")]
    TooLarge(u32),
    #[error("invalid Metal receipt for pair {id}: {receipt:?}")]
    InvalidReceipt { id: u32, receipt: Receipt },
    #[error("invalid Metal score for pair {id}: status {status}, cost {cost}")]
    InvalidScore { id: u32, status: u32, cost: u32 },
}

/// Matches Receipt in round_trip.wgsl. The hashes are 32-bit FNV-1a.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Receipt {
    pub id: u32,
    pub query_len: u32,
    pub candidate_len: u32,
    pub query_hash: u32,
    pub candidate_hash: u32,
    status: u32,
}

pub struct RoundTrip {
    pub results: Vec<Receipt>,
    pub dispatches: usize,
}

/// Open once per device. Calls finish readback before reusing the buffers.
pub struct GpuBatch(Transport<Receipt>);

impl GpuBatch {
    pub fn new() -> Result<Self, GpuError> {
        let (device, queue, _) = open(false)?;
        Transport::new(
            device,
            queue,
            "round_trip",
            include_str!("gpu/round_trip.wgsl"),
        )
        .map(Self)
    }

    pub fn limits(&self) -> wgpu::Limits {
        self.0.device.limits()
    }

    /// Check status, ID and lengths in input order. The caller can compare
    /// the returned hashes with the original bytes without reusing the packer.
    pub fn round_trip(&mut self, batch: &Batch<'_>) -> Result<RoundTrip, GpuError> {
        let (results, dispatches) = self.0.run(&batch.pairs, &mut ())?;
        for (pair, &receipt) in batch.pairs.iter().zip(&results) {
            if receipt.status != 1
                || receipt.id != pair.id()
                || receipt.query_len as usize != pair.query().len()
                || receipt.candidate_len as usize != pair.candidate().len()
            {
                return Err(GpuError::InvalidReceipt {
                    id: pair.id(),
                    receipt,
                });
            }
        }
        Ok(RoundTrip {
            results,
            dispatches,
        })
    }
}

// Each pipeline fixes the result stride for packing, allocation and readback.
struct Transport<R> {
    record: PhantomData<R>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    failure: Arc<OnceLock<String>>,
    packed: Packed,
    pairs_per_group: u32,
    scratch_per_pair: u64,
    staging: StagingBelt,
    buffers: [Option<Buffers>; 2],
}

// The slot stays empty until this particular mapping has been read and
// unmapped. A failed or abandoned submission cannot return buffers to reuse.
struct Pending {
    slot: usize,
    buffers: Buffers,
    submission: wgpu::SubmissionIndex,
    mapped: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    bytes: u64,
    mapped_bytes: u64,
}

fn open(profiling: bool) -> Result<(wgpu::Device, wgpu::Queue, wgpu::Limits), GpuError> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64"))
        || !wgpu::Instance::enabled_backend_features().contains(wgpu::Backends::METAL)
    {
        return Err(GpuError::Unavailable("unsupported target".into()));
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&Default::default()))
        .map_err(|e| GpuError::Unavailable(e.to_string()))?;
    let info = adapter.get_info();
    if info.backend != wgpu::Backend::Metal
        || !matches!(
            info.device_type,
            wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::DiscreteGpu
        )
    {
        return Err(GpuError::Unavailable(format!("{info:?}")));
    }
    eprintln!(
        "chip/adapter: {} ({:?}), backend: {:?}",
        info.name, info.device_type, info.backend
    );
    let adapter_limits = adapter.limits();
    log_limits("adapter", &adapter_limits);
    let mut descriptor = wgpu::DeviceDescriptor::default();
    if profiling {
        descriptor.required_features = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
    }
    let (device, queue) = block_on(adapter.request_device(&descriptor))
        .map_err(|e| GpuError::Device(e.to_string()))?;
    log_limits("device", &device.limits());
    Ok((device, queue, adapter_limits))
}

impl<R: Pod> Transport<R> {
    fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        entry: &str,
        shader: &str,
    ) -> Result<Self, GpuError> {
        // Keep the first asynchronous failure visible on this and future calls.
        let failure = Arc::new(OnceLock::new());
        let lost = failure.clone();
        device.set_device_lost_callback(move |reason, message| {
            let _ = lost.set(format!("device lost ({reason:?}): {message}"));
        });
        let errors = failure.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            let _ = errors.set(error.to_string());
        }));
        let source = format!("{}\n{shader}", include_str!("gpu/input.wgsl"));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(entry),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: None,
            module: &module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            cache: None,
        });
        let gpu = Self {
            record: PhantomData,
            staging: StagingBelt::new(device.clone(), 64 * 1024),
            device,
            queue,
            pipeline,
            failure,
            packed: Packed::default(),
            pairs_per_group: 1,
            scratch_per_pair: 0,
            buffers: [None, None],
        };
        gpu.check_device()?;
        Ok(gpu)
    }

    fn check_device(&self) -> Result<(), GpuError> {
        match self.failure.get() {
            Some(error) => Err(GpuError::Device(error.clone())),
            None => Ok(()),
        }
    }

    fn run(
        &mut self,
        pairs: &[Pair<'_>],
        trace: &mut impl Trace,
    ) -> Result<(Vec<R>, usize), GpuError> {
        self.check_device()?;
        let limits = self.device.limits();
        let mut results = Vec::with_capacity(pairs.len());
        let mut dispatches = 0;
        while results.len() < pairs.len() {
            let count = self.packed.fill::<R>(
                &pairs[results.len()..],
                &limits,
                self.pairs_per_group as usize,
            )?;
            trace.mark(|p| &mut p.packing_ns);
            let pending = self.submit(0, count, trace)?;
            self.readback(pending, &mut results, trace)?;
            dispatches += 1;
        }
        Ok((results, dispatches))
    }

    fn ensure_buffers(&mut self, slot: usize) -> Result<(), GpuError> {
        let count = self.packed.inputs.len() as u64;
        let bytes = self.packed.bases.len() as u64;
        let (old_count, old_bytes) = self.buffers[slot].as_ref().map_or((0, 0), |b| {
            (b.results.size() / size_of::<R>() as u64, b.bases.size())
        });
        if count > old_count || bytes > old_bytes {
            // Release the retired set before allocating its larger replacement.
            self.buffers[slot] = None;
            self.buffers[slot] = Some(Buffers::new::<R>(
                &self.device,
                &self.pipeline,
                old_count.max(count),
                old_bytes.max(bytes),
                self.scratch_per_pair,
            ));
            self.check_device()?;
        }
        Ok(())
    }

    fn submit(
        &mut self,
        slot: usize,
        count: usize,
        trace: &mut impl Trace,
    ) -> Result<Pending, GpuError> {
        self.ensure_buffers(slot)?;
        let inputs = bytemuck::cast_slice(&self.packed.inputs);
        let bytes = (count * size_of::<R>()) as u64;
        trace.transfers(inputs.len() as u64, self.packed.bases.len() as u64, bytes);
        let buffers = self.buffers[slot].take().unwrap();
        let mut encoder = self.device.create_command_encoder(&Default::default());
        for (target, data) in [
            (&buffers.inputs, inputs),
            (&buffers.bases, self.packed.bases.as_slice()),
        ] {
            let size = wgpu::BufferSize::new(data.len() as u64).unwrap();
            self.staging
                .write_buffer(&mut encoder, target, 0, size)
                .copy_from_slice(data);
        }
        self.staging.finish();
        trace.mark(|p| &mut p.staging_ns);
        // Zero is not a success status. A missed write cannot reuse an old result.
        encoder.clear_buffer(&buffers.results, 0, Some(bytes));
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                timestamp_writes: trace
                    .timestamps()
                    .map(|t| wgpu::ComputePassTimestampWrites {
                        query_set: &t.set,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &buffers.group, &[]);
            pass.dispatch_workgroups((count as u32).div_ceil(self.pairs_per_group), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&buffers.results, 0, &buffers.readback, 0, bytes);
        if let Some(t) = trace.timestamps() {
            encoder.resolve_query_set(&t.set, 0..2, &t.resolve, 0);
            encoder.copy_buffer_to_buffer(&t.resolve, 0, &buffers.readback, bytes, QUERY_BYTES);
        }
        let commands = encoder.finish();
        trace.mark(|p| &mut p.encoding_ns);
        let submission = self.queue.submit([commands]);
        self.check_device()?;
        let submission = submission.ok_or_else(|| {
            // The belt has closed chunks without a successful submission.
            // Never let another call recall them as if it had succeeded.
            let error = self.failure.get_or_init(|| "submission failed".into());
            GpuError::Device(error.clone())
        })?;
        self.staging.recall();
        trace.mark(|p| &mut p.submission_ns);
        let end = bytes
            + if trace.timestamps().is_some() {
                QUERY_BYTES
            } else {
                0
            };
        let (send, mapped) = mpsc::channel();
        buffers
            .readback
            .slice(..end)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
        Ok(Pending {
            slot,
            buffers,
            submission,
            mapped,
            bytes,
            mapped_bytes: end,
        })
    }

    fn readback(
        &mut self,
        pending: Pending,
        results: &mut Vec<R>,
        trace: &mut impl Trace,
    ) -> Result<(), GpuError> {
        let Pending {
            slot,
            buffers,
            submission,
            mapped,
            bytes,
            mapped_bytes,
        } = pending;
        let slice = buffers.readback.slice(..mapped_bytes);
        // Waiting for the latest submission here would also drain slot two.
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: None,
            })
            .map_err(|e| GpuError::Device(format!("poll: {e}")))?;
        self.check_device()?;
        mapped
            .try_recv()
            .map_err(|e| GpuError::Device(format!("readback callback: {e}")))?
            .map_err(|e| GpuError::Device(format!("map: {e}")))?;
        trace.mark(|p| &mut p.waiting_ns);
        let read = slice
            .get_mapped_range()
            .map(|mapped| {
                let (scores, timestamps) = mapped.split_at(bytes as usize);
                results.extend_from_slice(bytemuck::cast_slice(scores));
                trace.finish_dispatch(timestamps);
            })
            .map_err(|e| GpuError::Device(format!("readback: {e}")));
        buffers.readback.unmap();
        self.buffers[slot] = Some(buffers);
        trace.mark(|p| &mut p.readback_ns);
        read
    }
}

struct Buffers {
    inputs: wgpu::Buffer,
    bases: wgpu::Buffer,
    results: wgpu::Buffer,
    readback: wgpu::Buffer,
    group: wgpu::BindGroup,
}

impl Buffers {
    fn new<R>(
        device: &wgpu::Device,
        pipeline: &wgpu::ComputePipeline,
        count: u64,
        payload: u64,
        scratch_per_pair: u64,
    ) -> Self {
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let upload = Usage::STORAGE | Usage::COPY_DST;
        let bytes = count * size_of::<R>() as u64;
        let inputs = buffer("pairs", count * size_of::<pack::Input>() as u64, upload);
        let bases = buffer("bases", payload, upload);
        let results = buffer("results", bytes, upload | Usage::COPY_SRC);
        let extra = if device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            QUERY_BYTES
        } else {
            0
        };
        let readback = buffer("readback", bytes + extra, Usage::MAP_READ | Usage::COPY_DST);
        // Only the tiled experiment needs global scratch. Each slot owns
        // its allocation through the bind group; it is never read back.
        let scratch = (scratch_per_pair != 0)
            .then(|| buffer("scratch", count * scratch_per_pair, Usage::STORAGE));
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: inputs.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: bases.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: results.as_entire_binding(),
            },
        ];
        if let Some(scratch) = &scratch {
            entries.push(wgpu::BindGroupEntry {
                binding: 3,
                resource: scratch.as_entire_binding(),
            });
        }
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("batch"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        Self {
            inputs,
            bases,
            results,
            readback,
            group,
        }
    }
}

fn log_limits(label: &str, limits: &wgpu::Limits) {
    eprintln!(
        "{label}: workgroup storage={} B, size_x={}, invocations={}, groups/dimension={}, buffer={} B, storage binding={} B",
        limits.max_compute_workgroup_storage_size,
        limits.max_compute_workgroup_size_x,
        limits.max_compute_invocations_per_workgroup,
        limits.max_compute_workgroups_per_dimension,
        limits.max_buffer_size,
        limits.max_storage_buffer_binding_size,
    );
}

#[cfg(all(test, not(all(target_os = "macos", target_arch = "aarch64"))))]
#[test]
fn unsupported_targets_report_unavailable() {
    assert!(matches!(GpuBatch::new(), Err(GpuError::Unavailable(_))));
}
