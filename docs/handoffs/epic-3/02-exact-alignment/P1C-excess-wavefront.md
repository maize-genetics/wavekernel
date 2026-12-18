# P1C · Exact excess-cost wavefront

**Advance the CPU policy to independent validation, not to defaults.**
In the unrested M5 development pilot, changing how 35 of 2,048 pairs were
scored improved full-batch CPU time in all ten trials at each worker
count. With the same scorer, the CPU pool beat sequential Metal bypass by
more than 1.05× in 9/10 trials at four workers and 8/10 at ten. This is
not a GPU gain. Freeze the rule and test on fresh long-gap loci, including
high excess costs, before widening the selected bin.

## Development pilot · 17 December 2026

Median end-to-end ms WFA2 → candidate (p95 in parentheses), then median
paired WFA2/candidate. All eight comparisons cleared 1.05 in 10/10 trials.
The two subsets overlap the complete input and are not independent votes.

- 35 target pairs: four workers 429.46 (448.41) → 34.62 (41.70), 12.47×;
  ten 270.66 (495.75) → 28.45 (44.38), 9.80×.
- 118 direct pairs: four 520.02 (552.91) → 107.36 (122.51), 4.81×;
  ten 317.23 (358.87) → 75.60 (79.03), 4.22×.
- Mixed CPU pool: four 537.42 (628.51) → 112.63 (120.46), 4.79×;
  ten 321.21 (354.47) → 77.90 (81.01), 4.15× or 26,291 pairs/s.
- Mixed bypass: four 552.36 (562.41) → 123.85 (140.99), 4.42×;
  ten 325.00 (345.82) → 81.71 (89.75), 3.96×. Both scorers assigned
  118 directly, submitted 1,930, completed 1,908 and recovered 22.

All 160 plain and 240 diagnostic calls plus 80 warmups matched ordered
inline WFA2 and submitted raw statuses. Independent final-gap DP covered
all 16,129 ordered A/C pairs through length six, including empties.
Additional checks covered golden scores, 512 varied WFA2 pairs and the
routing boundaries in both orientations.

In the separate ten-worker mixed bypass trace, target median/p95/max
task time fell from 70.80/104.68/126.47 to 2.15/18.83/34.68 ms. Total
initial W fell from 2,882.7 to 570.2 worker-ms; the phase fell from
325.2 to 75.4 ms vs fixed-duration references of 288.3 and 57.0 ms.
Worker finish spread fell from 69.3 to 23.3 ms, but busy share fell
from 89.2% to 74.3%. Seven untouched 4–6 kb pairs now take 36.3% of W,
more than the 35 targets (30.1%). The ten-worker target-only phase
was dominated by its longest task (26.5 ms vs 30.2 ms elapsed).
Median trace overhead estimates ranged from −0.7% to +5.4%; trace
values are diagnostic only.

M5 24 GiB, macOS 26.6.2, battery, low-power mode off, Rust 1.96.1,
WFA2 2.3.5, wgpu 31.0.1. Process peak RSS 108,232,704 bytes plain,
99,074,048 diagnostic, not per-arm peaks. Plain cold setup: inline
0.102 ms, four workers 0.040 ms, ten 0.252 ms, Metal 22.098 ms.
Local prefix `runs/p1c-6dcbed4-dev-20261217`; append `-report/` for
TSVs and SHA256SUMS covering both JSONLs, both logs and the build-time
source diff. Release SHA-256:
`5b12565dfcfb0043fcfe08be20f9993330d0ebe2b0fbb7212ccfeec32df799c6`.

## Frozen development comparison

Base `6dcbed4` plus local changes. The [input-order pilot](P1-work-order.md)
attributed 85% of initial CPU task time to 35 mixed pairs. Change only
the initial CPU scorer for absolute differences 6,001–10,000 bp with
both lengths ≤14,000. Everything else, including recovery, stays on
single-threaded WFA2 per worker. No changes to public scoring defaults.

Use the [locked chr1–4 mixed panel](../../../../testdata/golden/maize-gaps/protocol.md).
One vote per pair in the complete 2,048-pair call, no enriched cells,
held-out inputs or ranking. Keep the 35 target pairs and 118 direct
CPU pairs as separate diagnostics, preserving mixed IDs and input order.
Use the same four- and ten-worker pools for both scorers. Time CPU-only
on all three workloads and sequential length bypass on the complete batch.
Charge per-pair routing, scratch allocation, alignment and teardown, plus
all batch work through ordered assembly. Two warmups per arm, ten paired
trials, rotate every two trials and reverse odd trials. No outlier removal.
Check all ordered costs and every submitted raw status against inline WFA2
outside timing. Keep S=288 two-bit Metal, the 8,192-pair and 40 Mi-base
admission limits and 1 GiB process peak RSS budget.

