# Epic 5 P5 · Metal at 100 kb

**Synthetic development, 18 December 2026. Keep CPU scoring.** Both existing
shaders produced correct results on the M5. Ordinary two-bit Metal beat one
inline worker at 128 cost-288 pairs but lost to ten workers at every tested
batch size. Tiled Metal completed all 64 selected long gaps, but beat the
matched capped CPU control by more than 5% in only **6/10** trials. Neither
result supports a routing or default change. No maize loci, confirmation
backgrounds, paths or ranking workloads were used.

Offline replay from the repository root, Python 3.9+, no Metal or external data:

```sh
python3 -B tools/wk_long_metal.py replay docs/handoffs/epic-5/P5-ordinary.jsonl
python3 -B tools/wk_long_tiled.py replay docs/handoffs/epic-5/P5-tiled.jsonl
```

## A · Ordinary total-cost shader

[Worker](../../../src/cpu/diagnostic/metal.rs) · [Launcher](../../../tools/wk_long_metal.py) ·
[Evidence](P5-ordinary.jsonl) · [Replay tests](../../../tools/test_wk_long_metal.py)

Median / nearest-rank p95 milliseconds through ordered exact score return.
WFA2 is the intact CPU control; reduce is exact reduction plus residual WFA2.
The worker count also applies to CPU bypass and recovery in both Metal arms.
Each row is a separate process. The single and cost-288 batches are nested
prefixes; the inline and ten-worker 128 use identical inputs.

| Workload | Workers | WFA2 | Reduce | Byte | Two-bit | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|
| One, cost 288 | 1 | 0.102 / 0.125 | 0.102 / 0.125 | 9.548 / 20.645 | 2.038 / 3.692 | 24.39 |
| 17 mixed edges | 1 | 0.711 / 0.715 | 0.616 / 0.629 | 9.732 / 10.100 | 2.517 / 3.204 | 32.98 |
| 8, cost 288 | 10 | 0.345 / 0.400 | 0.342 / 0.406 | 9.332 / 10.237 | 2.025 / 2.887 | 32.17 |
| 32, cost 288 | 10 | 0.765 / 0.789 | 0.767 / 0.833 | 9.559 / 10.013 | 2.422 / 3.685 | 49.86 |
| 64, cost 288 | 10 | 1.423 / 1.875 | 1.517 / 1.977 | 10.733 / 11.740 | 3.416 / 4.247 | 72.95 |
| 128, cost 288 | 10 | 2.850 / 3.835 | 3.062 / 3.990 | 21.215 / 23.400 | 6.810 / 7.924 | 115.67 |
| 128, cost 288 | 1 | 11.362 / 12.221 | 11.451 / 12.308 | 21.037 / 22.649 | 6.622 / 7.454 | 111.17 |
| 128, cost 100 | 10 | 0.586 / 0.700 | 0.590 / 0.778 | 18.920 / 21.001 | 3.975 / 4.336 | 115.59 |

- At 128 cost-288 pairs, two-bit won 10/10 against both inline controls
  (median paired ratio 1.771× vs WFA2, 4.98 ms saved). Against ten-worker
  WFA2 it lost 10/10, ratio 0.415×, **4.02 ms slower**. Throughput was
  18,796 vs 44,917 pairs/s, or 3.76 vs 8.98 billion input bases/s.
  Both layouts lost 10/10 against both controls on every ten-worker row.
- There were **273 distinct input pairs**, 26,312 ordered arm results with
  warmups and diagnostics, zero disagreements with inline WFA2. Of 13,156
  assignments to the two Metal arms, 13,052 completed on device, 52 bypassed
  and 52 recovered. The all-eligible batches had no misses. These totals
  weight repeated timings, not a predicted completion rate on maize.
- The empty batch submitted nothing. In the mixed batch **13/17** finished
  on device, including both orientations of a 287-base gap (cost 288).
  Two 288-base gaps bypassed: positive `d >= S` implies `d + 1 > S`.
  The first and last pairs, cost 289 at equal lengths, returned `OverLimit`
  and restarted intact WFA2. Median recovery was 0.204 / 0.205 ms
  (byte / two-bit). Raw records preserve global index, caller ID and
  completed cost or null for `OverLimit`. The other checks include cost
  0, 1 and 287, last-base edits, offsets 65,535 and 65,536, short and empty
  sequences, mixed lengths, misaligned packed starts and odd tails.
