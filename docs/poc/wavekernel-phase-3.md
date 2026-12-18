# WaveKernel Phase 3 · explicit backend decision (draft)

**No new backend recommendation yet.** Keep the [Phase 2 guidance](wavekernel-phase-2.md)
for the workloads it measured. The [WK29 plan](../handoffs/WK29-freeze.md)
is frozen, but the M5 still needs three eligible stability controls and
two fresh, rested evaluations. The following evidence separates correctness
from performance. Neither a pilot nor a single launch establishes a win.

## Every exact score

- **Mixed long windows:** keep Rayon input order. Descending difference
  lost all eight [development comparisons](../handoffs/work-order.md).
  The [excess-cost scorer](../handoffs/excess-wavefront.md) is the primary
  CPU candidate. At ten workers the [unrested regression](../handoffs/WK29.md)
  on published chr5–6 pairs measured 118.20 ms median vs 377.53 ms for
  WFA2, 3.15× median paired ratio. Excess plus Metal bypass took 132.96 ms.
  This is not evidence of a GPU speedup.
- **Independent long-gap loci:** exactness passed an untimed comparison
  against inline WFA2 on all 2,048 mixed and 64 enriched pairs. Of the
  34 mixed targets, seven had cost minus absolute length difference ≥200;
  one of the 64 enriched targets did. All 64 enriched pairs bypass Metal
  by length. A Metal-first call would miss every one; no GPU claim is
  eligible there. In mixed, 112 bypass and the oracle predicts 1,910
  completions and 26 recoveries at S=288. These are oracle counts, not
  measured device results. [Input lock](../../testdata/golden/wk29-gaps/PROTOCOL.md)
  · [ordered costs](../handoffs/evidence/WK29-gap-oracles.jsonl.gz).
- **CPU/Metal overlap:** keep static and length-based placement separate.
  The [development pilot](../handoffs/overlap.md) favored static splitting
  on 8,192 × 2 kb at 5% edits; it did not establish a size threshold.
  The 1% and 13% cases and the synthetic insertion shift are separate
  comparisons. The length route has no overlap opportunity on equal-length
  controls. Fresh synthetic correctness passed; speed remains untested.
- **Pre-screening:** retain length alone if using bounded Metal. The
  [P5 pilot](../handoffs/selective-screen.md) did not justify chaining
  or masking. All 1,800 trials in the [unrested check](../handoffs/WK29.md#frozen-series-checks--17-december-2026)
  passed replay. The nine published cells are regression only. Offline
  labels and precomputed routes cannot win a backend recommendation.

## Minimum and every tied ID

Keep the full 1 kb window and original tie order. [Short windows](../handoffs/WK25.md)
can reverse the winner. [CPU groups](../handoffs/rank-groups.md) favored
inline work for singleton calls and parallel fixed-bound scoring for larger
batches on development. [Batched Metal](../handoffs/rank-metal.md) reduced
dispatches but lost to the fastest CPU schedule at every development size.
No final chr7–8 ranking verdict yet. A ranking improvement never counts
as an all-score speedup.

## What would change this decision?

Run the [M5 series](../handoffs/WK29.md#run-the-frozen-series) without
tuning. For each required control, require control/candidate >1.05 in
at least eight of ten pairs **in each round**, or the reciprocal for
a loss. Ineligible stability, absent hardware or no real GPU completions
means untested. Any correctness error invalidates the comparison.
No smallest repeatable win or worst repeatable regression is established
yet. Replay reports these per block, with raw paired ratios, throughput,
p95, work counts, setup and memory; do not pool across workloads.

Apple M5 Metal is the only device checked in this phase. NVIDIA and AMD
Vulkan hardware is unavailable; driver, transport, limits, recovery and
same-host CUDA comparisons remain **untested** under
[WK27](https://github.com/maize-genetics/wavekernel/issues/37). They do
not gate the M5 decision. No automatic routing or default-build change.
