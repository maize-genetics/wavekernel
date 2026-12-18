# P1: worker-matched length bypass

**Keep opt-in.** The matched development pilot found no material mixed-batch
gain at either worker count. Keep CPU-only WFA2 and existing defaults.
This is one unrested battery launch, not a stable regression decision.

## Development pilot

[Worker-matched timing table](../../evidence/length-matched-dev.tsv) ·
[Raw JSONL](../../evidence/length-matched-dev.jsonl.gz) ·
[Historical asymmetric comparison](01-baseline.md)

On 2,048 mixed development pairs (chr1–4), the two-bit S=288 control
completed 1,908 and recovered 140. Bypass scheduled 118 directly on CPU,
submitted 1,930, completed the same 1,908 and recovered 22. Median batch
times and paired Metal-first / bypass ratios:

- Four workers: WFA2 556.9 ms, Metal-first 585.8 ms, bypass 588.9 ms.
  Median ratio 0.990; 0/10 trials above 1.05.
- Ten workers: WFA2 327.0 ms, Metal-first 324.6 ms, bypass 328.3 ms.
  Median ratio 1.007; 1/10 trials above 1.05.

With ten workers the median dispatch fell from 14.8 to 11.6 ms, but
scoring the bypassed pairs alone took 316.9 ms. Routing moved expensive
work to an earlier CPU phase. In the separate 288–999 bp stratum, both
worker counts cleared 1.05 in 10/10 trials, with **zero** GPU submissions
under bypass. The other gap sizes, complex, repeat and ordinary cells are
reported separately in the table. No GPU advantage is established.

Historically, on **different** mixed loci (chr5–6), Metal-first with four
recovery workers took 606.8 / 630.5 ms vs 350.6 / 367.9 ms for bypass
with ten initial and four recovery workers. Do not attribute that difference
to length screening alone or compare timings across panels as paired trials.

All 630 timed calls and 126 warmups matched ordered WFA2 and submitted raw
statuses; no GPU-completable pair was bypassed. The table uses outer wall
time from partition through restoration, nearest-rank p95 (maximum of ten),
median throughput and individual stage medians in ns. `dispatch_ns` includes
packing through readback; `recovery_ns` includes gathering and scattering
inside the eligible subset. Stage medians need not sum to the wall median.
The `4` suffix denotes the four-worker pool; unsuffixed pooled arms use ten.

Base `4e74822` plus this change, Apple M5 24 GiB, macOS 26.6.2, Rust 1.96.1,
wgpu 31.0.1, WFA2 2.3.5. `/usr/bin/time -l`: process peak RSS 109,068,288
bytes. The raw header records the release binary SHA-256 and versions;
workload records contain input hashes and ordered costs. Replay without a GPU:

```sh
python3 -B tools/wk_prescreen.py --diagnostic --metrics docs/handoffs/evidence/length-matched-dev.jsonl.gz
```

## Scoring contract

`ExactScorer::score_with_length_bypass` returns ordered exact scores and
separate bypassed, submitted, GPU-completed and recovered counts. For the
current global affine rule, a nonzero length difference `d` forces at least
one gap opening and `d` gap bases. The lower bound `d + 1` exceeds inclusive
limit `S` exactly when `d > 0 && d >= S`. No length addition or truncation
is needed. Equal lengths stay eligible regardless of divergence.

The partition precedes descriptor copying and packing. Bypasses run first,
then one eligible Metal batch, then WFA2 for actual capacity misses, using
the same pool for both CPU phases. Empty owners do nothing. Only positions
are used for restoration; the public batch still rejects duplicate IDs.
Raw `GpuScorer::score`, `ExactScorer::score`, streaming, profiling and
`bench --prescreen` retain their existing contracts.

## Reproduction

Use the [locked external panel](../../../../testdata/golden/maize-gaps/protocol.md)
and [WK03 prerequisites](../../epic-1/WK03.md). From the repository root, use new paths:

```sh
set -eC
mkdir -p runs
export WK_BENCH_HOST=m5-local
python3 -B tools/check_maize_gaps.py --with-data
python3 -B tools/test_wk_adaptive.py
cargo build --locked --release --all-features
cargo test --locked --release --all-features --lib --test reference --test parity -- --test-threads=1
exe="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/wavekernel"
WK_RESTED=0 /usr/bin/time -l "$exe" bench --length-matched --parity-verified > runs/new-length-dev.jsonl
python3 -B tools/wk_prescreen.py --diagnostic --metrics runs/new-length-dev.jsonl
```

For a regression decision on chromosomes 5–6, reserve one otherwise idle
M5, one release binary and unchanged power source/settings. Before **each**
of five separate launches, leave the host awake and idle for at least five
minutes after the preceding work. Do not rebuild or run other jobs.
`WK_RESTED=1` is an operator attestation. Run this once each with `round`
set to `a`, `b`, then `c`, following [WK21](../WK21.md):

```sh
WK_RESTED=1 "$exe" bench --metal-variance --parity-verified > "runs/length-control-$round.jsonl"
```

Then once each with `round` set to `a`, then `b`, retaining peak RSS:

```sh
WK_RESTED=1 /usr/bin/time -l "$exe" bench --length-matched --evaluation --parity-verified > "runs/length-eval-$round.jsonl" 2> "runs/length-eval-$round.log"
```

```sh
python3 -B tools/wk_prescreen.py runs/length-eval-{a,b}.jsonl --stability runs/length-control-{a,b,c}.jsonl
python3 -B tools/wk_prescreen.py --metrics runs/length-eval-{a,b}.jsonl --stability runs/length-control-{a,b,c}.jsonl > runs/length-matched.tsv
```

Two warmups and ten paired trials per arm, rotating every two and reversing
odd trials. Require Metal-first / bypass > 1.05 in at least eight trials in
**each** launch at the same worker count, with passing stability controls.
A GPU advantage also requires real completions and wins against inline,
four- and ten-worker WFA2. Never treat a CPU-only bypass as a GPU win.
New policy selection needs independent confirmation loci.

## Local task map

Local plan on `4e74822`. No new issue numbers or changes to scoring defaults.

- P1: share the global affine length proof between the historical
  [prescreen](01-baseline.md) and an opt-in [exact scorer](../../../../src/fallback.rs).
  Keep raw capacity APIs intact. Use the [WK28](../WK28.md) shared-pool budget,
  sequential scheduling, [WK21](../WK21.md) controls and the frozen gaps panel.
  Check ordered WFA2 costs and actual unscreened Metal statuses at both bounds.
- P2: index reuse belongs with the query-side seed scan in
  `src/bench/adaptive/prescreen.rs`; measure real reuse before caching.
- P3: compare the [WK23](../WK23.md) sketch in `adaptive/schedule.rs` and
  the existing packed representation in `gpu/pack.rs` before adding summaries.
- P5: selective chaining would extend that scheduler after the free-decision
  diagnostics. P4: only then consider GPU operations in `gpu/score.rs`.

The last four and offline labels are separate experiments. The open
[epic](https://github.com/maize-genetics/wavekernel/issues/29),
[portability work](https://github.com/maize-genetics/wavekernel/issues/37)
and [WK29](https://github.com/maize-genetics/wavekernel/issues/39) do not
require changes here. No ranking, pruning or confirmation data.