- The M5 advertised 32,768 bytes of workgroup storage; wgpu granted
  **16,384**. The existing 64-lane, one-pair shader used 16,256 bytes for
  `S = 288`. No global scratch. A separate host trace at 128 cost-288 pairs
  showed 5.81 ms waiting out of 6.48 ms in two-bit GPU scoring; packing and
  staging took 0.526 and 0.118 ms. Byte waited 19.79 of 20.76 ms. These
  waits include queue and synchronization, not just kernel execution.
  Two-bit cut base copies from 25.6 to 6.4 MB. The remaining wait alone
  exceeded the ten-worker median. Raising `S` would not help these completed
  pairs; seven raw rows at 1,024 would already need 57,428 bytes.

## B · Long gaps, not a larger ordinary limit

[P3](P3-confirmation.md) established a strong score-only CPU control for
long gaps. The [earlier tiled study](../epic-4/P2-metal-scaling.md) showed
workload-sensitive gains at 64 shorter jobs. Test one selected 64-pair
workload here. Do not combine this result with A: the tiled kernel caps
**excess** `C − d` at 640, not total cost `C` at 288.

[Worker](../../../src/gpu/excess/chunks/long.rs) · [Launcher](../../../tools/wk_long_tiled.py) ·
[Evidence](P5-tiled.jsonl) · [Replay tests](../../../tools/test_wk_long_tiled.py)

64 distinct synthetic 100,000 / 93,000 pairs, alternating orientations.
Each has a centered 7,000-base gap and 93 spaced substitutions, checked
cost 7,094. Ten workers, one synchronous Metal dispatch, no bypasses or
exhaustions. All 3,072 ordered results including warmups matched WFA2.
No claim about a caller's unselected mixed batch.

| Arm | Median / p95 ms | Pairs/s | Million bases/s | Paired CPU / tiled | ms saved | Tiled W/L |
|---|---:|---:|---:|---:|---:|---:|
| Intact WFA2 | 526.32 / 556.44 | 121.6 | 23.47 | 19.238× | 504.55 | 10/0 |
| Exact reduction | 64.88 / 69.21 | 986.5 | 190.39 | 2.413× | 37.79 | 10/0 |
| CPU cap640 | 28.57 / 33.13 | 2,239.8 | 432.28 | 1.067× | 1.82 | 6/1 |
| Tiled Metal | 27.36 / 42.59 | 2,339.1 | 451.44 | — | — | — |

**Inconclusive against cap640.** Tiled trials ranged from 16.34 to 42.59 ms;
three comparisons were inside the 5% band. The p95 was worse than cap640.
The median paired savings are not the difference of marginal medians.
There were no exhausted CPU searches for a P4 screen to avoid here.
The release CPU control runs the P3 bounded sweep on this pre-admitted
panel, with intact WFA2 on exhaustion. No automatic scheduler was tested.

**Parity and limits.** A private [long band](../../../src/gpu/excess/chunks.rs)
requires longer length 14,001–100,000 and `d` 6,001–10,000. The original
14 kb rule and both WGSL shaders are unchanged. Before device execution the
[host tile model](../../../src/cpu/excess/tiled.rs) compared active I/D/M
states across tile carries with the scalar sweep on all 74 distinct inputs:
66,385,406 cells, 262,492 tiles. The shader was checked at its output, not by
reading internal device rows. At 25/50/100 kb with `d = 7,000` and excess 94,
the model visited the same 690,383 cells and 2,726 tiles per pair.

- Ten diagnostics included `d` 6,001 and 10,000, both orientations,
  excess 639/640/641 and a 99,999-base input. Only the two 641 cases
  exhausted. Reuse stress used those fixtures with distinct caller IDs,
  not new backgrounds. Sizes 63/64/65/129 needed 1/1/2/3 dispatches;
  first and last jobs exhausted in each, including positions 0 and 128.
  A final single job reused the buffers successfully. Across 332 diagnostic
  positions: 322 GPU completions, 10 intact WFA2 recoveries, zero bypasses
  or validation failures. Recovery for the two misses per affected call
  took 56.94–64.52 ms. `Exhausted` is status 3; ordinary status 2, malformed
  records, missing or wrong IDs, inconsistent misses and device errors abort.
- Granted: 256 invocations and X width, 65,535 groups per dimension,
  256 MiB buffer, 128 MiB binding, eight storage buffers per stage.
  Tiled uses 256 lanes and 2,112 workgroup bytes. Pitch 10,643 gives
  298,004 scratch bytes per job, 450 by binding alone, 256 after Epic 4's
  ceiling. P5B requires capacity for 64 and uses **64 per chunk**, one
  in flight. The host bounds packed input at 50,000 bytes per job, checks
  descriptor/result/readback and signed base/unsigned row offsets before
  packing, and waits for readback before reuse. At 64 jobs even the largest
  allowed base offset is below 12,800,000 and the scratch region has
  4,768,064 i32 slots. No new storage or synchronization scheme.
