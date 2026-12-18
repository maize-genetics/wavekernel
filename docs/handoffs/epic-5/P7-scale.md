# Epic 5 P7 · CPU feasibility through 1 Mb

**18 December 2026 · All three synthetic development stages passed.** On
the 24 GiB Apple M5, the largest substitution case (1,000,000 bases per
sequence, 50,000 substitutions) scored in **2.365 s** at **19.53 MiB** peak
RSS. A separate process returned a checked path in **2.690 s** at
**28.36 MiB**. Both costs were 50,000. The full ASCII CIGAR was 220,140 bytes.

Keep **100 kb** as the delivery target. The tested 1 Mb cases are feasible
on this machine, not a universal maximum or a latency guarantee. No case
hit a stop condition. We stopped at the [planned matrix](wavekernel-100kb-handoff.md#p7):
lengths above 1 Mb, more than 5% substitutions at these lengths, and real
maize above the P6 range are untested. No additional loci were consumed.

Replay all three stages in order, from the repository root (Python 3.9+,
standard library, no native build, Metal, network or external sequences):

```sh
python3 -B tools/wk_long_scale.py replay docs/handoffs/epic-5/P7-250kb.jsonl docs/handoffs/epic-5/P7-500kb.jsonl docs/handoffs/epic-5/P7-1000kb.jsonl
```

## Single-pair measurements

One cold call per cell and output, **not medians**. Each score and each
owned path ran in its own process with one inline worker. The query and
candidate have the stated length except for the clean gap, where the
candidate is 5,000 bases shorter. Opposing means a 5 kb deletion and a
separate 5 kb insertion. RSS is the whole child high-water mark in MiB.
Output bytes are serialized `[[id,cost]]` / ASCII extended CIGAR, not heap
size. Every path consumed both inputs and reproduced the score.

| Query / candidate kb | Changes | Cost | Score ms | Score MiB | Path ms | Path MiB | Output bytes |
|---|---|---:|---:|---:|---:|---:|---:|
| 250 / 250 | Identical | 0 | 0.067 | 2.84 | 0.346 | 5.22 | 7 / 7 |
| 250 / 250 | 0.1% | 250 | 0.142 | 2.88 | 0.428 | 6.19 | 9 / 1,572 |
| 250 / 250 | 1% | 2,500 | 8.786 | 3.31 | 8.463 | 7.20 | 10 / 13,091 |
| 250 / 245 | Clean gap | 5,001 | 22.203 | 4.03 | 18.199 | 7.61 | 10 / 18 |
| 250 / 250 | Opposing | 10,002 | 91.885 | 5.47 | 82.546 | 9.00 | 11 / 29 |
| 250 / 250 | 5% | 12,500 | 146.115 | 5.53 | 170.503 | 10.70 | 11 / 55,170 |
| 500 / 500 | Identical | 0 | 0.103 | 3.80 | 0.595 | 8.14 | 7 / 7 |
| 500 / 500 | 0.1% | 500 | 0.430 | 3.88 | 0.998 | 10.34 | 9 / 3,117 |
| 500 / 500 | 1% | 5,000 | 33.719 | 5.00 | 35.227 | 9.86 | 10 / 26,113 |
| 500 / 495 | Clean gap | 5,001 | 22.512 | 4.98 | 18.485 | 10.02 | 10 / 19 |
| 500 / 500 | Opposing | 10,002 | 91.855 | 6.42 | 83.647 | 11.39 | 11 / 31 |
| 500 / 500 | 5% | 25,000 | 586.815 | 10.00 | 669.462 | 15.42 | 11 / 110,028 |
| 1,000 / 1,000 | Identical | 0 | 0.189 | 5.73 | 1.167 | 13.92 | 7 / 8 |
| 1,000 / 1,000 | 0.1% | 1,000 | 1.566 | 5.88 | 2.359 | 14.98 | 10 / 6,293 |
| 1,000 / 1,000 | 1% | 10,000 | 141.541 | 8.36 | 149.936 | 15.88 | 11 / 52,374 |
| 1,000 / 995 | Clean gap | 5,001 | 22.557 | 6.91 | 18.925 | 14.83 | 10 / 19 |
| 1,000 / 1,000 | Opposing | 10,002 | 92.607 | 8.36 | 96.258 | 16.13 | 11 / 31 |
| 1,000 / 1,000 | 5% | 50,000 | 2,364.781 | 19.53 | 2,689.909 | 28.36 | 11 / 220,140 |

**The workload matters as much as the length.** From 250 kb to 1 Mb the
clean-gap score stayed near 22 ms and the opposing-gap score near 92 ms.
The number of substitutions at 5% quadrupled, and score time grew about
16-fold. At 1 Mb the identical pair took 0.189 ms to score but 1.097 ms
through construction and serialization. For the 5% pair the corresponding
times were 2,364.781 and 2,365.373 ms. One easy pair is a poor way to set
a caller's timeout.

## Independent pairs, score only

At 1% substitutions, varied batch size at fixed worker counts and worker
count on identical batches. Entries are **1 / 4 / 10** configured workers.
First call and one repeat in each fresh process; pairs/s uses the repeat.
Eight pairs cannot occupy ten workers simultaneously. These observations
do not qualify as a paired performance comparison.

| kb | Pairs | Cold ms | Repeat ms | Repeat pairs/s | Peak MiB |
|---:|---:|---|---|---|---|
| 250 | 8 | 63.94 / 18.88 / 14.71 | 63.69 / 18.11 / 14.32 | 125.6 / 441.8 / 558.5 | 6.84 / 10.09 / 15.48 |
| 250 | 32 | 269.94 / 72.96 / 50.07 | 254.92 / 71.76 / 48.67 | 125.5 / 445.9 / 657.6 | 18.89 / 22.14 / 28.61 |
| 500 | 8 | 272.16 / 78.32 / 54.87 | 272.18 / 76.90 / 54.52 | 29.4 / 104.0 / 146.7 | 11.83 / 18.75 / 30.22 |
| 500 | 32 | 1,101.74 / 308.61 / 218.81 | 1,091.30 / 311.72 / 219.15 | 29.3 / 102.7 / 146.0 | 35.19 / 42.19 / 55.89 |
| 1,000 | 8 | 1,152.25 / 324.78 / 242.71 | 1,154.01 / 324.28 / 246.30 | 6.9 / 24.7 / 32.5 | 21.98 / 36.05 / 64.03 |
| 1,000 | 32 | 4,628.70 / 1,319.94 / 1,116.35 | 4,623.28 / 1,343.13 / 1,100.63 | 6.9 / 23.8 / 29.1 | 68.69 / 82.81 / 110.83 |

The largest batch repeat with ten workers processed 64 million input bases
at 58.15 million bases/s. Its 1,100.63 ms score time became 1,123.68 ms
through serialization. Its process had the highest RSS in the study.
No full-path batch or high-divergence batch was attempted.

## Method, checks and limits

- Clean `main` at `a233c900e4d4e49b2c98255fa7d2f532346e0568`, compared
  with `c3a04c5`. Used the existing P1 scorer and P2 checked path. macOS
  26.6.2 arm64, AC, low power mode off, Rust 1.96.1 release, WFA2 2.3.5,
  `wfa2` only. Same binary, source patch and lock hashes in all three
  headers. No operator rest attestation, warmup series or A/B rounds.
  No changes to defaults, public APIs, dependencies or prior reservations.
- The [driver](../../../tools/wk_long_scale.py) generates the query from
  SHAKE-256 of ASCII `wk-p7:{2026121807 + length + id}` (decimal sum),
  mapping each byte modulo four to A/C/G/T. It reuses ID 0's background
  across cases, deletes at one quarter and inserts fresh bases at three
  quarters in original coordinates. Substitutions use the P2 SplitMix
  stream and a sparse shuffle without replacement. The 1% panels are
  nested prefixes starting at ID 0. Planting gives an upper bound, not
  the oracle. Distinct inputs: 37 per length, 111 total.
- [Worker](../../../examples/wk_long/scale.rs), [dispatch and score
  checks](../../../examples/wk_long.rs), [path export](../../../examples/wk_long/paths.rs).
  Each child reads a fixed-size input stream. `generate` in the shared P1
  record measures reading into memory here, not Python synthesis. The
  driver verifies the worker's ordered TSV digest against regenerated
  inputs. API clocks cover `CpuScorer::score` or `CpuAligner::align`,
  including required checks. Pipeline adds `Pair` and (score only) `Batch`
  construction and formatting in memory. Setup, input, hashing, file I/O
  and external validation are outside. Replay reports setup, pipeline,
  pairs/s and total bases/s. Different outputs and single observations
  do not establish a speedup even where a path time is lower.
- 54 isolated measurement children, **738 timed pair scores** including
  repeats, **18 checked paths**. Each single score had an additional
  untimed inline recheck. All batch IDs and scores matched inline in
  order. Python independently replayed every raw CIGAR against both
  regenerated sequences, both endpoints and affine cost; all matched
  the separate score process. Three identical inputs required the P2
  missing-metadata rescore inside `align`. Zero bypasses, restarts,
  validation failures, timeouts or RSS overruns. No Metal buffers.
- Preflight per child: 32 MiB runtime, actual input bytes, 1 KiB/pair for
  results, one allowance per worker of `16 MiB + 8n + 512B` bytes for
  retained pools, padded copies and score storage (`n` longer length,
  `B` planted cost bound). Path workers add two such allowances and `128n`
  bytes for traceback, owned runs and export copies. These are planning
  estimates, not allocator bounds. Largest estimates by stage: 238.57,
  285.11 and 378.19 MiB. Python and temporary input files are outside
  the child RSS measurement.
- On this Mac, require normal memory pressure before each launch. A **60 s**
  watchdog covers the entire isolated process, including the inline recheck
  or both batch calls. `wait4` peak RSS must be at most **1 GiB** before
  advancing; this is a post-exit check, not an OS allocation cap. Longest
  child by stage: 0.545 / 2.232 / 9.327 s. Any failed check halts the
  launch. Inspect `progress.jsonl` and per-child logs under `runs/`;
  a terminated case has no accepted cost. No later stage without a
  replayed, complete preceding stage.

## Reproduction

Each launch used a new ignored directory. Review the replay at each size
before advancing. The recorded directories used `stamp=20261218-01`;
use a fresh stamp to rerun. The original `--previous` arguments pointed
to the byte-identical compact exports [250 kb](P7-250kb.jsonl) and
[500 kb](P7-500kb.jsonl). The [1 Mb export](P7-1000kb.jsonl) completes the
digest chain.

```sh
set -eu
export CMAKE="$PWD/target/wk03-tools/cmake/data/bin/cmake"  # omit if on PATH
stamp=$(date +%Y%m%d-%H%M%S)
a="runs/long-p7-250-$stamp"
b="runs/long-p7-500-$stamp"
c="runs/long-p7-1000-$stamp"
python3 -B tools/wk_long_scale.py smoke --length 250000 --out "$a"
python3 -B tools/wk_long_scale.py replay "$a"
python3 -B tools/wk_long_scale.py smoke --length 500000 --previous "$a" --out "$b"
python3 -B tools/wk_long_scale.py replay "$b"
python3 -B tools/wk_long_scale.py smoke --length 1000000 --previous "$b" --out "$c"
python3 -B tools/wk_long_scale.py replay "$a" "$b" "$c"
```

Directory replay also verifies the binary, lock, patch, empty error logs
and raw outputs. Export one directory at a time with `replay "$a" --save
NEW.jsonl`. Compact replay checks seals, stage links when supplied in
order, schedules, inputs, budgets, clocks, ordered results, endpoints and
output sizes. It cannot revalidate operations without raw CIGARs.
All three raw and compact summaries matched exactly.

```sh
python3 -B tools/wk_long_scale.py replay runs/long-p7-250-20261218-01 runs/long-p7-500-20261218-01 runs/long-p7-1000-20261218-01
python3 -B tools/test_wk_long_scale.py
python3 -B tools/test_wk_long.py
python3 -B tools/test_wk_paths.py
cargo test --locked -q
cargo test --locked --release --features wfa2 --lib --test reference --example wk_long -q
cargo clippy --locked --release --features wfa2 --example wk_long -- -D warnings
cargo fmt --all -- --check
git diff --check
```

[P7 tests](../../../tools/test_wk_long_scale.py): 19 passed, including
damaged evidence, truncated operations and refused launches. P1/P2 Python:
11/9 passed. Rust default: 67 passed, 2 ignored. WFA2: 75 passed, 10
ignored. Formatting passed after correcting one line wrap. No new GPU,
external-data or rested runs.

## Epic 5 handoff

| Phase | Evidence and status | Next decision |
|---|---|---|
| [P1](P1-cpu-baseline.md) | 50/50 synthetic costs matched | Retain inline WFA2 as control. |
| [P2](P2-checked-paths.md) | Synthetic paths and metadata regression passed | Request a path only when needed. |
| [P3](P3-confirmation.md) | Cap 640 confirmed on selected and mixed synthetic panels | Keep experimental; no general maize win. |
| [P4](P4-confirmation.md) | Screen confirmed on synthetic mixed and 64-query panels; regressed on clean gap | Avoid blanket screening. |
| [P5](P5-metal.md) | Synthetic parity; no qualifying Metal advantage | Keep CPU routing. |
| [P6](P6-maize.md) | 28 development loci; [24-locus comparison](P6-comparison.md) inconclusive | Preserve fresh evaluation loci until a candidate merits confirmation. |
| P7 | Synthetic feasibility through 1 Mb, including separate checked paths | Keep 100 kb target; budget longer requests by workload. |

**What can be scored?** All 50 synthetic 100 kb pilot pairs and 16 strict
development maize pairs passed. P1 score medians ranged from 0.009 to
98.088 ms at 3.08–5.70 MiB. P6's strict panel had a 0.0605 ms median but
one pair took 1.633 s; combined score/path processes peaked at 27.97 MiB.

**What does a path require?** `CpuAligner::align` runs BiWFA, owns and
replays the operations, and checks missing score metadata with a separate
score call. A caller need not also run the independent study control.

**When did an optimization win?** P3 and P4 won on the specific synthetic
panels above. Neither cleared the shared threshold on the P6 development
comparison. P7 measured resource feasibility only. Keep plain WFA2 for
general long-pair scoring.
