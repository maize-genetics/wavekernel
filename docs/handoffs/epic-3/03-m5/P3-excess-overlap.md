# M5 P3 · Excess-cost CPU scoring with concurrent Metal

**Keep CPU-only guidance on mixed maize.** The [P2B](P2B-gap-crossover.md)
2,000 bp policy hid the dispatch but did not reliably beat the same CPU
policy scoring the whole batch. Keep static 5% separate. Revisit static
13% only with fresh inputs and stability controls; stop at 1%.

These are two **unrested development** processes, not a new Metal
confirmation. No WK29 evaluation groups, new shader, ranking changes
or public routing changes. The [rested decisions](../../../poc/wavekernel-phase-3.md)
stand. Numbers below are round A / B, median (nearest-rank p95) ms.

## Original mixed development batch

Every length split assigned 118 pairs directly, submitted 1,930 once,
completed 1,908 on Metal and recovered 22 with WFA2. All 2,048 ordered
scores, original dispatch positions and raw statuses matched the inline
WFA2 oracle. There were 35 frozen or 53 P2B excess attempts per call,
including in the whole-batch CPU controls, with no capped restarts.

- **Frozen 6,001 bp:** CPU 72.61 (77.92) / 78.98 (84.04), sequential
  83.93 (90.29) / 87.12 (104.64), concurrent 73.67 (77.11) / 77.12
  (81.95), 27,800 / 26,555 pairs/s. Concurrency won 7:0 / 7:0
  (wins:losses) vs sequential, 1:2 / 3:2 vs matched CPU and 0:10 /
  0:10 vs P2B CPU. Modeled wall 71.98 / 78.33. Observed overlap
  10.10 / 10.13, finish separation 62.26 / 65.97, exposed thread
  time 0.022 / 0.022, recovery 0.97 / 0.94.
- **P2B 2,000 bp:** CPU 47.19 (56.99) / 55.19 (60.28), 43,411 /
  37,111 pairs/s. Sequential 56.08 (61.83) / 63.37 (74.29), concurrent
  48.04 (52.82) / 49.54 (57.57), 42,796 / 41,345 pairs/s. Concurrency
  won 9:0 / 9:0 vs sequential (1.156× / 1.226×, saved 7.30 / 12.84 ms)
  but only 3:4 / 4:1 vs P2B CPU (1.011× / 1.027×, saved 0.50 / 1.42 ms).
  Modeled wall 46.10 / 52.75. Observed overlap 10.39 / 11.19, finish
  separation 32.84 / 36.63, exposed thread time 0.022 / 0.023, recovery
  0.91 / 1.04. Initial CPU time changed from 45.05 / 51.76 sequential
  to 47.09 / 48.62 concurrent. The model holds phase times fixed; it
  is not a lower bound on a different trial.
- **Ordinary WFA2 context:** pool 298.24 / 335.85, Metal-first 308.56 /
  333.04, static concurrent 353.09 / 384.35, length concurrent 302.56 /
  314.82. Both concurrent controls lost 10/10 vs P2B CPU each round.
  Keep all outliers, including the 600.76 ms length-concurrent call in B.

## Static development controls

8,192 × 2 kb, first 4,096 on CPU and the remainder on Metal. No pair
qualified for excess scoring. The length arms had no initial CPU jobs
and launched no thread; they cannot establish overlap.

- **1% — stop.** Concurrent 3.66 (3.96) / 4.16 (6.44), ordinary CPU
  3.27 / 3.35. All 4,096 submissions completed, but 0:8 / 0:8 vs CPU
  and 10:0 / 7:1 vs sequential.
- **5% — keep as a separate workload.** Concurrent 12.88 (15.08) /
  13.97 (14.77), 635,809 / 586,487 pairs/s. Sequential 22.74 / 24.12,
  ordinary CPU 25.62 / 27.74. All 4,096 submissions completed. Won 10:0
  in each round vs sequential, every CPU arm and Metal-first. Paired
  1.980× / 2.008× vs ordinary CPU.
