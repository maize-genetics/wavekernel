# P3A · Independent CPU ranking groups

**Keep fixed-bound CPU ranking as the comparator.** In one Apple M5
development pilot, parallelizing independent queries helped at batch sizes
4, 16 and 48. A single query had no parallel work. The pool remains an
opt-in experiment, not an all-score path or a new default.

## Results · 17 December 2026

Median wall time **per pass over all 48 queries**, not per call. For each
batch size the three fixed-bound times below are inline / four / ten
workers. Ratios are medians of paired ratios, not ratios of medians.

- **1**: 6.797 / 7.164 / 7.223 ms. Inline led at 7,062 groups/s.
  Ten workers lost to inline in 9/10 trials; neither pool won a trial.
- **4**: 6.932 / 3.951 / 4.487 ms. Four workers led at 12,149 groups/s,
  1.76× inline, pass p95 4.009 ms. Ten workers lost to four in 10/10.
- **16**: 7.607 / 2.429 / 2.058 ms. Ten workers led at 23,326 groups/s,
  3.69× inline, pass p95 2.140 ms. Ten workers beat four in 10/10.
- **48**: 7.627 / 2.122 / 1.578 ms. Ten workers led at 30,413 groups/s,
  4.82× inline, pass p95 2.122 ms. Ten workers beat four in 10/10.
  At ten workers, exhaustive took 5.255 ms and running took 2.272 ms.

Both pools beat their corresponding serial methods in 10/10 trials for
each multi-query batch size. Fixed beat worker-matched running and
exhaustive in 10/10 for every size. Compare within each size: the sizes
ran in sequence and even the inline control drifted.

No minimum or ordered tie errors across 34,560 timed answers (including
diagnostics) or 6,912 warmup answers. Each pass had 36 tied queries.
Fixed skipped 8 by length, attempted 220, missed 62 and recovered none.
Running skipped 20, attempted 208, missed 87 and recovered none. For the
48-query, ten-worker fixed arm, diagnostic ready latency was 0.780 ms
median / 1.453 ms p95. Broken down by candidates per query:

- 4: 0.266 / 0.994 ms, 10 tied queries, 0 of 35 attempts missed.
- 5: 0.472 / 1.341 ms, 8 tied queries, 5 of 45 missed.
- 6: 0.864 / 1.468 ms, 9 tied queries, 15 of 58 missed.
- 8: 0.881 / 1.502 ms, 9 tied queries, 42 of 82 missed.

Apple M5, 24 GiB, macOS 26.6.2, Rust 1.96.1, WFA2 2.3.5. Battery power,
low power mode off, unrested. Peak process RSS 11,075,584 bytes. Setup
0.007 / 0.166 / 0.164 ms. Local `runs/p3a-b51fc3a-dev-20261217/` contains
`report/{timing,latency}.tsv`, `host.json`, `time.log`, `source.patch`,
`raw.jsonl` and `SHA256SUMS`. Release binary SHA-256
`60b9b1fb1a14d8485aab64582ff05c2ff532a1dea5c5e80578c0566e2105c58d`;
raw `88055d76382cb224fc46d53551e68f72e78bfd107c568f4c11b29291390ea8c7`.

**Follow-up:** [P3B](P3B-rank-metal.md) measured submission granularity and
compared batched Metal to these CPU schedules in a separate launch.
No Metal measurement or independent confirmation in this pilot.

## Development protocol

Base `b51fc3a` plus local patch. One unrested diagnostic launch, no
adoption decision. Use [WK24](../WK24.md) locked development only, with
[WK26](../WK25-26-protocol.md) scoring and candidate order. All 48 queries
have full and nested windows; rank only the 1 kb windows, 276 candidates.
One vote per query, 12 queries each with 4, 5, 6 and 8 candidates. Keep
linked partners, all ties and outliers. No exclusions, production frequency
interpretation, intermediate evaluation or confirmation. Synthetic boundary
cases are correctness tests only. Process RSS budget 1 GiB.

`wk_rank --groups` runs CPU only. Compare exhaustive, running and fixed
inclusive S=64, each inline and on private four- and ten-worker Rayon pools.
Each worker owns one single-threaded ranker; no candidate pool. Exhaustive
uses no bounds. Both bounded methods seed with the first exact score.
Group-local numeric IDs may recur across groups. Compare every minimum and
ordered list of original tied IDs to exhaustive inline WFA2 outside timing,
including warmups. Replay additionally checks the locked WK24 oracle,
individual work counts and trial coverage.

Split the same manifest in order into synchronous calls of 1, 4, 16 or
48 queries. For each size, two warmup passes then ten paired passes per
arm. Rotate the nine arms every two trials and reverse odd trials. Time
each call from resident windows through validation, scheduling, scoring,
recovery, ordered collection and string ID assembly. Exclude setup, I/O,
oracle, verification and reporting. Repeat the grid separately with
per-query completion clocks.

- `timing.tsv`: uninstrumented sum of call walls per 48-query pass;
  median, nearest-rank p95 (maximum of ten), median groups/s, individual
  batch walls, work per pass, shared peak process RSS and cold scheduler
  setup including native handles. Compare paired pass times. A win needs
  control/candidate >1.05; loss uses the reciprocal. `serial` is the same
  method inline; method-named controls match worker counts. Require ≥8/10
  wins in each of two eligible independent rounds before adoption.
- `latency.tsv`: diagnostic time from batch submission until the worker
  finishes each answer, including queueing. The caller receives all answers
  at batch return. Report median and nearest-rank p95 by fan-out, query,
  overlapping B73 labels and overall. Do not assign shared batch wall time
  to individual fan-outs. Work and tied-query counts are per pass.

## Reproduce

With [WK03 prerequisites](../../epic-1/WK03.md), run from the root using a fresh
directory. Launch on macOS after tests and builds have finished. Host and
power observations, binary hash, source diff, raw trials and process RSS
are stored with the launch. The last two commands need no hardware.

```sh
set -e
python3 -B tools/test_wk_rank_groups.py
cargo test --locked --release --features wfa2 --lib --test reference --example wk_rank
cargo build --locked --release --features wfa2 --example wk_rank
exe="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/examples/wk_rank"
run=runs/new-p3a-dev
python3 -B tools/wk_rank_groups.py "$run" --launch "$exe"
(cd "$run" && shasum -a 256 -c SHA256SUMS)
python3 -B tools/wk_rank_groups.py "$run" --out "$run/report"
```
