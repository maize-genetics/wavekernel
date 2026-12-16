// LANES is the total width. Each slot owns STRIDE lanes and seven rows.
const STRIDE = LANES / PAIRS;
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
var<workgroup> matches: array<array<Row, 3>, PAIRS>;
var<workgroup> deletions: array<array<Row, 2>, PAIRS>;
var<workgroup> insertions: array<array<Row, 2>, PAIRS>;
var<workgroup> finished: array<u32, PAIRS>; // cost + 1, zero while active

@compute @workgroup_size(LANES)
fn score(@builtin(workgroup_id) group: vec3<u32>,
         @builtin(local_invocation_index) local: u32) {
    let slot = local / u32(STRIDE);
    let lane = local % u32(STRIDE);
    let index = group.x * u32(PAIRS) + slot;
    let pair = inputs[index];
    let n = i32(pair.query_len);
    let m = i32(pair.candidate_len);
    var cost = 0u;

    for (var s = 0; s <= LIMIT; s++) {
        let prev = (s + 2) % 3; // M[s-1]
        let open_row = (s + 1) % 3; // M[s-2]
        let gap_row = (s + 1) % 2; // D,I[s-1]
        for (var k = i32(lane) - s; cost == 0u && k <= s; k += STRIDE) {
            let j = k + LIMIT + 1;
            var del = -1;
            var ins = -1;
            var x = 0; // s = 0 has just the origin, before match extension.
            if s > 0 {
                // A gap opens for 2 and extends for 1. Check the predecessor
                // before consuming a byte, in particular at a terminal gap.
                let left = max(matches[slot][open_row][j - 1], deletions[slot][gap_row][j - 1]) - 1;
                if left >= 0 && left < n {
                    del = left + 1;
                }
                let right = max(matches[slot][open_row][j + 1], insertions[slot][gap_row][j + 1]) - 1;
                if right >= 0 && right - (k + 1) < m {
                    ins = right;
                }
                x = max(del, ins);
                let diagonal = matches[slot][prev][j] - 1;
                if diagonal >= 0 && diagonal < n && diagonal - k < m {
                    x = max(x, diagonal + 1);
                }
            }

            x = extend(pair, x, k);
            deletions[slot][s % 2][j] = del + 1;
            insertions[slot][s % 2][j] = ins + 1;
            matches[slot][s % 3][j] = x + 1;
            if x == n && x - k == m {
                finished[slot] = u32(s) + 1u; // Only the endpoint diagonal writes.
            }
        }
        // Even completed and padded slots participate in every barrier.
        // Only the uniform snapshot of the whole group controls early exit.
        let state = workgroupUniformLoad(&finished);
        cost = state[slot];
        var complete = true;
        for (var i = 0; i < PAIRS; i++) {
            complete = complete && state[i] != 0u;
        }
        if complete {
            break;
        }
    }
    if lane == 0u {
        if cost != 0u {
            results[index] = RawScore(pair.id, 1u, cost - 1u);
        } else {
            results[index] = RawScore(pair.id, 2u, 0u);
        }
    }
}
