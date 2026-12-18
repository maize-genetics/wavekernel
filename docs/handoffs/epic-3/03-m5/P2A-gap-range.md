# M5 P2A · Extending the excess-cost CPU range

**Advance the 4,000 bp cutoff as the next development control.** Seven
changed assignments improved the complete batch in 10/10 paired trials in
both rounds at both worker counts, with no losses. No score or ID errors
in 540 measured calls and 108 warmups across all three processes. This is
an unrested development comparison, not independent confirmation. Keep the
WK29 runner and defaults unchanged. [P2B](P2B-gap-crossover.md) compares
the lower cutoffs and capped restarts against this development control.

## Results · 17 December 2026

Numbers below are round A / B. Times are median (p95) ms; savings and
speedups are medians of paired differences and ratios, respectively.

- **Mixed, ten workers:** current 76.49 (80.55) / 77.28 (83.10) →
  expanded 61.23 (65.62) / 63.04 (64.84). Saved 13.30 / 14.73 ms,
  1.203× / 1.233×. Expanded throughput 33,447 / 32,488 pairs/s.
- **Mixed, four workers:** current 108.46 (112.37) / 117.23 (120.76) →
  expanded 93.05 (93.30) / 99.98 (102.73). Saved 15.51 / 19.87 ms,
  1.166× / 1.199×. Expanded throughput 22,009 / 20,484 pairs/s.
- **WFA2 context only:** mixed ten workers 314.95 (330.63) / 321.30
  (347.65), four workers 499.36 (589.53) / 547.08 (637.33). Both policies
  beat ordinary WFA2 10/10 in each round at both budgets. WFA2/expanded
  was 5.19× / 5.03× at ten, 5.49× / 5.46× at four.

Diagnostics also won 10/10 with zero losses in each round vs current
and vs WFA2. Do not extrapolate the enriched speedup to mixed batches.

- **Seven changed jobs:** ten workers 31.77 (37.89) / 32.58 (35.79) →
  25.07 (26.26) / 25.97 (27.34), 1.27× / 1.25×. Four workers
  47.30 (49.00) / 48.98 (50.03) → 23.20 (23.61) / 23.51 (24.35),
  2.04× / 2.06×.
- **Separate 64-job stratum:** ten workers 190.67 (214.46) / 186.26
  (201.44) → 28.49 (32.57) / 28.44 (32.30), 6.67× / 6.58×. Four workers
  303.88 (308.50) / 324.05 (337.03) → 50.22 (54.31) / 52.26 (57.59),
  6.02× / 6.29×.

### Mixed task trace

Ten-worker task median (p95) ms, current → expanded, then paired ms saved.
Each job has ten observations per policy. `report.json` includes min,
median, p95, worst paired change and win/loss counts for both budgets,
both subset diagnostics and the mixed batch.

- ID 32, excess 114: 30.85 (37.00) → 5.11 (7.14), saved 25.90.
- ID 248, excess 30: 32.29 (36.21) → 1.16 (1.59), saved 30.84.
- ID 347, excess 535: 30.13 (32.01) → 20.06 (23.56), saved 10.81.
- ID 594, excess 806: 37.39 (48.06) → 32.11 (39.53), saved 5.19.
- ID 896, excess 230: 34.46 (39.74) → 10.71 (11.57), saved 24.83.
- ID 1098, excess 56: 16.72 (21.40) → 1.69 (2.34), saved 14.67.
- ID 1397, excess 665: 29.37 (32.21) → 23.25 (25.38), saved 6.32.

ID 594 remained the slowest expanded job. At ten workers it lost twice
and won seven times; worst single regression 7.21 ms. No changed job
regressed on median. Mixed summed work fell from 603.05 to 482.32
worker-ms at ten and 457.68 to 364.56 at four. Median terminal idle share
(worker time after each worker's last task through the last finish,
divided by workers × traced wall time) rose from 21.18% to 22.42% at ten
and 4.27% to 10.07% at four.

## Protocol

[P2A](00-brief.md#p2a-test-one-additional-interval)
changes only the lower difference threshold in the
[exact excess-cost policy](../02-exact-alignment/P1C-excess-wavefront.md). For `d = |query length − candidate length|`,
compare ordinary WFA2, **current** (6,001–10,000) and **expanded** (4,000–10,000).
Both policies require lengths ≤14,000 bp. All other pairs use exact WFA2.
No cap, saved labels, ordering change, Metal, ranking or WK29 holdouts.

Only the entire 2,048-pair chr1–4 mixed development batch counts toward
the decision. Excess assignments are 0 / 35 / 42; in the seven-job subset
and separate 64-job stratum they are 0 / 0 / 7 and 0 / 0 / 64. Preserve
original IDs and order. Time admission, routing, allocation, scoring,
scratch teardown and ordered collection on one reusable pool per budget.
Check ordered IDs and costs against fresh inline WFA2 after every call,
including warmups. The replay independently checks the ordered oracle hashes.

Two separate untraced processes, each with two warmups and ten trials per
arm and cell. Rotate the order every two passes and reverse odd passes.
Require current/expanded >1.05 in ≥8/10 trials **in each round**; use the
reciprocal for a loss. Retain outliers; nearest-rank p95 is the maximum.
A third, traced process supplies per-job times and worker occupancy only.

## Local evidence

`runs/p2a-m5-20261217-224607/` on Apple M5, 24 GiB, macOS 26.6.2, AC,
low power off. Rust 1.96.1, WFA2 2.3.5, release, GPU disabled. Admission
8,192 pairs / 40 Mi bases. A / B / trace peak RSS: 51,052,544 /
50,954,240 / 69,992,448 bytes, all below 1 GiB. Cold setup in µs for
inline, four, ten: A 198.625, 104.792, 203.958; B 13.000, 104.208,
183.708; trace 12.875, 74.209, 120.000. Setup is outside wall time.

Base `0fa388b7d2425927bca9b2fb1e61ede381c3db2a`. SHA-256:

- Measured patch `bc3ba1877c78c7e3b347f2a5c0957ba1840b58de5cd671db79fe4bfa9fb89762`
- Binary `4feb7e32f330b706e15b21508416db7f83d19f7de24cf5e3c4c6241a3fd344fc`
- Mixed `e5cd1eb22b18176049d627def9e442d7ddcee5bcdd980481d7437fbcc522cf18`
- Stratum `053c3a349aee6936df79e78ce8ddce319c28604b09af02eacfb14ab4000dda81`
- Report `e232c17fa653e0c0a9a521b7974e0d53280d3541f5798a6c845da01f85083a32`

```sh
out=runs/p2a-m5-20261217-224607
python3 -B tools/wk_gap_range.py "$out" | cmp - "$out/report.json"
```

## Reproduce

With the [WFA2 prerequisites](../../epic-1/WK03.md) and the two locked
[development TSVs](../../../../testdata/golden/maize-gaps/protocol.md), from the repo root:

```sh
set -eC
cargo test --locked --release --features wfa2 --lib cpu::
python3 -B tools/test_wk_gap_range.py
out="runs/p2a-m5-$(date +%Y%m%d-%H%M%S)"
python3 -B tools/run_gap_range.py "$out"
python3 -B tools/wk_gap_range.py "$out" > "$out/report.json"
```

The launcher builds `cargo build --locked --release --features wfa2 --example wk_gap_range`
and retains the binary, measured source patch, host and power settings,
JSONL, `/usr/bin/time -l` logs and receipts in a new directory. Only the
trace launch uses `--trace`. Replay requires the archive, not the external
sequence files or a GPU. The report separates `vs_current` from `vs_wfa2`;
`saved_ms` is the median paired control minus candidate time.
