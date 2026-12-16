// LIMIT is supplied by the host from the granted workgroup storage.
struct RawScore {
    id: u32,
    status: u32,
    cost: u32,
}

@group(0) @binding(2) var<storage, read_write> results: array<RawScore>;

// Diagonal k = x - y, with x query and y candidate bytes consumed.
// Store x + 1 so WGSL's zero-initialized cells decode to unreachable (-1).
// The active range only grows, so previously untouched cells stay unreachable.
alias Row = array<i32, 2 * LIMIT + 3>;
var<workgroup> matches: array<Row, 3>;
var<workgroup> deletions: array<Row, 2>;
var<workgroup> insertions: array<Row, 2>;
var<workgroup> finished: u32;

const LANES = 64;

@compute @workgroup_size(LANES)
fn score(@builtin(workgroup_id) group: vec3<u32>,
         @builtin(local_invocation_index) lane: u32) {
    let pair = inputs[group.x];
    let n = i32(pair.query_len);
    let m = i32(pair.candidate_len);

    for (var s = 0; s <= LIMIT; s++) {
        let prev = (s + 2) % 3; // M[s-1]
        let open_row = (s + 1) % 3; // M[s-2]
        let gap_row = (s + 1) % 2; // D,I[s-1]
        for (var k = i32(lane) - s; k <= s; k += LANES) {
            let j = k + LIMIT + 1;
            var del = -1;
            var ins = -1;
            var x = 0; // s = 0 has just the origin, before match extension.
            if s > 0 {
                // A gap opens for 2 and extends for 1. Check the predecessor
                // before consuming a byte, in particular at a terminal gap.
                let left = max(matches[open_row][j - 1], deletions[gap_row][j - 1]) - 1;
                if left >= 0 && left < n {
                    del = left + 1;
                }
                let right = max(matches[open_row][j + 1], insertions[gap_row][j + 1]) - 1;
                if right >= 0 && right - (k + 1) < m {
                    ins = right;
                }
                x = max(del, ins);
                let diagonal = matches[prev][j] - 1;
                if diagonal >= 0 && diagonal < n && diagonal - k < m {
                    x = max(x, diagonal + 1);
                }
            }

            while x >= 0 && x < n && x - k < m {
                if base_at(pair.query_offset + u32(x)) != base_at(pair.candidate_offset + u32(x - k)) {
                    break;
                }
                x++;
            }
            deletions[s % 2][j] = del + 1;
            insertions[s % 2][j] = ins + 1;
            matches[s % 3][j] = x + 1;
            if x == n && x - k == m {
                finished = 1u; // Only the endpoint diagonal can write this.
            }
        }
        // All lanes, including idle ones, publish this level and agree on exit
        // before any lane reads its neighbors or reuses an older row.
        if workgroupUniformLoad(&finished) != 0u {
            if lane == 0u {
                results[group.x] = RawScore(pair.id, 1u, u32(s));
            }
            return;
        }
    }
    if lane == 0u {
        results[group.x] = RawScore(pair.id, 2u, 0u);
    }
}
