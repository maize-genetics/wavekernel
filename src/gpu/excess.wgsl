// P4: one workgroup owns seven guarded global rows. Only the two scan
// snapshots, descriptor, prefix and completion flag are workgroup-local.
struct ExcessResult {
    id: u32,
    status: u32,
    cost: u32,
}
@group(0) @binding(2) var<storage, read_write> results: array<ExcessResult>;
@group(0) @binding(3) var<storage, read_write> rows: array<i32>;
var<workgroup> scans: array<array<i32, LANES>, 2>;
var<workgroup> descriptor: Input;
var<workgroup> prefix: i32;
var<workgroup> finished: u32;

fn advance(i: i32) -> i32 {
    return select(-1, i + 1, i >= 0);
}

// Convert oriented i, k=j-i to word.wgsl's x, x-y and back. Never pass
// an out-of-rectangle paid step to its unsigned remaining-length arithmetic.
fn close_matches(pair: Input, i: i32, k: i32) -> i32 {
    if i < 0 { return -1; }
    let swapped = pair.query_len > pair.candidate_len;
    let x = select(i, i + k, swapped);
    let diagonal = select(-k, k, swapped);
    if u32(x) >= pair.query_len || u32(x - diagonal) >= pair.candidate_len {
        return i;
    }
    return i + (extend(pair, x, diagonal) - x);
}

@compute @workgroup_size(LANES)
fn excess(@builtin(workgroup_id) group: vec3<u32>,
          @builtin(local_invocation_index) lane: u32) {
    if lane == 0u {
        descriptor = inputs[group.x];
        prefix = extend(descriptor, 0, 0);
    }
    let pair = workgroupUniformLoad(&descriptor);
    let initial = workgroupUniformLoad(&prefix);
    let m = min(pair.query_len, pair.candidate_len);
    let d = max(pair.query_len, pair.candidate_len) - m;
    // Admission guarantees d > 0 and CAP >= 1.
    if initial == i32(m) {
        if lane == 0u { results[group.x] = ExcessResult(pair.id, 1u, d + 1u); }
        return;
    }
    let bound = min(m + 1u, CAP);
    let origin = bound / 2u + 1u;
    let goal = origin + d;
    let last = goal + bound / 2u;
    let base = group.x * 7u * PITCH;
    // Reinitialize guards and not-yet-active cells on every submission.
    for (var idx = lane; idx < 7u * PITCH; idx += LANES) {
        rows[base + idx] = select(-1, initial, idx == origin);
    }
    storageBarrier();

    for (var e = 1u; e <= bound; e++) {
        let prev = base + ((e - 1u) % 4u) * PITCH;
        let third = base + ((e + 1u) % 4u) * PITCH;
        let next = base + (e % 4u) * PITCH;
        let older = base + (4u + (e + 1u) % 3u) * PITCH;
        let del = base + (4u + e % 3u) * PITCH;
        var carry = -1;
        for (var tile = origin - e / 2u; tile <= last; tile += LANES) {
            let x = tile + lane;
            var ins = -1;
            if x <= last { ins = rows[prev + x - 1u]; }
            if lane == 0u { ins = max(ins, carry); }
            scans[0][lane] = ins;
            var bank = 0u;
            for (var step = 1u; step < LANES; step *= 2u) {
                workgroupBarrier();
                if lane >= step { ins = max(ins, scans[bank][lane - step]); }
                bank = 1u - bank;
                scans[bank][lane] = ins;
            }
            workgroupBarrier();
            carry = scans[bank][LANES - 1u];
            workgroupBarrier(); // All lanes read the carry before reusing bank 0.

            if x <= last {
                let deletion = advance(max(rows[third + x + 1u], rows[older + x + 1u]));
                let start = max(advance(rows[prev + x]), max(ins, deletion));
                let i = close_matches(pair, start, i32(x) - i32(origin));
                rows[del + x] = deletion;
                rows[next + x] = i;
                if x == goal && i >= i32(m) { finished = d + e; }
            }
        }
        storageBarrier();
        let cost = workgroupUniformLoad(&finished);
        if cost != 0u {
            if lane == 0u { results[group.x] = ExcessResult(pair.id, 1u, cost); }
            return;
        }
    }
    if lane == 0u { results[group.x] = ExcessResult(pair.id, 3u, 0u); }
}
