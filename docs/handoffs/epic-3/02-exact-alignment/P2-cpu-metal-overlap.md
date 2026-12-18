# P2 · CPU/Metal overlap

**Keep explicit backends.** Length-based overlap did not clear the paired
threshold on either batch with two owners. The most promising repeat was
WK28's **static** split on 2 kb/5%. Next, run the WK21 controls and two
rested launches on one release binary before considering that split.
Retain the synthetic gap case to check dispatch variability. No independent
confirmation or production recommendation from this development pilot.

## M5 pilot · 17 December 2026

Unrested, battery power, low power mode off, 24 GiB, macOS 26.6.2, Rust
1.96.1, WFA2 2.3.5, wgpu 31.0.1. All 840 timed calls and 168 warmups
passed parity. Peak process RSS 198,885,376 bytes. Cold setup: inline
0.100 ms, pool 0.252 ms, Metal 22.789 ms. The runner also constructed
an unused four-worker pool (0.042 ms); no P2 arm scored with it.

**Length partition.** Median outer times, paired ratios and wins:

- Mixed maize: 331.42 → 309.70 ms, modeled 1.043× vs measured 1.069×.
  Seven wins against sequential but just three against the 306.76 ms pool.
  118 direct, 1,930 submitted, 1,908 completed, 22 recovered. Median
  overlap was 13.88 ms; the two finishes were 295.28 ms apart. The CPU
  phase also varied (317.11 → 308.60 ms), so the full 21.16 ms paired
  savings cannot be attributed solely to concurrent dispatch.
- Synthetic gaps: 36.59 → 20.90 ms, modeled 1.720× vs measured 1.710×.
  All 7,680 submissions completed. Median overlap 15.53 ms, drain 5.45 ms,
  exposed thread time 0.041 ms. Eight wins against pool but only seven
  against sequential, with two losses. Concurrent p95 was 45.59 ms vs
  pool 43.04 ms. Dispatch took 45.49 and 38.13 ms on the two losses
  (trials 5 and 7), versus 20.81 ms median. Keep both outliers.
- Other ten cells: no direct jobs, so no scoped submission or overlap.

**Static partition.** The 2 kb/5% repeat took 22.31 → 12.63 ms
(1.823× modeled, 1.748× measured; p95 14.10 ms concurrent). All 4,096
submissions completed. Ten wins each against sequential, inline, pool
(24.72 ms) and Metal-first (20.32 ms). Synthetic gaps also scored ten
against each, 45.75 → 27.49 ms, with 3,840 completions and 256 recoveries.
Neither result transfers to the other workloads:

- At 1% and 13%, concurrent beat sequential in 9 and 8 trials, but pool
  in 0 and 5. At 13% only 895 submissions completed; 3,201 needed recovery.
- WK24 150 bp and 1 kb: concurrent 0.335 and 5.064 ms vs pool 0.295 and
  4.718 ms. Mixed maize: 363.35 ms concurrent, zero wins over pool.
- No other static cell cleared the pool comparison. On the small
  256-pair control even the paired sequential comparison regressed
  (1.319× modeled, 0.921× measured, seven losses). Singleton had no GPU work.

Local prefix `runs/p2-42f4148-dev-20261217`; see `-report/timing.tsv` and
`-report/splits.tsv` for every workload and `-report/SHA256SUMS` for raw
JSONL, log and build-time patch. Release binary SHA-256
`55d803a8dd30c9c6c542ac375c7131cca28c0255fb10a34573bd7eb783c3750e`;
JSONL `44b5f15bd9b89f36e16290bf8538759745cc86233765e295bdb1610db3ae0866`.

## Development protocol

One diagnostic launch on M5, `42f4148` plus local changes. Keep the
[P1](P1-work-order.md) input order. No routing change to the library.
Use the ten [WK28](../WK28.md) inputs in order (including both WK24
development lengths), one synthetic distribution shift, then the locked
mixed chr1–4 panel. One vote per batch; no pooled decision across workloads.
No enriched, evaluation or confirmation inputs. No tuning from timings.
Keep 8,192 pairs / 40 Mi bases per call and 1 GiB process peak RSS.

