// Original scalar byte loop. The round-trip kernel also uses base_at.
fn extend(pair: Input, start: i32, k: i32) -> i32 {
    let n = i32(pair.query_len);
    let m = i32(pair.candidate_len);
    var x = start;
    while x >= 0 && x < n && x - k < m {
        if base_at(pair.query_offset + u32(x)) != base_at(pair.candidate_offset + u32(x - k)) {
            break;
        }
        x++;
    }
    return x;
}
