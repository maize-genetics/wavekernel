# Epic 5 P4 · Rested CPU confirmation

**Confirmed for the mixed and 64-query panels, 18 December 2026.** The
unmasked screen from [P4 development](P4-screen.md), rebuilding for each
eligible pair, won 10/10 paired trials against each of three controls in
each rested round on these two panels. It regressed on the single clean
gap. On the low-miss mix it did not improve on the length rule. Keep
public defaults unchanged. The useful saving was avoiding failed excess
searches; persisting an index did not clear the 5% threshold.

Replay the [checked evidence](P4-confirmation.jsonl) from the repository
root with Python 3.9+ and repository tools, without native code or bases:

```sh
python3 -B tools/wk_long_screen_confirm.py replay docs/handoffs/epic-5/P4-confirmation.jsonl
```

## Results

All 9,880 ordered results (4,940 per round including warmups and traces)
matched inline WFA2. Scores and deterministic diagnostics agreed between
rounds. These are 79 fresh synthetic pairs, **not** 9,880 independent
inputs. A and B used separate rest periods and processes but the same
[frozen inputs and binary](P4-confirmation-plan.json). Apple M5, 24 GiB,
macOS 26.6.2 arm64, release Rust 1.96.1, WFA2 2.3.5, one inline worker.

Median / nearest-rank p95 (maximum of ten), milliseconds per ordered
workload. The candidate rebuilds even on the repeated reference.

| Panel | Round | WFA2 | Length (`cap640`) | Exact reduction | Unmasked screen |
|---|---|---:|---:|---:|---:|
| Clean | A | 22.636 / 22.709 | 0.034 / 0.054 | 0.022 / 0.030 | 0.294 / 0.396 |
| Clean | B | 22.548 / 22.617 | 0.043 / 0.053 | 0.030 / 0.030 | 0.341 / 0.429 |
| Mixed | A | 244.72 / 245.60 | 147.20 / 148.08 | 172.48 / 174.03 | 134.57 / 135.22 |
| Mixed | B | 243.41 / 244.45 | 146.37 / 146.68 | 171.85 / 172.31 | 134.11 / 134.97 |
| Low-miss | A | 235.13 / 235.58 | 101.75 / 102.00 | 138.14 / 138.33 | 103.07 / 103.21 |
| Low-miss | B | 233.99 / 234.52 | 101.22 / 101.41 | 137.80 / 138.04 | 102.33 / 102.57 |
| 64 queries | A | 434.08 / 435.20 | 334.50 / 335.26 | 285.45 / 286.25 | 230.36 / 230.84 |
| 64 queries | B | 438.18 / 438.77 | 375.81 / 376.71 | 288.29 / 288.61 | 241.34 / 241.72 |

Paired medians below are calculated within trials, A / B. Route counts
are per workload from a separate diagnostic pass.

- **Mixed:** 1.093× / 1.091× versus length, the fastest control, saving
  12.54 / 12.19 ms. The candidate scored 52.0 / 52.2 pairs/s or
  10.23 / 10.26 million input bases/s. Three capped completions, three
  equal-length bypasses and one correct prediction to go straight to WFA2.
  The length arm spent 13.67 / 13.75 ms before restarting the noisy
  5 kb gap. Screen build + scan cost 1.28 / 1.11 ms for four eligible
  pairs. Opposing gaps still took about 93 ms. Ordered costs: 5,001,
  1,000, 7,094, 10,002, 7,095, 0, 5,951.
- **Low-miss:** the last pair cost 5,096; the first six costs matched
  mixed. Both length and screen completed all four capped searches and
  bypassed three pairs. Screening added 1.35 / 1.14 ms versus length
  (0 wins, 0 losses in both rounds), despite 10/10 wins each against
  WFA2 and reduction. No qualifying improvement.
- **Clean:** reduction solved the pair directly for cost 5,001. The screen
  lost 10/10 to both length and reduction in each round, adding 0.271 /
  0.315 ms versus reduction. A strong chain alone saves no work here.