Before launch, replay of P1 plain mixed input order gives a median modeled
1.046× at ten workers (3/10 above 1.05) and 1.032× at four (0/10).
WK28 static 2 kb 1%, 5%, 13% give 1.420×, 1.827×, 1.296× respectively,
subtracting the sum of per-call opportunities from each four-call stream.
The original WK28 inputs have no length bypasses. For `synthetic_gaps`,
start with WK28's 5% batch, replace candidate 0 and every sixteenth
thereafter with its query plus a 448-base insertion at position 1,000.
This gives 512 direct jobs of exact cost 449 and 7,680 unchanged pairs.
It is a synthetic test of balance, not a production frequency estimate.

Use one batch per observation throughout P2, not WK28's four-call stream.
Each method gets two warmups then ten paired trials, rotating every two
trials and reversing odd trials. Keep outliers. Compare:

- Inline WFA2, ten-worker WFA2 and Metal-first with ten-worker recovery.
- Static sequential and concurrent: CPU owns the first ceil(N/2) positions.
- Length sequential (`length_bypass`) and concurrent (`length_concurrent`):
  CPU owns absolute differences ≥288. Both use the adaptive scheduler.

Two-bit Metal S=288. The same ten-worker pool handles initial work and
recovery in all split arms. Only spawn when both owners have work. One
scoped submission; join before recovery or failure. Check submitted indices,
raw statuses and ordered exact scores against inline WFA2 outside timing.
Include grouping, copying, dispatch through readback, thread overhead,
recovery and restoration. Host intervals are not GPU occupancy.

For each sequential observation model elapsed `T − min(C,G)` using
initial CPU and dispatch only. Compare to the concurrent observation in
the same trial. Count strict ratios above 1.05 and below 1/1.05. No
concurrency claim without both owners, real completions and a win against
the matched sequential route. No GPU recommendation without also beating
both CPU controls in ≥8/10 pairs in each of two eligible independent rounds
with [WK21](../WK21.md) controls. This pilot cannot qualify.

## Reproduction

Use a fresh prefix with the [WFA2 prerequisites](../../epic-1/WK03.md) and the
[locked inputs](../../../../testdata/golden/maize-gaps/protocol.md). Run the
pilot alone, after tests/builds finish. Never attest rest for this pilot.

```sh
set -eC
mkdir -p runs
prefix=runs/new-p2-dev
python3 -B tools/check_maize_gaps.py --with-data
python3 -B tools/test_wk_overlap.py
cargo test --locked
cargo build --locked --release --all-features
cargo test --locked --release --all-features --lib --test parity -- --test-threads=1
exe="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/wavekernel"
git diff HEAD -- src tests > "$prefix.patch"
WK_BENCH_HOST=m5-local WK_RESTED=0 /usr/bin/time -l "$exe" bench --overlap --parity-verified > "$prefix.jsonl" 2> "$prefix.log"
python3 -B tools/wk_overlap.py "$prefix" --out "$prefix-report"
shasum -a 256 -c "$prefix-report/SHA256SUMS"
```

The last two commands need only Python, the tracked manifests and archives,
and the three prefix files. `timing.tsv` reports the outer median, nearest-rank
p95 (maximum of ten), median pairs/s, counts per call, shared launch RSS and
median phase times. `exposed_thread_ms` is the scoped wall time outside the
union of the two initial host intervals, including any gap; it does not
estimate costs hidden under active work. `drain_ms` is the separation of the
two finishes. Recovery excludes scattering, which is part of restoration.
`splits.tsv` takes medians of paired savings and ratios, not differences or
ratios of medians. `two_owners=False` records a no-spawn control; any timing
difference there is noise, not evidence for overlap. All wins are diagnostic.