Separate `--excess-trace` launch: pair traced with untraced CPU-only
subsets and mixed bypass. Use [P1's diagnostics](P1-work-order.md) including
max(W/p,L), worker finish spread, terminal idle share and instrumentation
overhead. Do not use traced timings for decisions. Count strict >1.05
paired ratios within each route. Neither a pilot nor reusing these loci
can qualify a policy for adoption: require rested stability controls,
independent loci and ≥8/10 wins in each of two eligible rounds.

## Why this is exact

Orient the shorter string first (length m), longer second (n), d = n−m.
For consumed prefixes i,j use diagonal k = j−i. Replace the path cost C
by e = C−k. Every complete path ends at k=d, so this subtracts the same
constant from every possible answer. Matches and substitutions still
cost 0 and 1. Inserting a base of the longer string costs 1 to open and
0 to extend; deleting from the shorter costs 3 to open and 2 to extend.
The original gap costs including terminal gaps are recovered by adding d.

At layer e store the furthest i on each diagonal in the closed, insertion
and deletion states. A same-layer insertion extension comes only from
k−1, so a single increasing sweep suffices. Deletions come from k+1 at
e−3 (open) or e−2 (extend). Substitution comes from e−1 on k. Close gaps
for free and extend equal characters greedily only in the closed state.
The furthest offset dominates: paid moves are monotone translations and
greedy match extension is monotone on a diagonal (a nearer match run
either ends before the farther offset or can continue from there).

For this dominance argument allow paid steps beyond an end, but no
out-of-range matches. The first reach of k=d with i≥m cannot underprice
the true optimum. At the first boundary, say (m,j), any continuation to
(m+r,n+r) needs at least n−j net insertions. Finishing with just n−j
insertions costs no more, including the opening unless already open.
The other boundary is symmetric. This yields a legal complete path at
no greater original cost. Conversely every legal optimum is represented
or dominated, so the first such reach gives exactly d+e.

Substitute the shared length and append a gap if needed: e ≤ B =
m + [d>0]. Even an already-open deletion consumes two excess units, so
at most floor(B/2) deletions are possible. No optimum visits k below
−floor(B/2) or above d+floor(B/2) (it must return to d). Six rolling i32
rows, including guards, use at most 6 × (n+4) × 4 bytes per active job.
No anchors, forced gap or saved costs are used. The 224 historical
forced-gap counterexamples remain in `tools/test_wk_adaptive.py`.

## Reproduction

Use [WK03 prerequisites](../../epic-1/WK03.md) and the locked external TSVs. The
first group also works with no GPU; the explicit ignored test checks the
complete mixed batch through the candidate pool.

```sh
set -eC
python3 -B tools/check_maize_gaps.py --with-data
python3 -B tools/test_wk_work_order.py
python3 -B tools/test_wk_adaptive.py
cargo test --locked --release --features wfa2 --lib --test reference
cargo test --locked --release --features wfa2 --lib excess_development_parity -- --ignored
```

On the M5, use a new prefix, one binary and no competing jobs. Retain
both stderr logs; the reducer reads macOS `/usr/bin/time -l` peak RSS.

```sh
set -eC
mkdir -p runs
prefix=runs/new-p1c-dev
cargo build --locked --release --all-features
cargo test --locked --release --all-features --lib --test parity -- --test-threads=1
exe="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])')/release/wavekernel"
export WK_BENCH_HOST=m5-local WK_RESTED=0
{ git diff HEAD -- src; git ls-files --others --exclude-standard src | while read -r f; do
    git diff --no-index /dev/null "$f" || test $? = 1
done; } > "$prefix.patch"
/usr/bin/time -l "$exe" bench --excess --parity-verified > "$prefix.jsonl" 2> "$prefix.log"
/usr/bin/time -l "$exe" bench --excess-trace --parity-verified > "$prefix-trace.jsonl" 2> "$prefix-trace.log"
python3 -B tools/wk_work_order.py --excess "$prefix" --out "$prefix-report"
shasum -a 256 -c "$prefix-report/SHA256SUMS"
```

Replay uses the tracked panel and five prefix files, no GPU or assemblies.
`timing.tsv` reports complete wall time, nearest-rank p95 (max of ten),
throughput and paired counts vs the other scorer on the same route.
`routes.tsv` compares pool and bypass with the scorer held fixed.
`phases.tsv`, `workers.tsv`, `bins.tsv` and `slow.tsv` follow P1's
definitions, with scorer replacing order. `target.tsv` reports every
target ID's ten traced durations as median, p95 and maximum; excess is
cost minus d, **not** cost minus d+1. `excess` denotes the mixed scorer
policy, not a claim that the alternative handled every pair.
