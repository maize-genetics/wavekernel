use std::time::Instant;
use wavekernel::{Batch, Pair, gpu::GpuBatch};

// Hash the original bytes, independently of the GPU packing code.
fn checksum(bases: &[u8]) -> u32 {
    bases.iter().fold(0x811c9dc5, |hash, &base| {
        (hash ^ u32::from(base)).wrapping_mul(0x01000193)
    })
}

fn check(gpu: &mut GpuBatch, pairs: &[Pair<'_>], dispatches: usize) {
    let batch = Batch::new(pairs.to_vec()).unwrap();
    let start = Instant::now();
    let trip = gpu.round_trip(&batch).unwrap();
    eprintln!(
        "{} pairs, {} dispatches, host round trip {:?}",
        pairs.len(),
        trip.dispatches,
        start.elapsed()
    );
    assert_eq!(trip.dispatches, dispatches);
    assert_eq!(trip.results.len(), pairs.len());
    for (result, pair) in trip.results.iter().zip(pairs) {
        assert_eq!(result.id, pair.id());
        assert_eq!(result.query_len as usize, pair.query().len());
        assert_eq!(result.candidate_len as usize, pair.candidate().len());
        assert_eq!(result.query_hash, checksum(pair.query()));
        assert_eq!(result.candidate_hash, checksum(pair.candidate()));
    }
}

#[test]
fn ordered_metal_round_trips() {
    let start = Instant::now();
    let mut gpu = GpuBatch::new().unwrap_or_else(|error| panic!("Metal required: {error}"));
    eprintln!("Cold initialization: {:?}", start.elapsed());
    check(&mut gpu, &[], 0);
    let empty = [Pair::new(0, b"", b"").unwrap()];
    check(&mut gpu, &empty, 1);

    let long = b"ACGTT".repeat(1001);
    let mixed = [
        Pair::new(u32::MAX, b"A", b"CGT").unwrap(),
        Pair::new(7, b"", &long).unwrap(),
        Pair::new(0, b"TGCA", b"").unwrap(),
        Pair::new(81, &long, b"TACGT").unwrap(),
        Pair::new(3, b"", b"").unwrap(),
    ];
    check(&mut gpu, &mixed, 1);

    // One more than the device's X dispatch limit forces a second chunk.
    let limit = gpu.limits().max_compute_workgroups_per_dimension;
    let large: Vec<_> = (0..=limit)
        .map(|i| {
            let n = (i % 33) as usize;
            Pair::new(u32::MAX - i, &long[..n], &long[n..35]).unwrap()
        })
        .collect();
    check(&mut gpu, &large, 2);
    check(&mut gpu, &empty, 1);
    check(&mut gpu, &large, 2);
    // Same ID and lengths as the last dispatch, different bytes on both sides.
    let last = large.last().unwrap();
    let changed = Pair::new(
        last.id(),
        &[b'T'; 35][..last.query().len()],
        &[b'C'; 35][..last.candidate().len()],
    )
    .unwrap();
    check(&mut gpu, &[changed], 1);
    check(&mut gpu, &mixed, 1);
}
