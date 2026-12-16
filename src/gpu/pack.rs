use super::GpuError;
use crate::Pair;
use bytemuck::{Pod, Zeroable};

// Matches Input in input.wgsl. All offsets and lengths count bytes.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Input {
    id: u32,
    query_offset: u32,
    query_len: u32,
    candidate_offset: u32,
    candidate_len: u32,
}

#[derive(Default)]
pub(super) struct Packed {
    pub inputs: Vec<Input>,
    pub bases: Vec<u8>,
}

impl Packed {
    /// Pack the longest whole-pair prefix that fits one dispatch. The padded
    /// byte count must fit a signed shader coordinate with room for x + 1.
    pub fn fill<R>(&mut self, pairs: &[Pair<'_>], limits: &wgpu::Limits) -> Result<(), GpuError> {
        self.inputs.clear();
        self.bases.clear();
        let Some(first) = pairs.first() else {
            return Ok(());
        };
        let bytes = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size)
            .min(i32::MAX as u64 - 1) as usize;
        let bytes = bytes - bytes % 4;
        let count = (limits.max_compute_workgroups_per_dimension as usize)
            .min(bytes / size_of::<Input>())
            .min(bytes / size_of::<R>());

        for pair in pairs.iter().take(count) {
            let query = pair.query();
            let candidate = pair.candidate();
            let remaining = bytes - self.bases.len();
            if query.len() > remaining || candidate.len() > remaining - query.len() {
                break;
            }
            let query_offset = self.bases.len() as u32;
            self.bases.extend_from_slice(query);
            self.inputs.push(Input {
                id: pair.id(),
                query_offset,
                query_len: query.len() as u32,
                candidate_offset: self.bases.len() as u32,
                candidate_len: candidate.len() as u32,
            });
            self.bases.extend_from_slice(candidate);
        }
        if self.inputs.is_empty() {
            return Err(GpuError::TooLarge(first.id()));
        }
        // Storage bindings must be nonempty, even for all-empty pairs.
        self.bases
            .resize(self.bases.len().max(1).next_multiple_of(4), 0);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::Receipt;

    #[test]
    fn payload_boundary_and_offset_reset() {
        let limits = wgpu::Limits {
            max_storage_buffer_binding_size: 51, // 48 usable bytes
            ..Default::default()
        };
        let pairs = [
            Pair::new(9, b"ACG", &[b'T'; 45]).unwrap(),
            Pair::new(3, b"C", b"GA").unwrap(),
        ];
        let mut packed = Packed::default();
        packed.fill::<Receipt>(&pairs, &limits).unwrap();
        assert_eq!(packed.inputs.len(), 1);
        assert_eq!(packed.bases.len(), 48);
        packed.fill::<Receipt>(&pairs[1..], &limits).unwrap();
        assert_eq!(packed.inputs[0].query_offset, 0);
        assert_eq!(packed.inputs[0].candidate_offset, 1);
        assert_eq!(packed.bases, b"CGA\0");
        let oversized = Pair::new(42, &[b'A'; 48], b"G").unwrap();
        assert!(matches!(
            packed.fill::<Receipt>(&[oversized], &limits),
            Err(GpuError::TooLarge(42))
        ));
    }

    #[test]
    fn records_and_dispatch_have_independent_limits() {
        let pairs = [Pair::new(3, b"", b"").unwrap(); 4];
        let mut limits = wgpu::Limits {
            max_buffer_size: 60, // three inputs but only two receipts
            ..Default::default()
        };
        let mut packed = Packed::default();
        packed.fill::<Receipt>(&pairs, &limits).unwrap();
        assert_eq!(packed.inputs.len(), 2);
        assert_eq!(packed.bases, [0; 4]);
        packed.fill::<[u32; 3]>(&pairs, &limits).unwrap();
        assert_eq!(packed.inputs.len(), 3);
        limits.max_compute_workgroups_per_dimension = 1;
        packed.fill::<Receipt>(&pairs, &limits).unwrap();
        assert_eq!(packed.inputs.len(), 1);
    }
}