- Selected retained buffers: 19,072,256 scratch, 3,088,000 packed bases,
  1,280 descriptors, 768 results and 768 readback (bytes). Staging copies
  descriptors and bases; these figures exclude staging-belt and driver
  allocations. Process peak RSS 65.27 MiB selected, 35.14 MiB diagnostics.
  Selected CPU pool / GPU setup: 0.165 / 13.11 ms.

## Reproduction and decision boundary

Started clean on `main` at `701fcc4`, compared with `c3a04c5`. M5, 24 GiB,
macOS 26.6.2 arm64, Rust 1.96.1 release, WFA2 2.3.5. AC and low power off
at launch. **One unrested development round per comparison**, no operator
attestation. A and B above are different experiments, not qualifying repeats.
No [WK21 stability controls](../epic-3/WK21.md#protocol-for-decision-runs)
or rested confirmation. Leave [WK27](https://github.com/maize-genetics/wavekernel/issues/37)
pending. Keep the test-only paths private. Reconsider tiled scoring only
if a relevant workload justifies fresh, stable comparisons against cap640.

Two checked warmups and ten paired trials per arm. Start in table order
(CPU, reduce, byte, two-bit for A); rotate left every two measured trials
and reverse odd trials. Count `CPU / GPU > 1.05` as a win, `< 1/1.05`
as a loss. Confirmation would require ≥8/10 wins against **each** control
in **each** rested round. Timings include scoring, routing, packing, upload,
queue, wait, readback, ordered return, bypass and recovery as applicable.
Exclude generation, validated batch construction, oracle, host model,
verification and serialization. A has one separate post-timing trace per
arm. Cold A setup on the empty probe was 0.016 / 136.91 / 26.22 ms for
CPU / byte / two-bit in that order, not independent cold starts.

Inputs use SHAKE-256 of decimal seeds, mapping low two bits to A/C/G/T.
A starts at 20266218, offsets 0/1,000/2,000 for bound/edges/low; B starts
at 20270218, offsets 0/100 for edges/selected. Add the zero-based row.
The launchers specify edit positions, orientation and ID order. No cost,
case name or future status selects a backend. Each process had a 60 s
timeout and 1 GiB post-exit RSS check; longest was 11.35 s.

The [shared builder](../../../tools/wk_long_excess.py) now accepts an
explicit build command; its CPU-only default is unchanged. Each study
archives its own patch, binary and lock hashes. Raw replay checks those
files, stdout and empty error logs; compact replay checks the seal,
regenerated input hashes, target scores, ordered digests, statuses,
resources and paired schedule without executing WFA2 or Metal.

```sh
export CMAKE="$PWD/target/wk03-tools/cmake/data/bin/cmake"  # if needed
stamp=$(date +%Y%m%d-%H%M%S)
python3 -B tools/wk_long_metal.py smoke --out "runs/long100-metal-$stamp"
python3 -B tools/wk_long_metal.py replay "runs/long100-metal-$stamp"
python3 -B tools/wk_long_tiled.py smoke --out "runs/long100-tiled-$stamp"
python3 -B tools/wk_long_tiled.py replay "runs/long100-tiled-$stamp"
```

Local checked runs: `runs/long100-metal-20261218-01` and
`runs/long100-tiled-20261218-02`. Exported with `replay <run> --save <file>`
to the two JSONL files above. The first tiled launch stopped after device
diagnostics: the compactor mistook the retained-buffer record for a score
row. Fixed before the selected timing run; preserved the incomplete launch
under `runs/long100-tiled-20261218-01`. Sandboxed `gpu_score` and one
all-feature scheduling test saw no adapter. Both passed with host access.

Final checks: default Rust 67 passed, CPU-only release 75 passed,
all-feature release selection 121 passed, legacy tiled Metal edge test
passed separately. Python: 81 long-series tests including 25 new P5 tests,
plus 16 path/excess/tiled tests. Formatting, Clippy and all targets passed.

```sh
cargo test --locked
cargo test --locked --release --features wfa2 --lib --test reference --example wk_long
cargo test --locked --release --all-features --lib --test reference --test gpu_batch --test gpu_score --test parity -- --test-threads=1
cargo test --locked --release --all-features --lib tiled_metal_edges -- --ignored --nocapture
cargo check --locked --all-features --all-targets
cargo clippy --locked --release --features gpu,wfa2 --lib --tests -- -D warnings
cargo fmt --all -- --check
git diff --check
python3 -B -m unittest discover -s tools -p 'test_wk_long*.py'
python3 -B tools/test_wk_paths.py
python3 -B tools/test_wk_excess.py
python3 -B tools/test_wk_tiled.py
```
