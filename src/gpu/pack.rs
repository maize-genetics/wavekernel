use super::GpuError;
use crate::{Pair, bench::extension::Extension};
use bytemuck::{Pod, Zeroable};

// Matches Input in input.wgsl. Coordinates always count original bases.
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
    pub extension: Extension,
    pub inputs: Vec<Input>,
    pub bases: Vec<u8>,
}

// Pair::new already validated ASCII A/C/G/T. Bits 1 and 2 distinguish
// A=0, C=1, G=3, T=2. Earlier bases occupy the low bits of each word.
fn append_two_bit(dst: &mut Vec<u8>, offset: usize, mut seq: &[u8]) {
    let code = |b: u8| (b >> 1) & 3;
    if !offset.is_multiple_of(4) {
        let used = offset % 4;
        let n = (4 - used).min(seq.len());
        let last = dst.last_mut().unwrap();
        for (i, &b) in seq[..n].iter().enumerate() {
            *last |= code(b) << (2 * (used + i));
        }
        seq = &seq[n..];
    }
    let (chunks, tail) = seq.as_chunks::<4>();
    dst.extend(
        chunks
            .iter()
            .map(|&[a, b, c, d]| code(a) | code(b) << 2 | code(c) << 4 | code(d) << 6),
    );
    if !tail.is_empty() {
        let mut byte = 0;
        for (i, &b) in tail.iter().enumerate() {
            byte |= code(b) << (2 * i);
        }
        dst.push(byte);
    }
}

