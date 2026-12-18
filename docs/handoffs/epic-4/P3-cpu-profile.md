# Epic 4 P3 · CPU sweep on the development panel

**Keep the existing scalar sweep and P1's 2,000 bp M5 guidance.** None
of the changes cleared the paired rule for the full batch. Every mixed
median was slower than the original, but no change met the two-round
loss rule either. All experiments remain test-only. Independent
confirmation of an implementation change is untested.

## M5 observations · 18 December 2026

[First pilot, v1](../evidence/epic4-p3-dev.tsv): six arms, 40 paired
comparison rows. Mixed baseline A / B was 49.99 / 54.48 ms at ten
workers and 78.26 / 86.13 ms at four. Every comparison was inconclusive;
17 of 20 mixed p95s increased by >5%. The consistent direction across
different changes motivated a second pilot with a matched fresh-row
control. Do not pool the pilots.

[Matched pilot, v2](../evidence/epic4-p3-matched.tsv): seven arms, 72
comparison rows, including isolated comparisons. A / B are separate.

- **Ten workers, mixed:** baseline 52.30 / 53.03 ms, reuse 57.93 /
  57.71, active reset 56.63 / 58.61, tight band 57.12 / 59.28.
  No variant won more than 2/10 against baseline in either round.
  Fresh rows alone in the experimental loop took 54.82 / 58.55 ms.
  Relative to that control, reuse scored 0.978× / 1.012× and tightening
  0.966× / 0.971×. Active vs full reset: 0.992× / 1.012×.
- **Four workers, mixed:** baseline 83.27 / 87.30 ms, reuse 87.09 /
  93.48, active 93.95 / 91.99, tight 92.23 / 89.16. Against fresh
  (90.85 / 92.03 ms), reuse scored 1.023× / 1.001× and tightening
  0.992× / 1.022×. Active vs full reset: 0.946× / 1.003×.
- **Targets only:** at ten workers the original took 39.52 / 42.28 ms.
  Round B's eighth/third ratio was 1.212, so comparisons against that
  control are untested. Four-worker baseline 64.56 / 70.44 ms; all
  comparisons inconclusive. Both mixed baselines were stable. Of 24
  mixed comparisons against the original, 15 flagged a p95 regression.
  Neither combination qualified. The fresh control suggests that shared
  implementation differences matter; it does not isolate a compiler cause.

All 605,088 (v1) and 705,936 (v2) ordered scores in the paired launches
matched WFA2, including warmups. Mixed ordered SHA-256:
`98bb2bcabe61a72abdde7619ce1bfeb884f98c3456d8d3810966cba68163fd3d`.
The largest retained allocation was 329,280 bytes per worker for the
six rows. Reuse avoids new row allocations once capacity suffices, but
retains storage until the pool exits. Matched A / B cold setup was
0.148 / 0.146 ms at ten workers, 0.189 / 0.127 ms at four. Peak RSS
58,441,728 / 58,490,880 bytes. AC, low power off; free memory
74→73% / 73→73%.

### What limits the improvement?

The separate v2 profile saw 53,287,946 updates and 13,228,080 bytes
initialized on the 53 targets. Tightening would remove only 656,471
updates (1.23%). Of 53,284,549 reachable extension starts, only 3,373
matched ≥8 bases; 16,116,478 matches in total plus 12,652 prefix bases.
This did not justify a word-at-a-time or NEON experiment.

Ten / four workers: predicate-only pass 0.72 / 0.77 µs. Summed target
reserve time 0.132 / 0.029 worker-ms, initialization 0.312 / 0.148,
instrumented updates including extension 310.71 / 236.76. The original
mixed trace had median last finish 49.43 / 74.74 ms, finish spread
17.23 / 6.64 ms and idle share 24.91% / 5.52%. A next experiment is
to test finer Rayon splits at fixed input order and routing against the
ten-worker tail. Idle time alone does not establish a scheduling fix;
[sorting by descending length difference lost](../epic-3/02-exact-alignment/P1-work-order.md) in the
earlier WFA2 experiment. Require parity
and a mixed win, then fresh disjoint inputs and rested A/B before any
guidance change. Do not reuse the consumed P1 confirmation loci.

## Method

Only the original chr1–4 mixed development batch. Use [P1's confirmed
policy](P1-cpu-cutoff.md): uncapped scalar excess for `2,000 ≤ d ≤ 10,000`
and both lengths ≤14,000, WFA2 elsewhere. The 53 targets retain their
IDs and order within the 2,048 mixed pairs. They are a diagnostic subset,
not another vote. No new loci, randomness, public API or default changes.

The [test-only runner](../../../src/bench/adaptive/p3.rs) starts with inline
WFA2 and checks every ordered result outside timing, including warmups.
The [experimental sweep](../../../src/cpu/excess/p3.rs) has these controls:

- `baseline`: unchanged scalar implementation. `fresh` (v2): experimental
  loop and row preparation with six new vectors, full reset and original
  band. Compare these before attributing differences to an optimization.
- `reuse`: six vectors kept on each Rayon thread. An exclusive `RefCell`
  borrow lasts only for the synchronous sweep. Reset all six rows to −1,
  preserving capacity. `active` changes just this reset.
- `tight`: fresh rows with a shrinking upper bound. `reuse_tight` and
  `active_tight` combine this bound with each reuse strategy.

