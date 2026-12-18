# Long maize windows: exact WFA prescreen

**Keep the explicit CPU option.** On this M5, if a job already uses
bounded Metal, bypass known misses by length. Do not add this 21-mer
screen to the default path. It predicted costly pairs, but saved less
time than it spent finding them. No GPU arm beat all CPU controls in
any held-out cell. This is a result for one implementation and workload,
not a limit on WFA or on parallel or pre-indexed seeding.

[Frozen protocol](../../../../testdata/golden/maize-gaps/protocol.md) ·
[Panel counts](../../../../testdata/golden/maize-gaps/panel/summary.json) ·
[All 162 cell/arm/round measurements](../../prescreen/metrics.tsv) ·
[Raw stream checksums](../../prescreen/SHA256SUMS)

## What changed the outcome

Two independent rested launches on AC, medians in ms per batch, A / B.
The mixed sample is the primary unenriched comparison. Never combine its
timings or error rates with the deliberately enriched strata.

- **2,048 mixed pairs:** ten-worker WFA2 332.7 / 349.0, two-bit Metal
  including CPU recovery 606.8 / 630.5, length bypass 350.6 / 367.9,
  unmasked chaining 445.2 / 471.4, masked chaining 498.0 / 523.1.
  Length bypass beat Metal-first by >5% in 10/10 trials per launch
  (median paired speedups 1.73× / 1.72×). It did not beat the CPU pool.
  This comparison changes the number of workers on those hard pairs too:
  bypass uses ten scheduled CPU workers, recovery only four.
- Full Metal missed 156. Length alone bypassed 128 without diverting
  any completable pair. Both chain rules avoided 15 more misses, leaving
  13 recoveries. Unmasked diverted 12 GPU-completable pairs, masked 18.
  Masked screening and grouping took 155.3 / 160.5 ms vs unmasked
  99.3 / 102.0. Masked lost to length in 10/10 trials in both launches,
  and to unmasked in 9/10 and 10/10. Masked p95 was 510.5 / 542.4 ms
  (4,112 / 3,915 pairs/s median), vs pool 366.3 / 364.1 ms
  (6,156 / 5,869 pairs/s). With ten observations p95 is the maximum.
- **4–6 kb net differences:** all 64 pairs necessarily exceeded 288.
  Length took 169.0 / 175.7 vs Metal-first 319.1 / 323.3 and pool
  166.5 / 173.3. K-mers were not computed in either routing arm for
  this cell. All four bins starting at 288 had zero GPU completions;
  their bypass gains are CPU routing, not GPU wins.
- **49 nearly balanced complex windows:** 46 missed Metal despite
  absolute length differences ≤100. Masked chaining found 36 of those,
  diverting none of the three completable pairs. Unmasked found as many.
  Masked took 29.8 / 30.5 vs length 21.1 / 24.3 and pool 18.1 / 18.5.
  Neither repeat-rich nor ordinary controls justified the extra scan.

## Does a 5 kb insertion become one operation?

Under the current global affine scoring rule a pure 5,000-base gap costs
5,001. The **certified** path avoids alignment only when a prefix and
nonoverlapping suffix prove that one gap attains the length lower bound.
It succeeded on 45 mixed, one repeat and two ordinary pairs; none of
the 320 targeted insertion windows passed. It did not consistently speed
up the CPU pool. A structural label does not mean identical flanks.

