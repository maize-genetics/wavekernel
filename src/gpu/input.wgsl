struct Input {
    id: u32,
    query_offset: u32,
    query_len: u32,
    candidate_offset: u32,
    candidate_len: u32,
}

@group(0) @binding(0) var<storage, read> inputs: array<Input>;
@group(0) @binding(1) var<storage, read> bases: array<u32>;

fn base_at(pos: u32) -> u32 {
    return (bases[pos / 4u] >> (8u * (pos % 4u))) & 255u;
}
