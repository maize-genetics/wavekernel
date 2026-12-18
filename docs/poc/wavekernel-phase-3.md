# WaveKernel Phase 3 · explicit backend decision

**Keep the ten-worker excess-cost CPU policy for mixed long windows on
the M5.** On 2,048 independent maize pairs it beat ten-worker WFA2 by
3.62× and 3.47× in two rested rounds, changing only 34 assignments.
Keep ranking on CPU. Static CPU/Metal overlap won on two specific
synthetic workloads; neither batch size nor length alone predicts a win.
Retain [Phase 2 guidance](wavekernel-phase-2.md) outside these tests.

**17 December 2026 · `e48dd2d` · Apple M5, 24 GiB, AC.** All three
WK21 controls and both [frozen evaluations](../handoffs/epic-3/WK29-freeze.md)
passed replay, with stable power and zero discrepancies. Peak RSS was
182,829,056 / 191,774,720 bytes in evaluations A / B, below 1 GiB.
[WK29 notes](../handoffs/epic-3/WK29.md#rested-results) record setup, limits,
extremes, hashes and how to replay every comparison.

Values below are **A / B**, never pooled. Times are end-to-end ms;
p95 is the maximum of ten trials. Rates are medians of trial rates.
Speedups are medians of paired control/candidate ratios, not ratios of
medians. After two warmups, a win requires >1.05 in at least 8/10 pairs
in **each** round against every required control. A repeatable reciprocal
loss to any control rejects the candidate. Other eligible comparisons
are inconclusive. No actual GPU completions means no GPU verdict.

## Every exact score: long gaps

Keep input order and the [frozen scorer](../handoffs/epic-3/02-exact-alignment/P1C-excess-wavefront.md):
absolute length difference 6,001–10,000 bp, both lengths ≤14,000 bp,
WFA2 otherwise. Both four- and ten-worker excess pools won 10/10 in
each round against each of inline, four- and ten-worker WFA2 in all
three panels. The table compares the ten-worker policies.

| Panel | WFA2 median | Excess median | Excess p95 | Excess pairs/s | Paired speedup |
|---|---:|---:|---:|---:|---:|
| Independent mixed, 2,048 | 302.71 / 312.13 | 85.58 / 91.16 | 91.34 / 96.22 | 23,932 / 22,466 | 3.62× / 3.47× |
| Independent enriched, 64 | 431.82 / 440.21 | 17.12 / 18.17 | 17.85 / 20.13 | 3,739 / 3,523 | 25.46× / 24.43× |
| Published mixed, 2,048 | 349.72 / 349.86 | 116.87 / 115.60 | 147.63 / 141.38 | 17,523 / 17,721 | 3.17× / 3.09× |

**Independent loci, not new chromosomes.** On [fresh chr5–6 inputs](../../testdata/golden/wk29-gaps/PROTOCOL.md),
7 of 34 mixed targets and 1 of 64 enriched targets had excess ≥200.
The enriched panel gets no vote in mixed. Metal-first completed 1,910
and recovered 138 in mixed; length bypass sent 112 directly to CPU,
submitted 1,936, completed 1,910 and recovered 26. In enriched, Metal-first
missed all 64 and bypass submitted none. GPU benefit there is **untested**.

**Published regression only.** The original 35 targets repeated the CPU
gain. Metal-first completed 1,892 and recovered 156; bypass sent 128
directly to CPU, submitted 1,920, completed 1,892 and recovered 28.

**Do not add sequential Metal bypass to the excess pool.** At ten workers
it took 97.92 / 100.37 ms on independent mixed and 127.20 / 131.09 ms
on published mixed. Against ten-worker excess CPU its wins:losses were
0:8 / 1:7 and 2:8 / 3:7 respectively: both **inconclusive**, not repeatable
losses. Four-worker excess bypass lost to ten-worker excess CPU 10/10
in both rounds on both mixed panels. Concurrent excess scoring was not tested.

## Every exact score: synthetic overlap

8,192 × 2 kb, ten-worker pool, static split of 4,096 pairs per processor.
GPU counts are completions / recoveries per call, identical across rounds.
The insertion shift modifies every sixteenth 5% candidate.

| Static concurrent | Median | p95 | Pairs/s | GPU counts | vs CPU pool, wins:losses | Verdict |
|---|---:|---:|---:|---:|---:|---|
| 1% | 4.61 / 4.64 | 5.45 / 5.65 | 1,776,374 / 1,765,290 | 4,096 / 0 | 0:10 / 0:10 | Loss |
| 5% | 12.60 / 13.21 | 15.52 / 19.40 | 650,032 / 620,233 | 4,096 / 0 | 10:0 / 10:0 | Win |
| 13% | 135.00 / 134.35 | 163.67 / 164.32 | 60,769 / 61,056 | 933 / 3,163 | 1:8 / 2:6 | Inconclusive |
| Insertion shift | 26.70 / 27.32 | 28.99 / 29.14 | 306,858 / 299,889 | 3,840 / 256 | 10:0 / 10:0 | Win |

**Keep static overlap for 5% and the shift only.** Each won 10/10 in
both rounds against matched sequential, inline, pool and Metal-first.
At 5%, sequential took 22.48 / 22.66, pool 24.76 / 25.42 and Metal-first
20.13 / 19.99 ms. Median measured overlap was 12.19 / 12.81 ms.
Paired speedup over the pool was 1.95× / 1.89× at 5% and 1.42× / 1.41×
with insertions. At 13%, beating sequential did not establish a pool win.
Length-based overlap was untested on equal lengths (no direct CPU jobs).
With insertions it completed 7,680 on Metal but won just 6/10 each round
against sequential, pool and Metal-first: inconclusive.

## Every exact score: selective screening regression

**Stop adding screens to this route.** Across nine published cells, no
live method passed the [P5 backend gate](../handoffs/epic-3/01-prescreen/P4-P5-selective-screen.md).
The sketch and unmasked 5%, 10% and 25% variants beat length alone on
repeat and ordinary, but all eight comparisons failed against the CPU
pool. Length alone also lost to the pool on 50–287 bp gaps and complex
windows. All four bins starting at 288 bp bypassed every pair: untested
for GPU screening. Offline labels and precomputed routes were ineligible.

On mixed, length alone took 384.92 / 411.29 ms (p95 416.87 / 460.74;
5,321 / 4,981 pairs/s), versus pool 370.93 / 377.22 ms. Its 0:6 / 1:6
against pool was inconclusive. The sketch avoided three recoveries but
diverted 40 GPU completions and won only 2 / 0 trials against length.
Keep length alone if already using bounded Metal; this regression does
not supersede the independent excess CPU result.

## Minimum and every tied ID

**Keep full-window fixed-bound CPU ranking.** All 24 reserved chr7–8
groups (138 candidates, 16 groups with ties) matched exhaustive WFA2
including tie order. Each time covers the **whole 24-query pass**, not
one call. [Short windows](../handoffs/epic-3/WK25.md) can change the winner.

| Queries/call | Fixed inline median | Fixed 4 median | Fixed 10 median | Fixed 10 p95 | Fixed 10 groups/s | Batched Metal median |
|---|---:|---:|---:|---:|---:|---:|
| 1 | 3.002 / 3.007 | 3.183 / 3.186 | 3.191 / 3.217 | 3.251 / 3.233 | 7,521 / 7,461 | 12.745 / 12.885 |
| 4 | 3.043 / 3.079 | 2.083 / 2.113 | 2.295 / 2.323 | 2.360 / 2.444 | 10,458 / 10,331 | 5.622 / 5.609 |
| 16 | 3.446 / 3.434 | 1.175 / 1.177 | 1.142 / 1.105 | 1.158 / 1.191 | 21,025 / 21,727 | 4.287 / 4.240 |
| 24 | 3.436 / 3.433 | 1.096 / 1.109 | 0.813 / 0.792 | 0.890 / 0.825 | 29,515 / 30,317 | 3.799 / 3.773 |

Ten-worker fixed beat all exhaustive schedules 10/10 in both rounds at
every size. Against inline fixed it lost 10 / 9 trials at size 1 and won
10 / 10 at each larger size. Keep inline for singletons. Four workers
beat ten at size 4; ten versus four was inconclusive at 16 and won at
24. These worker comparisons are secondary, not an automatic cutoff.

Both Metal schedules completed 79 of 105 attempts per pass, with 26
bounded misses, nine length skips and no recoveries. Batching cut 24
dispatches to 6, 2 or 1 and beat per-query Metal at sizes 4, 16 and 24,
but lost to every fixed CPU schedule at every size. Stop this Metal
ranking route. Ranking speedups do not apply to returning every score.

## Scope

These holdouts have been evaluated. A changed policy needs a new
independent test; do not tune on these outcomes and reuse them to confirm it.

Apple M5 Metal is the only device checked in this phase. NVIDIA and AMD
Vulkan hardware is unavailable; driver, transport, limits, recovery and
same-host CUDA comparisons remain **untested** under
[WK27](https://github.com/maize-genetics/wavekernel/issues/37). They do
not gate the M5 decision. No automatic routing or default-build change.