The separate **forced-gap diagnostic** borrowed unique forward seeds
and monotone chaining from [the Tripsacum branch](https://github.com/maize-genetics/ropebwt3-phg/blob/d6840cc008d79293450a611c8dc7365e362cb73e/regsnp.c#L280-L346).
Its cost exceeded the global optimum on 17 of 54 proposals in the
4–6 kb cell (maximum excess 20), 26 of 34 complex proposals (maximum
8,065), and 95 of 171 mixed proposals (maximum 3,829).
Across the held-out panel it proposed 495 gaps and overestimated 224.
Both launches gave identical proposals. These are score comparisons,
not breakpoint errors. A symbolic variant in that branch is an output
convention; it does not prove the optimal path went through two anchors.
Do not interpret diagnostic time as a speedup: non-proposals were not
rescored in that diagnostic. No estimated score entered exact results.

## Evidence and limits

- Two byte-identical preparations of pinned B73 v5 vs B97, Ki11,
  CML247 and Oh43. 2,560 new development pairs (chr1–4) and 2,545
  evaluation pairs (chr5–6), including 64 in each insertion bin with
  both directions represented. The complex evaluation stratum fell short
  by 15; no padding. The extraction favors collinear, anchorable loci.
  There is no claim of independent SV truth or deployment frequency.
  No WK29 confirmation scoring.
- Base `e7c9b09` plus this experiment. M5 24 GiB, macOS 26.6.2,
  Rust 1.96.1, wgpu 31.0.1, WFA2 2.3.5. Release SHA-256
  `7effce17d711f7826f7750160a6b11e2bbc4b3142964edf8428b8b3a0790c274`.
  Development pilot on battery, not eligible. The first three WK21
  controls (`control-a/b/c`) changed from battery to AC before C. Retained
  but ineligible; the replacement AC-only trio (`ac-a/b/c`) passed the
  stability rule both initially and after load: Metal on both 5% controls,
  CPU pool on identical inputs. Both evaluations (`eval-a/b`) on AC.
- All 1,620 timed evaluation calls, plus both warmups per arm per cell
  per launch, matched ordered WFA2 and every submitted raw capacity
  classification. The outer timer includes scanning, copying, scoring,
  transfers, synchronization, recovery and restoration. CPU truth,
  verification, file parsing, reporting and cold setup are outside.
  `/usr/bin/time -l` peak RSS 110,460,928 / 110,313,472 bytes.
  `post_cell_rss_kib` is a process snapshot after the entire cell,
  repeated across arms; not peak or attributable to an individual arm.
  `misses_avoided` and `diverted` are relative to submitting all pairs
  at S=288, including CPU-only arms. IDs restart per cell.

## Replay without GPU or assemblies

```sh
python3 -B tools/check_maize_gaps.py
python3 -B tools/test_wk_adaptive.py
p=docs/handoffs/prescreen
python3 -B tools/wk_prescreen.py --diagnostic "$p/dev.jsonl.gz"
python3 -B tools/wk_prescreen.py "$p"/eval-{a,b}.jsonl.gz --stability "$p"/ac-{a,b,c}.jsonl.gz
```

Add `--metrics` to reproduce the TSV or `--detail` for paired ratios,
coverage, phase times, losses and diagnostic errors. Replay checks input
and oracle hashes, counts, order, timing records, certificate costs,
diagnostic bounds and control eligibility, not the original device buffers.

## Rerun on Metal

Regenerate the [external inputs](../../../../testdata/golden/maize-gaps/protocol.md)
and install the [WK03 build prerequisites](../../epic-1/WK03.md). Use distinct new
output paths. Before each control or evaluation launch follow the
[five-minute rest and power protocol](../WK21.md); set `WK_RESTED=1`
only after actually resting. No concurrent jobs or build between runs.

```sh
set -eC
export WK_BENCH_HOST=m5-local
cargo build --locked --release --all-features
cargo test --locked --release --all-features --test reference --test parity -- --test-threads=1
exe="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/wavekernel"
"$exe" bench --prescreen --parity-verified > runs/new-dev.jsonl
```

Run once per rested launch with `round=a`, `b`, then `c`:

```sh
WK_RESTED=1 "$exe" bench --metal-variance --parity-verified > "runs/new-ac-$round.jsonl"
```

Then once per rested evaluation with `round=a`, then `b`:

```sh
WK_RESTED=1 /usr/bin/time -l "$exe" bench --prescreen --evaluation --parity-verified > "runs/new-eval-$round.jsonl"
```

Replay with `python3 -B tools/wk_prescreen.py runs/new-eval-{a,b}.jsonl --stability runs/new-ac-{a,b,c}.jsonl`.
These loci have now been evaluated. Retuning requires fresh independent loci.
