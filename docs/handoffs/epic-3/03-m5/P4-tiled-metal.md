# M5 P4 · Tiled excess-cost scoring

**Stop for mixed maize.** The 35 long-gap jobs from the original development
batch were slower on Metal than on the ten-worker excess CPU pool in both
processes. Per the [P4 gate](00-brief.md#p4--determine-whether-excess-cost-alignment-is-practical-on-metal),
the entire 2,048-pair batch was **not tested**. Keep the kernel test-only.
The separate 64-pair enriched panel merits an independent test if that
workload matters. It does not establish a minimum useful batch size.

## Target-only development pilot · 17 December 2026

Two unrested processes, A / B. Times are end-to-end median (nearest-rank
p95) ms. Wins:losses count paired CPU/Metal ratios strictly above 1.05
or below its reciprocal. Require eight of ten in **each** process. No
outliers removed. These are development observations, not a [WK21](../WK21.md)
stability-controlled confirmation.

- **35 original targets — stop.** CPU 26.69 (29.14) / 25.76 (28.51);
  Metal 29.77 (31.80) / 29.73 (31.33). Median paired ratios 0.887× /
  0.865×, 0:9 / 0:8. Median paired penalty 3.39 / 3.99 ms. CPU 1,311 /
  1,359 pairs/s; Metal 1,176 / 1,179.
- **First 1 — stop.** CPU 0.88 (0.94) / 0.93 (1.01); Metal 1.78 (2.35) /
  1.45 (1.63), 0:10 both. Metal 560 / 691 pairs/s.
- **First 8 — stop.** CPU 4.95 (5.34) / 4.86 (5.19); Metal 7.02 (7.85) /
  7.05 (7.92), 0:10 both. Metal 1,139 / 1,135 pairs/s. These prefixes
  overlap the 35 and have no independent vote.
- **64 enriched targets — keep as a separate hypothesis.** CPU 32.75
  (35.51) / 31.80 (34.95); Metal 25.19 (35.25) / 25.20 (32.31).
  Median paired ratios 1.282× / 1.219×, 8:2 / 9:0. Median paired saving
  7.16 / 5.61 ms. CPU 1,955 / 2,013 pairs/s; Metal 2,542 / 2,541.
  This is the real `gap_6001_10000` development stratum, not 64 copies
  of a mixed job. No constructed scaling runs or holdouts.

Select by lengths alone: `6001 ≤ d ≤ 10000`, longer length ≤14,000.
Use the original IDs and input order. One reusable ten-worker pool for
the CPU control and exact recovery. Two warmups then ten trials per arm
per size; rotate every two calls to the pair of arms and reverse odd
repeats. Time packing, staging, dispatch, waiting, readback, decoding
and any recovery through ordered results. Check against inline WFA2
outside timing. All 160 timed calls and 32 warmups matched. Every GPU
submission completed all requested scores (2,592 including warmups),
with no cap restarts. Separate edge tests exercise real recoveries.

## P4A · From scalar layers to tiles

Keep [the CPU proof](../02-exact-alignment/P1C-excess-wavefront.md#why-this-is-exact): shorter and
longer consume `i,j`, `k = j − i`, `d = n − m`, and `e = cost − k`.
The old shader consumes query `x`, candidate `y` and uses `h = x − y`.
For shorter query, `(x,y,h) = (i,i+k,−k)`; for longer query it is
`(i+k,i,k)`. After greedy extension recover `i` as `x` or `x−h`,
respectively. Gap names use the **oriented** convention. Never call
the old unsigned match loop beyond either end. Paid steps can overshoot;
only the closed state extends matches. Keep the first `k=d, i≥m` test,
not equality or clipping. Overshoot cannot underprice a legal completion:
from the first boundary the straight terminal gap costs no more than
any continuation to equal overshoot on both strings.

Insertion extends for free. Unrolling the recurrence gives
`I[e,k] = max(M[e−1,t] for t < k)` within the active band. Each lane
seeds from its left neighbor in the previous match row. Include the
previous tile maximum in lane zero. After doubling strides 1 through
128, each lane has the inclusive maximum of its seeds and all earlier
ones. The last lane therefore carries the full maximum to the next tile.
Use −1 for unreachable and for inactive seeds; zero is reachable.
No lane exits early. All lanes cross eight scan barriers and two carry
barriers per tile, including in a partial final tile.

`D[e,k] = advance(max(M[e−3,k+1], D[e−2,k+1]))` with `advance(−1)=−1`.
Four M and three D rows keep all sources distinct from their destination;
the scalar two-row D overwrite would race. The insertion scan needs no
global row. Reset all rows and guards per call. A storage barrier publishes
initialization and each full layer. A uniform load of the endpoint flag
lets the entire group exit together. Groups never share rows.

Before writing WGSL, the [host model](../../../../src/cpu/excess/tiled.rs)
compared active I, D and M cells with the scalar sweep, including both
orientations of all 35 targets (25,125,903 cells per orientation).
Independent final-gap DP checks all 16,129 ordered A/C pairs through
length six at caps from zero through optimum excess + 1. Metal tests
cover partial tiles, empty submissions, terminal gaps, both directions,
invalid limits/results, scratch reuse and ordered recovery at caps 2 and
640, including excess 640 and 641.

## P4B · Bounds and work on the M5

One 256-lane group per job, two-bit bases. **640 is an inclusive excess
cap**, rounded up from the development maximum of 616, not the old
total-cost limit 288. With `B=min(m+1,640)` and `p=floor(B/2)`, at most
`p` deletions can occur. The band `−p..d+p` retains all endpoint paths
within the cap. An unresolved job has internal status 3, cost zero;
only that status permits an exact uncapped CPU retry. Device failures,
invalid IDs, status 2 and malformed costs abort. No public scoring changes.

Granted Metal limits: 16,384 bytes of workgroup storage, 256 lanes in X
and total, 65,535 groups/dimension, 128 MiB storage binding, 256 MiB buffer.
The original six full rows could require 336,096 bytes **per pair**.
This layout uses 2,112 workgroup bytes (two scan banks plus separately
rounded descriptor and two flags). Fixed global pitch `10000+640+3`
includes the zero diagonal and two guards. Seven i32 rows cost 298,004
bytes/job, including 56 guard bytes. Scratch grows with the largest
submission and remains allocated for smaller calls.

- 35: 10,430,140 scratch bytes. Upload 700 descriptor + 140,412 packed
  bytes; stage the same 141,112 bytes. Results and readback 420 bytes each.
- 64: 19,072,256 scratch bytes. Upload 1,280 + 262,920 bytes; stage
  264,200 bytes. Results and readback 768 bytes each. These payloads
  exclude staging-belt chunk slack, allocator overhead and driver storage.

At layer `e` the sweep visits `d+1+p+floor(e/2)` cells in tiles of 256.
For 35 jobs: 3,116 layers, 99,871 tiles summed across groups, 998,710
scan barriers, 3,151 storage barriers and 3,186 uniform loads. The longest
group alone takes 17,375 sequential tiles. For 64: 141,598 tiles but only
13,962 on the longest group. Four i32 reads and two writes per active
cell plus initialization model 613,451,812 / 876,144,608 scratch bytes
for 35 / 64. These are logical accesses, not measured DRAM traffic or
evidence that barriers caused the loss. Both the mix and the number of
groups changed.

## Evidence and reproduction

Local `runs/p4-m5-20261217-230855/`, base `08240f5652ccb13e1b02baac8c8c5911da4f3d2c`.
`manifest.json` hashes the source patch, release test executable, host
proof, both raw logs and transcripts. `report.json` includes the full
per-job model, paired distributions and build metadata. Apple M5, 24 GiB,
macOS 26.6.2, AC, low power off, Rust 1.96.1, WFA2 2.3.5, wgpu 31.0.1.
Peak process RSS 67,452,928 / 67,158,016 bytes. Excluded cold setup ms:
inline 0.014 / 0.015, pool 0.107 / 0.091, Metal 51.54 / 12.62.

- Patch SHA-256 `f32e479001c3e7d4230d5b6478c25f1f7f1755bf978dd2a9416288d0edd73811`
- Binary `ad2c12e5dcfae5fafce33e6ae718b221f9216c459832a997d2434901ae64800d`
- Mixed TSV `e5cd1eb22b18176049d627def9e442d7ddcee5bcdd980481d7437fbcc522cf18`
- Enriched TSV `7c515af79613b3267ee4f5ea43cdc2b80fd21b93324db1b51ae05d25140dbd69`

From the root, replay without Metal or external bases:

```sh
python3 -B tools/test_wk_tiled.py
python3 -B tools/wk_tiled.py runs/p4-m5-20261217-230855
```

With the [WFA2 prerequisites](../../epic-1/WK03.md) and locked development TSVs,
then Metal for the last three commands:

```sh
cargo test --locked --release --features wfa2 --lib cpu::excess::tiled -- --include-ignored --nocapture
cargo test --locked --release --all-features --lib tiled_metal_edges -- --ignored --nocapture
cargo test --locked --release --all-features --lib --bin wavekernel --test gpu_batch --test gpu_score --test parity --test reference -- --test-threads=1
python3 -B tools/wk_tiled.py --run "runs/p4-m5-$(date +%Y%m%d-%H%M%S)"
```
