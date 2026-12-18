# P6 · What work can Metal remove from a 100 kb caller batch?

December 18, 2026 · [Assignment](wavekernel-epic-6-handoff.md#p6) ·
[P1 loci](P1-maize.md) · [P2 proof costs](P2-anchors.md) ·
[Prior shader experiments](../epic-5/P5-metal.md)

**Keep intact WFA2 for scores and checked BiWFA for paths.** Neither
kernel completed any of the four dominant maize pairs. Both complete
routes had **0/10 wins** above 1.05× against intact CPU. Tiled Metal
showed promise on selected synthetic batches, not on the caller workload.
Leave dispatch opt-in. Revisit only for a real workload with many
independent eligible expensive jobs and few restarts, or a different proof
that removes work on the dominant pairs. No case for GPU seeding here.

## Whole strict batch · [development trials](P6-dispatch-01.jsonl)

Ten workers. Times in ms; ratios, savings and W/L paired against intact
WFA2, the lowest median CPU arm. Positive savings favor the row.

| Arm | Median | p95 | Ratio | Saved | W/L |
|---|---:|---:|---:|---:|---:|
| Intact WFA2 | 1,929.41 | 2,042.67 | — | — | — |
| Exact reduction | 1,950.11 | 2,026.72 | — | — | — |
| CPU cap640 | 1,968.72 | 2,036.67 | — | — | — |
| Ordinary Metal | 1,953.63 | 2,068.61 | 0.9897 | −19.93 | 0/1 |
| Tiled Metal | 1,959.09 | 2,137.82 | 0.9928 | −14.09 | 0/1 |
| Tiled, separate restart | 2,998.79 | 3,055.10 | 0.6468 | −1,054.59 | 0/10 |
| Tiled, overlap | 2,951.71 | 3,004.35 | 0.6505 | −1,036.88 | 0/10 |

- **Ordinary:** 10/16 completed, six bypassed, no restarts. Those ten
  represented only **0.0093%** of P1's cold serial score time. The bounded
  stage took 9.45 ms (9.24 waiting); the six CPU jobs took 1,944.08 ms.
- **Tiled and matched cap:** 14 bypassed. ID 12 completed at cost 7,998
  (excess 204; **0.8751%** of P1 serial time). ID 11 exhausted and
  restarted at the original endpoints: cost 40,963, excess 32,535.
  These historical shares are not parallel wall-time savings. Tiled took
  45.11 ms bounded vs 22.69 ms capped CPU. Joint WFA2 work took 1,914.35
  vs 1,946.04 ms respectively. Paired cap/tiled **1.0013×**, +2.63 ms,
  1/1 W/L: inconclusive, not evidence of cheaper GPU computation.
  Tiled host medians in µs: packing 8.2, staging 10.9, encoding 103.0,
  submit 23.4, wait 44,966.5, readback 2.6, decode 0.8, restore 1.7.
  Marginal medians need not add up.
- **Overlap:** the 45.27 ms device call could run alongside 1,290.04 ms
  of bypass work. But ID 11 then ran for another 1,669.72 ms instead of
  sharing that CPU queue. Split/overlap 1.0106×, +31.36 ms, 0/0 W/L.
  Hiding the device wait cannot offset serializing the critical job.

Across 84 strict calls including warmups: 1,344 ordered answers. Each
of three tiled variants restarted ID 11 twelve times; the bounded CPU
arm did so twelve more times. No other restart. The raw tuples are
`[id,status,cost]`: 1 complete, 2 ordinary over-limit, 3 tiled exhausted
(also used for CPU cap exhaustion); zero on a miss is padding, not a score.
Absence from a routed arm's raw vector is a bypass. Strict CPU pool /
ordinary / tiled setup was 0.12 / 13.88 / 4.74 ms in that order. Peak child
RSS 134.88 MiB. All six processes finished within budget. All **12,528**
ordered arm results including synthetic trials and warmups matched intact
CPU, with no invalid results, lost IDs or incomplete jobs.

## Are the internal segments useful? · [partition evidence](P6-segments-01.jsonl)

Recomputed the forward unique chains from the cached sequences. Replay
reconstructs all 22,977 anchor starts from the lengths between them,
including both ends, and checks the P1 and P2 digests. Of 22,993 spaces,
605 are empty on both sides. The **22,388** nonempty jobs include one
one-sided gap and 2,170,929 total bases. Median / p95 longer side 25 /
125 bp. Largest by longer side: ID 11, space 288 (zero-based), 30,976
query vs 91 reference bases. For 6, 9 and 10 the largest jobs are
18,788/195, 31/14,087 and 16,272/3,738. Replay prints all 16 summaries.

By length alone 22,362 would fit ordinary admission (643–1,869 per
locus), **zero** fit the long tiled band. At one workgroup per pair a
pooled ordinary submission fits the 65,535-group grant; even all uncovered
bases would occupy only 542,736 packed bytes, plus 447,240 descriptor
and 268,344 result bytes for the admitted jobs. For 22,188 the feasible
substitute-then-terminal-gap cost `max(q,c) + (q != c)` is already ≤288.
This predicts segment score feasibility, **not** a global certificate,
path or measured device throughput.

[P2](P2-anchors.md) certified 10/16, including one elementary proof,
**0/4** slow loci. Six cheaper exact decisions gave scores and required
six original-pair path recoveries. The score shaders cannot supply the
checked paths used to assemble a candidate. Even making *all* candidate
assembly and chaining free, holding other serial stages fixed:

- Score: 5,392.27 − 4.95 − 807.67 ≈ 4,579.64 ms including decision;
  best prior control 4,589.75 ms, at most **1.0022×**.
- Path: 11,200.45 − 4.79 − 804.39 ≈ 10,391.27 ms including 4,598.75
  deciding and 5,792.51 recovering, vs direct 5,805.29 ms (**0.559×**).
- Free extraction and chaining alone gives at most 1.00092× score,
  1.00043× path. Even free features **and sorting** in the priority
  queue gave ceilings of 1.00262× and 1.00281× at four and ten workers.
  The unmasked hit-budget exit on ID 8 remains a bypass, not a proof.

These are fixed-work estimates from P2, not new speed measurements.
Stop before building a GPU seed pipeline or a new segment kernel.

## Selected synthetic scaling

Nested prefixes of the [Epic 5 P5B generator](../../../tools/wk_long_tiled.py),
SHAKE-256 decimal seed `20270218 + 100 + i`, 100,000/93,000 bp alternating
orientation, 7,000-base gap, 93 substitutions. All scores 7,094; no
bypasses or misses. The 128-job batch repeats the same 64 pairs with new
IDs. It tests pooled reuse across two chunks, not 128 distinct backgrounds.
The prior [ordinary sweep](../epic-5/P5-metal.md) already covers all five
sizes; replayed that evidence rather than treating it as fresh trials.

Median/p95 ms. Paired CPU/tiled, savings and wins use the lowest median
CPU control for each size (reduction at 1 and 8, cap640 thereafter).

| Jobs | WFA2 | Reduce | Cap640 | Tiled | Ratio | Saved ms | W/L |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 46.40/46.67 | 0.26/0.27 | 2.68/3.08 | 8.37/16.25 | 0.0306 | −8.12 | 0/10 |
| 8 | 71.91/74.55 | 0.47/0.51 | 4.62/5.07 | 9.54/18.34 | 0.0467 | −9.07 | 0/10 |
| 32 | 285.36/335.02 | 56.28/67.77 | 15.49/17.64 | 19.14/24.64 | 0.8552 | −2.78 | 3/7 |
| 64 | 540.08/578.42 | 67.06/71.58 | 29.63/36.69 | 26.57/28.29 | 1.2676 | +7.09 | 8/0 |
| 128 | 1,122.53/1,274.86 | 99.05/117.04 | 61.01/67.36 | 43.98/57.42 | 1.3872 | +17.29 | 10/0 |

The 64-job result contrasts with 6/10 against cap640 in Epic 5.
Different binaries and instrumentation, not confirmation rounds. Waiting
was 25.94 ms at 64 and 42.37 ms at 128. Both retained 19,072,256 scratch,
3,088,000 base, 1,280 descriptor and 768 each result/readback bytes;
no doubling for the second chunk. Synthetic peak 78.14 MiB. The strict
tiled arm needed 596,008 scratch and 95,948 packed base bytes. These are
buffer capacities, not total driver allocations.

Granted 16 KiB workgroup memory (ordinary 16,256 B / tiled 2,112 B),
256 lanes max, 128 MiB binding, 256 MiB buffer. The existing host
capacity check bounds signed base and unsigned scratch offsets before
packing. At 64 jobs at most 12.8 million bases and 4,768,064 scratch
words. Replay checks four-byte padding per packed chunk and retained
maxima. The [edge probes](../epic-5/P5-metal.md) cover 63/64/65/129 and
reuse after a partial chunk; their offline replay is not a new device run.

## Scope and controls

Development only. The clean starting revision was `b2a20ef`, four commits
past the reviewed `567b75f`. Reuse the 16 ordered strict development pairs
(B73 query, founder reference, 3,135,963 bases). No new sequences selected,
no change to the [P5 ledger](P5-validation.md), no scoring of its 104
reservations or of evaluation loci. No shader, production dispatch, CLI or
path policy changes. The [worker](../../../src/gpu/excess/chunks/long/caller.rs)
is an ignored test compiled only with `gpu,wfa2`.

Each arm returns exact ordered scores. Check every call against a separate
one-worker intact WFA2 vector, then check that vector against the pinned
P1 costs or synthetic targets. Neither the vector nor an ID selects work.
All arms have ten CPU workers. Compare:

- `wfa2` on the whole batch and `reduce` (exact reduction, WFA2 on residuals).
- `cap640` and `tiled`: identical admission, original order, bounded CPU or
  Metal first, then a single parallel WFA2 queue for bypasses **and** misses.
  This comparison holds scheduling fixed. The [CPU control](../../../src/cpu/diagnostic/metal.rs)
  keeps bounded statuses until that queue is formed. The long tiled band is
  max length 14,001–100,000 and length difference `d` 6,001–10,000;
  the inclusive bound is **excess** `cost − d ≤ 640`.
- `ordinary`: the existing two-bit shader, identical joint recovery rule.
  Submit only when `d < 288`; the inclusive bound is **total cost** 288.
- `split` vs `overlap`: same tiled helper and separate recovery queue.
  Join the helper before starting bypass work or after finishing it.
  Neither allows a miss to run with bypasses. Compare these two to isolate
  overlap; comparing either with `tiled` also changes queueing and helper
  creation. No extra CPU scoring pool.

Time validated in-memory batches through ordered return, including grouping,
host phase instrumentation, packing, staging, encoding, submission, waiting,
readback, decoding, recovery and restoration. Exclude setup, generation,
oracle comparison and serialization. `bounded` includes host phases;
`residual` includes all joint CPU work or just the separate restart.
`bypass` and `bounded` can overlap; use wall time, never their sum.
Host wait includes synchronization and is not a kernel timestamp.

## Reproduce

Python 3.9+ from the checkout root. No local inputs, GPU or Rust required
for [segment replay](../../../tools/wk_long_opportunity.py),
[trial replay](../../../tools/wk_long_dispatch.py) or the
[corruption tests](../../../tools/test_wk_long_dispatch.py).

```sh
python3 -B tools/wk_long_opportunity.py replay
python3 -B tools/wk_long_dispatch.py replay
python3 -B tools/test_wk_long_dispatch.py
```

Fresh development run only, with local P6 input cache, release WFA2 build
prerequisites, macOS power queries and Metal access. Use new destinations;
the tools refuse replacements. The segment generator requires the cache
but no native build or device.

```sh
d=docs/handoffs/epic-6
tag=$(date +%Y%m%d-%H%M%S)
python3 -B tools/wk_long_panel.py check --with-data
python3 -B tools/wk_long_opportunity.py generate "$d/P6-segments-$tag.jsonl"
python3 -B tools/wk_long_dispatch.py run "$d/P6-dispatch-$tag.jsonl"
```

The driver records source revision and patch, lockfile and binary hashes,
command, compiler, power, limits, input hashes, per-child RSS, setup and
trial clocks in ns. A failed launch leaves unsealed evidence and logs.
Replay checks configuration, ordered scores, arm order, status, recovery,
transfer and allocation sizes, clocks and process budgets. It does not
execute a shader, recheck bases or establish path correctness.

One release process per workload, two checked warmups and ten paired
trials per arm. Start in the order above, rotate left every two measured
trials and reverse on odd trials. Median paired ratio is CPU / candidate;
win above 1.05, loss below 1/1.05. Savings are paired differences.
Nearest-rank p95 is the maximum of ten. Apple M5, 24 GiB, macOS 26.6.2,
AC power, low-power mode off at launch, Rust 1.96.1, WFA2 2.3.5.
60 s synthetic watchdog; for strict, 84 calls at roughly 1.8 s from P2
plus separate-queue restarts and oracle, with margin to 360 s. The 1 GiB
RSS acceptance check runs after exit, not as a hard allocation limit.
No rest attestation, independent rounds or [WK21 stability launches](../epic-3/WK21.md#protocol-for-decision-runs).
These instrumented trials cannot qualify a speedup.

## Verification and limits

Passed the frozen panel checks with and without local inputs, Epic 5
ordinary, tiled, maize, comparison and three scale replays, P2 replay,
155 long-tool tests and nine path tests. The seven new device-free tests
also run in CPU CI. Passed default Rust tests, release `wfa2` library,
reference, `align`, `wk_long` and `cpu_path`, all-feature release library
tests (100 passed, 19 opt-in), real M5 `gpu_batch`, `gpu_score`, `parity`
and the separate ignored `tiled_metal_edges` test. Formatting, all-feature
all-target Clippy with warnings denied and `git diff --check` passed.

The [host failure tests](../../../src/gpu/excess/chunks/long.rs) inject
device loss, wrong IDs, missing replies, invalid status/cost combinations
and a false exhaustion. These are not physical device failures. In the
pilot, transport/decode errors abort, and a recovered cost must actually
exceed its bound. The [P2 sampler tests](../../../src/bench/adaptive/prescreen/reuse/long/anchors.rs)
cover hit-budget exhaustion; this caller does no seed routing.

No new buffer allocator, asynchronous multi-chunk pipeline or learned work
ordering was benchmarked. Reuse and packing were checked, not independently
credited with a speedup. With only two length-eligible jobs and a mandatory
restart on the most expensive, there is no measured reason to tune those
components here. Require a representative development win before a fresh
confirmation: three WK21 controls and two rested rounds with ≥8/10 wins
against each required control in each round.
