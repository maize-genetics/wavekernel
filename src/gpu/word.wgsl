// BITS is 8 for ASCII, 2 for packed DNA. Earlier bases are less significant.
const PER_WORD = 32u / BITS;

fn window(pos: u32, remaining: u32) -> u32 {
    let index = pos / PER_WORD;
    let skip = pos % PER_WORD;
    let shift = skip * BITS;
    var word = bases[index] >> shift;
    // Only touch a second word if it contains a required base. In particular,
    // no sentinel load past the binding and no shift by 32 when aligned.
    if skip != 0u && remaining > PER_WORD - skip {
        word |= bases[index + 1u] << (32u - shift);
    }
    return word;
}

fn extend(pair: Input, start: i32, k: i32) -> i32 {
    if start < 0 { return start; }
    var x = u32(start);
    var y = u32(start - k);
    var remaining = min(pair.query_len - x, pair.candidate_len - y);
    while remaining != 0u {
        let diff = window(pair.query_offset + x, remaining)
                 ^ window(pair.candidate_offset + y, remaining);
        // Bits above a short tail may belong to a neighbor, not this pair.
        if diff != 0u {
            return i32(x + min(remaining, countTrailingZeros(diff) / BITS));
        }
        let step = min(remaining, PER_WORD);
        x += step;
        y += step;
        remaining -= step;
    }
    return i32(x);
}