Use a separate diagnostic process. Time 1,000 sequential passes of the
route predicate, then trace the original mixed scorer for two warmups and
ten repeats. Replay task IDs, costs, intervals and worker finish times.
An additional instrumented full-band pass separates reserve and reset
from the combined update/extension loop. Count successful match steps,
reachable extension starts and runs ≥8 bases instead of reading a clock
per cell. Prefix matches are separate. These sums are worker time with
instrumentation, not additive parts of untraced wall time.

A and B are fresh **unrested** release processes. Reuse the same pool
across arms and workloads, ten workers then four. Time admission, routing,
allocation, scoring and ordered collection. Rotate arms every two repeats
and reverse on odd repeats. Two checked warmups then ten matched trials,
no trimming. Count `control/candidate > 1.05` as a win and `< 1/1.05`
as a loss. Require ≥8 in **each** round. As in P1, mark a comparison
untested if the control's eighth sorted time exceeds 1.2× its third in
either round or the larger control median exceeds 1.2× the smaller.
Flag p95 (maximum of ten) >1.05× control separately. Retained bytes are
pool high-water row capacity after the workload, **not** a per-arm RSS
or cumulative allocation count. Peak RSS limit: 1 GiB per process.

## Why the retained states agree

Use the [scalar reweighting and endpoint proof](../epic-3/02-exact-alignment/P1C-excess-wavefront.md#why-this-is-exact).
Let `B = min(cap, shorter + [d != 0])`, including layer `B`. At layer
`t`, any path above `k = d` needs at least `k−d` deletions to return.
Each costs ≥2 excess even with a gap already open. Thus the upper
diagonal `U(t) = d + floor((B−t)/2)` is inclusive. It retains `d` through
the last layer, so the same first `i ≥ shorter` endpoint test applies.

For any retained `k`, substitution reads `k` at `t−1`, and the insertion
prefix maximum reads `k−1` there and carries only from the left. No
discarded right cell feeds either. Deletion reads `k+1` at `t−2` and
`t−3`; `U(t−2) = U(t)+1` and `U(t−3)` is at least as large. Negative
layers are unreachable. The fixed right guard at the original last
column plus one suffices. No pruned right suffix is ever read.

The lower diagonal `L(t) = −floor(t/2)` moves left at most one per layer.
Initialize from two cells below diagonal zero through the right guard,
clipped to storage. Clear two cells immediately left of each written
match interval: `L(t+1)−1 ≥ L(t)−2`, and the future deletion-open read
`L(t+3)+1 ≥ L(t)−1`. The deletion-continuation read `L(t+2)+1 = L(t)`
needs no extra left cell. The insertion carry starts unreachable each
layer. These invariants cover stale rows, early returns and cap exhaustion.
The differential tests compare every retained insertion, deletion and
closed offset against the reference visitor, and costs against independent
affine DP, including swapped inputs, dirty guards and exact-cap finishes.

## Reproduction

From the repository root, offline replay needs Python 3 and the local
archive under ignored `runs/`, not bases, Metal or the M5. Logs, patch,
binary, telemetry and ordered input locks stay there.

```sh
python3 -B tools/p3.py replay runs/epic4-p3-dev-20261218
python3 -B tools/p3.py replay runs/epic4-p3-matched-20261218
python3 -B tools/p3.py tsv runs/epic4-p3-matched-20261218
```

New v2 run (24 GiB M5, AC, low power off, locked development TSV):

```sh
python3 -B tools/test_p3.py
cargo test --locked --release --features wfa2 --lib cpu::excess::p3
python3 -B tools/p3.py dev "runs/epic4-p3-matched-$(date +%Y%m%d-%H%M%S)"
```

Base `e315513e6b082b8efce32bd57757baed3d61c8b5`, Mac17,3 build
25G83, Rust 1.96.1, WFA2 2.3.5. SHA-256 locks (v1 then v2):

- Plan `287a97f8a1eb655c6f6a2f98c695d57fdfc5623f9694a13f57b6b40e44dcedda`,
  `13f1ec3a60312d1250d9fd39ccde2ad4fb4a50c51a7cd00674e936f733e5b3de`
- Patch `4533e4d5c95b71a16840a8ccf1242a3e41b7cbd77a777ca02a304891c0df2685`,
  `c8425fa8cdedb108cdfc3643750766c5da20246e34f377fdf5a89f1245611f4f`
- Binary `936b92a5ae6c2b363ff4bd68f7bb243ef66f889af9a812bd86bd34ee303b24a6`,
  `8f25597cc1182875f162bd0dc3e0bb5b16547c0408129b277481dfe1182a4005`

Checks: [appendix](00-brief.md#appendix--commands-available-at-the-reviewed-revision)
1–4 including local bases and Metal edges, Python `tools/test_p{1,2,3}.py`
individually, `cargo fmt --all -- --check` and `cargo clippy --locked
--release --all-features --lib --tests -- -D warnings`. Both TSVs replayed
byte for byte. Skipped optional legacy launcher reproduction: P3 measures
the confirmed CPU policy, not the earlier cutoff or Metal pilots.

Epic 4 status: P1 independently confirmed; P2 development only; P3
implemented, tested on development data and inconclusive for speed;
P4 and P5 untouched. WK27 still needs other hardware.
