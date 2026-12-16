struct Input {
    id: u32,
    query_offset: u32,
    query_len: u32,
    candidate_offset: u32,
    candidate_len: u32,
}

struct Receipt {
    id: u32,
    query_len: u32,
    candidate_len: u32,
    query_hash: u32,
    candidate_hash: u32,
    status: u32,
}

@group(0) @binding(0) var<storage, read> inputs: array<Input>;
@group(0) @binding(1) var<storage, read> bases: array<u32>;
@group(0) @binding(2) var<storage, read_write> results: array<Receipt>;

// FNV-1a over the original ASCII bytes, not the final word's padding.
fn checksum(offset: u32, length: u32) -> u32 {
    var hash = 0x811c9dc5u;
    for (var i = 0u; i < length; i++) {
        let pos = offset + i;
        let base = (bases[pos / 4u] >> (8u * (pos % 4u))) & 255u;
        hash = (hash ^ base) * 0x01000193u;
    }
    return hash;
}

// The host dispatches exactly one group per live pair, never buffer capacity.
@compute @workgroup_size(1)
fn round_trip(@builtin(workgroup_id) group: vec3<u32>) {
    let pair = inputs[group.x];
    results[group.x] = Receipt(
        pair.id, pair.query_len, pair.candidate_len,
        checksum(pair.query_offset, pair.query_len),
        checksum(pair.candidate_offset, pair.candidate_len),
        1u,
    );
}