- **13% — revise before drawing a conclusion.** Concurrent 115.45
  (159.43) / 133.21 (143.30), sequential 154.84 / 170.19, ordinary
  CPU 127.03 / 143.07. Won 9:0 / 10:0 vs sequential, 8:2 / 9:0 vs
  ordinary CPU and 8:2 / 8:0 vs both other CPU arms. Only 895 completed;
  3,201 recoveries took 51.50 / 61.15 ms. The A tail exceeded ordinary
  CPU p95 (129.13). WK29's different 13% input was inconclusive. Do not
  pool the two studies or use either input as a new holdout.

## Protocol and evidence

One ten-worker pool for initial work and recovery. The adaptive scheduler
uses the affine length proof (`d ≥ 288` bypasses inclusive total limit
288), preserving order. The uncapped CPU rules use `d` through 10,000
and both lengths ≤14,000. Only initial CPU work can use excess scoring.
Both paths drain before recovery or error. The static and ordinary
length controls use WFA2. Two warmups and ten rotating, reversed paired
trials per arm per cell per process: 960 timed calls and 192 warmups,
zero discrepancies. No per-pair tracing. Cold setup excluded.

Replay computes `wall − min(initial CPU, dispatch)` per sequential trial.
Overlap is the intersection of host intervals, not GPU occupancy. Exposed
thread time excludes the union of those intervals from spawn-through-join.
Savings and ratios are medians of paired observations. Require real
completions and both owners, with control / concurrent strictly above
1.05 in ≥8/10 trials in **each** round vs matched sequential and the
strongest CPU route. The reciprocal defines a loss. `report.json` gives
each comparator separately, plus throughput, p95, phases and work counts
for every arm. A Metal claim still requires [WK21](../WK21.md) controls on
the same build and rested independent evaluations.

Local archive `runs/p3-m5-20261217-225953/`, 17 December 2026.
Apple M5, 24 GiB, macOS 26.6.2, AC, low power off. Rust 1.96.1, WFA2
2.3.5, wgpu 31.0.1, two-bit Metal, 64 lanes, one pair per group.
8,192 pairs / 40 Mi bases per call. Granted 16,384 bytes per workgroup
(16,256 used), 128 MiB per binding, 256 MiB per buffer. Peak process
RSS 191,086,592 / 190,808,064 bytes, below 1 GiB. Cold setup ms:
inline 0.112 / 0.019, ten-worker pool 0.244 / 0.101, unused four-worker
pool 0.046 / 0.031, Metal 82.71 / 13.26.

- Revision `248c5f97279448cc098cecb43e1ad39f932297b3`
- Patch SHA-256 `7ef612cd6e1ca54ac2ae50696b724c92a0ba8393e57185fad51b751439e8349e`
- Binary SHA-256 `316cb37fae65a50dc4260a4e3f66d5216fcb5a93c0f0b9da97fef6219039df5f`
- Report SHA-256 `f891595cf06fa3fa023619b0ea0a94967165b6c4366df4d4b245045e2c192455`

`plan.json` pins the four input SHA-256 values, release, patch and power.
`a.json` and `b.json` bind the plan, logs and raw JSONL. Replay without
a GPU from the repository root:

```sh
out=runs/p3-m5-20261217-225953
python3 -B tools/wk_excess_overlap.py "$out" | cmp - "$out/report.json"
```

## Reproduce on M5

Use the [build prerequisites](../../epic-1/WK03.md) and [locked development
inputs](../../../../testdata/golden/maize-gaps/protocol.md). Run alone. Capture
creates a new directory and invokes `bench --excess-overlap --parity-verified`
twice with `WK_BENCH_HOST=m5-local` and `WK_RESTED=0`.

```sh
set -eC
python3 -B tools/check_maize_gaps.py --with-data
python3 -B -m unittest discover -s tools -p 'test_wk*.py'
cargo test --locked
cargo test --locked --release --all-features --lib --bin wavekernel --test parity -- --test-threads=1
cargo build --locked --release --all-features
target_dir=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
out="runs/p3-m5-$(date +%Y%m%d-%H%M%S)"
python3 -B tools/wk_excess_overlap.py "$out" --capture "$target_dir/release/wavekernel"
python3 -B tools/wk_excess_overlap.py "$out" | cmp - "$out/report.json"
shasum -a 256 "$out/report.json"
```