- **64 queries:** 1.239× / 1.194× versus reduction, the fastest control,
  saving 55.18 / 46.90 ms. Throughput 277.8 / 265.2 pairs/s, or 54.87 /
  52.37 million bases/s. Both screened arms completed 48 capped searches
  and bypassed the 16 searches that restarted under length. Reduction
  solved 16 directly, certified 15 and scored 33 residuals with WFA2.
  No screened arm issued a certificate, made a wrong prediction, encountered
  ambiguity or restarted on any confirmation panel. The [development
  stress cases](P4-screen.md#what-the-screen-can-get-wrong) remain counterexamples.

**Index reuse, secondary only.** For 1 / 4 / 16 / 64 queries the median
cumulative times in ms were 11.04 / 14.18 / 57.50 / 230.36 (rebuild A)
and 11.01 / 13.93 / 56.42 / 225.86 (cache A); 11.13 / 14.85 / 60.31 /
241.34 (rebuild B) and 11.06 / 14.55 / 59.02 / 236.64 (cache B).
Warm time per query after the first: rebuild 3.48 / 3.65 ms, cache
3.41 / 3.58 ms. One build took 0.077 / 0.080 ms versus 5.03 / 5.03 ms
for 64 builds. Against length the observed first noisy query already
repaid indexing; four was the first measured prefix where rebuilding
beat **all** controls by >5% in both rounds. Caching itself saved 4.44 /
4.46 ms at 64 (1.020× / 1.019×; 0 wins, 0 losses at every checkpoint).
Do not infer a universal break-even point or a need for a persistent cache.

**Scope:** Retain the unmasked rebuild variant for comparisons on
workloads with avoidable restarts. Do not generalize to real maize,
other miss rates, multiple workers or traceback. These confirmation
backgrounds are consumed. No external or reserved loci were touched.

## Frozen comparison

- One inline worker. Controls in order: intact WFA2, P3 `cap640` (length
  only), exact reduction with residual WFA2. Candidate: unmasked 21-mer
  screen, 1/32 sampling, 4,096 seeds per side and 4,096 hits, 87% retention
  threshold. Only screen `2,000 ≤ d ≤ 10,000` and both lengths ≤100,000.
  Predicting exhaustion selects intact WFA2. Weak or over-budget evidence
  keeps `cap640`; an exhausted cap always restarts on the intact pair.
  No change to public scoring or the short-window policies.
- Each launch runs clean, mixed, low-miss and repeated-reference panels
  in sequence in one process. One background per input for the first three
  panels. In panel order their seeds are 20322219, 20322229–20322235,
  20322239–20322245. Clean: single 5 kb deletion. Mixed: clean 5 kb gap,
  1,000 substitutions, centered 7 kb gap + 93 substitutions, opposing
  5 kb gaps, split 7 kb gap + 93 substitutions, identical, 5 kb gap +
  950 substitutions. Low-miss changes the last condition to 95 substitutions,
  with fresh backgrounds throughout. No selection by score or predictions.
- Repeated reference: seed 20323219, 64 distinct queries with edit seeds
  20323319–20323382. Same 2.5 kb gap and noise cycle as development.
  Add unmasked index reuse as a secondary comparison against rebuilding.
  Cumulative checkpoints at 1, 4, 16 and 64; only 64 determines the
  repeated-reference verdict. No masking, paths, GPU or maize samples.
  The 79 distinct pairs share 16 backgrounds.
- Each panel has its own oracle, setup, two checked warmups, ten paired
  trials and separate final trace pass per arm. Rotate left every two
  measured trials and reverse odd trials. Timing includes screen, index,
  exact scoring, restarts and ordered return checks, excluding input prep,
  setup, oracle, comparisons, final cache teardown and file I/O. Limit
  each process to 60 s and check 1 GiB peak RSS on exit.
- Require `control / unmasked > 1.05` on at least eight of ten trials
  against **each** control in **each** round, per panel. Reciprocal losses
  use `< 1/1.05`; do not pool panels or transfer a win to another workload.
  Require matching scores and deterministic routing diagnostics across A/B.

## Completed run record

The operator confirmed both rests separately. Awake intervals were
345.36 s from freeze to A and 382.96 s from A's end to B. AC power and
low power mode off verified before and after each. Worker times were
37.49 / 38.28 s; peak process RSS 23.875 / 23.750 MiB including inputs,
oracle and diagnostics. No budget or validation failures. Replay reports
per-panel setup, throughputs, all paired comparisons and route counts.
Raw and compact replay agreed, including the saved plan, SHA-256 over
JSON without its final newline:
`1000ab7a9aeb3a93538931a5ba3198c97c21abf134df33d187ef97a27e0f6c26`.
The commands below document the completed launches; existing destinations
cannot be reused. Use the replay command above for verification.

Base `8510c00f7ea321c28f8ae82735f72cd4452dc85c` plus captured patch.
The [launcher](../../../tools/wk_long_screen_confirm.py) shares the
[rest checks](../../../tools/wk_long_confirm.py) and [P4 replay](../../../tools/wk_long_screen.py).
Freeze rehearses the full schedule on development backgrounds only.
Generating fresh input hashes is not scoring. Once a round opens, do not
retry it or use its inputs to adjust the candidate.

```sh
export CMAKE="$PWD/target/wk03-tools/cmake/data/bin/cmake"  # if needed
out=runs/long100-screen-confirm-20261218-01
python3 -B tools/wk_long_screen_confirm.py freeze "$out" --save docs/handoffs/epic-5/P4-confirmation-plan.json
```

Resume the **same directory**, without rebuilding, editing experiment
sources or committing between freeze and B. Keep the M5 on AC with low
power off, awake and otherwise idle for at least five minutes after
freeze, then separately for five minutes after A. The launcher checks
wall time and awake uptime, not idleness. Use `WK_RESTED=1` only after
the operator confirms each interval; do not export it globally.

```sh
WK_RESTED=1 python3 -B tools/wk_long_screen_confirm.py launch runs/long100-screen-confirm-20261218-01 a
```

After the second independently confirmed rest:

```sh
WK_RESTED=1 python3 -B tools/wk_long_screen_confirm.py launch runs/long100-screen-confirm-20261218-01 b
```

After B:

```sh
python3 -B tools/wk_long_screen_confirm.py replay runs/long100-screen-confirm-20261218-01 --save docs/handoffs/epic-5/P4-confirmation.jsonl
python3 -B tools/wk_long_screen_confirm.py replay docs/handoffs/epic-5/P4-confirmation.jsonl
```

Pre-freeze checks passed: WFA2 release library, reference and `wk_long`
tests (75 passed, 10 ignored), all-target/all-feature check, Clippy with
warnings denied, formatting, `git diff --check`, and 56 long-sequence
Python tests including [eight confirmation checks](../../../tools/test_wk_long_screen_confirm.py).
These use development scores and mock clocks for the replay damage tests.