impl Packed {
    /// Pack the longest whole-pair prefix that fits one dispatch. The padded
    /// payload must fit the binding; leave room for x + 1 in base coordinates.
    pub fn fill<R>(
        &mut self,
        pairs: &[Pair<'_>],
        limits: &wgpu::Limits,
        per_group: usize,
    ) -> Result<usize, GpuError> {
        self.inputs.clear();
        self.bases.clear();
        let Some(first) = pairs.first() else {
            return Ok(0);
        };
        let bytes = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size)
            .min(i32::MAX as u64 - 1) as usize;
        let bytes = bytes - bytes % 4;
        let two_bit = self.extension == Extension::TwoBit;
        let capacity = if two_bit {
            bytes.saturating_mul(4).min(i32::MAX as usize - 1)
        } else {
            bytes
        };
        // Reserve enough input and output space for the entire last group.
        let groups = (limits.max_compute_workgroups_per_dimension as usize)
            .min(bytes / size_of::<Input>() / per_group)
            .min(bytes / size_of::<R>() / per_group);
        let count = groups * per_group;

        let mut offset = 0;
        for pair in pairs.iter().take(count) {
            let query = pair.query();
            let candidate = pair.candidate();
            let remaining = capacity - offset;
            if query.len() > remaining || candidate.len() > remaining - query.len() {
                break;
            }
            let candidate_offset = offset + query.len();
            self.inputs.push(Input {
                id: pair.id(),
                query_offset: offset as u32,
                query_len: query.len() as u32,
                candidate_offset: candidate_offset as u32,
                candidate_len: candidate.len() as u32,
            });
            if two_bit {
                append_two_bit(&mut self.bases, offset, query);
                append_two_bit(&mut self.bases, candidate_offset, candidate);
            } else {
                self.bases.extend_from_slice(query);
                self.bases.extend_from_slice(candidate);
            }
            offset = candidate_offset + candidate.len();
        }
        if self.inputs.is_empty() {
            return Err(GpuError::TooLarge(first.id()));
        }
        // Storage bindings must be nonempty, even for all-empty pairs.
        self.bases
            .resize(self.bases.len().max(1).next_multiple_of(4), 0);
        // Fill unused slots with empty pairs (cost zero), never stale metadata
        // from a larger dispatch. Only the real prefix is read back.
        let real = self.inputs.len();
        self.inputs
            .resize(real.next_multiple_of(per_group), Input::zeroed());
        Ok(real)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::Receipt;

    #[test]
    fn two_bit_offsets_padding_and_reuse() {
        let mut packed = Packed {
            extension: Extension::TwoBit,
            ..Default::default()
        };
        let limits = wgpu::Limits::default();
        let seq = b"ACGT".repeat(12);
        for start in 0..16 {
            for len in 0..32 {
                let pairs = [
                    Pair::new(3, b"", &seq[..start]).unwrap(),
                    Pair::new(4, &seq[..len], &seq[1..34]).unwrap(),
                    Pair::new(5, b"G", b"").unwrap(),
                ];
                packed.fill::<[u32; 3]>(&pairs, &limits, 1).unwrap();
                let mut pos = 0;
                for (p, input) in pairs.iter().zip(&packed.inputs) {
                    for (source, offset) in [
                        (p.query(), input.query_offset),
                        (p.candidate(), input.candidate_offset),
                    ] {
                        assert_eq!(offset as usize, pos);
                        for &b in source {
                            let bits = packed.bases[pos / 4] >> (2 * (pos % 4));
                            assert_eq!(b"ACTG"[(bits & 3) as usize], b);
                            pos += 1;
                        }
                    }
                }
                assert_eq!(packed.bases.len(), pos.div_ceil(16) * 4);
                for i in pos..packed.bases.len() * 4 {
                    assert_eq!((packed.bases[i / 4] >> (2 * (i % 4))) & 3, 0);
                }
            }
        }
        packed
            .fill::<Receipt>(&[Pair::new(0, b"", b"").unwrap()], &limits, 1)
            .unwrap();
        assert_eq!(packed.bases, [0; 4]);
    }

    #[test]
    fn two_bit_payload_limit_is_in_bytes_not_bases() {
        let mut packed = Packed {
            extension: Extension::TwoBit,
            ..Default::default()
        };
        let limits = wgpu::Limits {
            max_storage_buffer_binding_size: 51,
            ..Default::default()
        };
        let full = Pair::new(1, &[b'G'; 191], b"T").unwrap();
        let next = Pair::new(2, b"A", b"C").unwrap();
        packed.fill::<Receipt>(&[full, next], &limits, 1).unwrap();
        assert_eq!(packed.inputs.len(), 1);
        assert_eq!(packed.bases.len(), 48);
        packed.fill::<Receipt>(&[next], &limits, 1).unwrap();
        assert_eq!(packed.inputs[0].query_offset, 0);
        assert_eq!(packed.bases, [4, 0, 0, 0]);
        let oversized = Pair::new(42, &[b'A'; 192], b"G").unwrap();
        assert!(matches!(
            packed.fill::<Receipt>(&[oversized], &limits, 1),
            Err(GpuError::TooLarge(42))
        ));
    }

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
        packed.fill::<Receipt>(&pairs, &limits, 1).unwrap();
        assert_eq!(packed.inputs.len(), 1);
        assert_eq!(packed.bases.len(), 48);
        packed.fill::<Receipt>(&pairs[1..], &limits, 1).unwrap();
        assert_eq!(packed.inputs[0].query_offset, 0);
        assert_eq!(packed.inputs[0].candidate_offset, 1);
        assert_eq!(packed.bases, b"CGA\0");
        let oversized = Pair::new(42, &[b'A'; 48], b"G").unwrap();
        assert!(matches!(
            packed.fill::<Receipt>(&[oversized], &limits, 1),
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
        packed.fill::<Receipt>(&pairs, &limits, 1).unwrap();
        assert_eq!(packed.inputs.len(), 2);
        assert_eq!(packed.bases, [0; 4]);
        packed.fill::<[u32; 3]>(&pairs, &limits, 1).unwrap();
        assert_eq!(packed.inputs.len(), 3);
        limits.max_compute_workgroups_per_dimension = 1;
        packed.fill::<Receipt>(&pairs, &limits, 1).unwrap();
        assert_eq!(packed.inputs.len(), 1);
    }

    #[test]
    fn shared_dispatch_reserves_padding_and_clears_reused_slots() {
        let mut packed = Packed::default();
        let mut limits = wgpu::Limits {
            max_compute_workgroups_per_dimension: 1,
            ..Default::default()
        };
        let pairs = [Pair::new(3, b"A", b"T").unwrap(); 9];
        assert_eq!(packed.fill::<Receipt>(&pairs, &limits, 4).unwrap(), 4);
        limits.max_compute_workgroups_per_dimension = 3;
        limits.max_buffer_size = 168; // seven receipts, only one full group
        assert_eq!(packed.fill::<Receipt>(&pairs, &limits, 4).unwrap(), 4);
        assert_eq!(packed.fill::<Receipt>(&pairs[..1], &limits, 4).unwrap(), 1);
        assert_eq!(packed.inputs.len(), 4);
        assert!(
            packed.inputs[1..]
                .iter()
                .all(|i| i.query_len == 0 && i.candidate_len == 0)
        );
        limits.max_buffer_size = 95;
        assert!(matches!(
            packed.fill::<Receipt>(&pairs, &limits, 4),
            Err(GpuError::TooLarge(3))
        ));
    }
}
