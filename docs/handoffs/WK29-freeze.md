# WK29 · M5 confirmation protocol v1

Frozen before opening final WK24 groups or scoring fresh loci. Base
`37f468b` plus the retained implementation diff. Do not tune or change
selection between rounds. [Regression protocol](WK29.md) still applies.
Before the first rested launch retain the actual git revision, patch,
binary and input hashes, OS, power, compiler, dependencies and device.

One all-feature release `wavekernel`, same M5 and power configuration.
Three [WK21](WK21.md) controls in order A/B/C, then two new evaluation
processes A/B, each after ≥5 awake idle minutes attested by the operator.
Each evaluation contains these blocks in order:

1. **Ranking**: [WK24](WK24.md) final chr7–8 only, manifest SHA-256
   `484cd170895a39c191d874a42b0338400341f53652b55040d476ad83b0b76051`.
   All 24 1 kb groups, six each of fanout 4/5/6/8, 138 candidates,
   manifest order and first seed unchanged. No short windows, exclusion
   or grouping by outcome. One vote per query. Batch sizes 1, 4, 16
   (partial last batch), 24; one observation = full pass. Exhaustive,
   running and fixed bound S=64 at 1/4/10 workers, plus per-query and
   batched two-bit Metal S=64 with one inline worker. Primary: fixed
   ten-worker vs inline fixed and all exhaustive schedules. Evaluate
   batching against per-query Metal and every CPU schedule. Report all
   paired comparisons including running and four-worker fixed. Verify
   full-window minimum and every tied ID in order against exhaustive
   inline WFA2 and all raw Metal statuses. No profiled or traced calls.
2. **Synthetic**: [P2](overlap.md) static and length partitions with
   their matched sequential controls, inline, ten-worker pool and
   Metal-first. 8,192 × 2 kb, fresh seeds 0x2901/0x2905/0x2913 at
   1/5/13% edits respectively. Fourth cell replaces every sixteenth
   5% candidate starting at zero with the P2 insertion. Separate cells;
   static 5% primary. Require both owners for overlap, wins against
   corresponding sequential, inline, pool and Metal-first, real GPU
   completions. No reuse of development timings.
3. **Independent mixed all-score**: new chr5–6 loci, not new chromosomes.
   Exclude all earlier panels in both assemblies including flanks. Use
   the locked maize-gaps mixed sampling rules with a fresh hash salt
   `wk29-gap-v1`, 2,048 pairs, no selection by interior event, cost,
   length difference or timing. Separately draw up to 64 enriched
   6,001–10,000 bp differences after mixed; report high excess costs
   (cost minus absolute difference ≥200) without post-selection. No
   enriched vote in mixed. Same eleven arms and requirements as the
   [mixed regression](WK29.md); primary ten-worker excess pool.
4. Published mixed excess regression, unchanged.
5. [P5 regression](selective-screen.md) on all nine published chr5–6
   cells, unchanged; offline arms are ineligible. No confirmation claim.

Identical ordered inputs in both processes. Do not combine weights,
rounds, devices, or output contracts. Each cell uses two warmups then
ten paired trials, rotate every two and reverse odd trials. Time all
work through assembly including transfers and recovery. Keep every
outlier. Report cold setup separately, median, max (nearest-rank p95),
throughput, work counts, paired wins and losses, peak process RSS
(1 GiB cap). Two-bit Metal 64 lanes, one pair per group, inclusive 288
except ranking. All-score admission ≤8,192 pairs, ≤40 Mi bases. No
device error fallback; verify raw statuses and ordered exact results.
Zero disagreements mandatory, including warmups. Use strict >1.05 in
≥8/10 pairs in **both** rounds per comparator; reciprocal for losses.
One repeatable loss to a required comparator rejects that candidate,
otherwise require every win or mark inconclusive. Ineligible stability
or missing measurements mean untested. Retain failed controls, do not
cherry-pick replacements. Keep explicit backend choices. NVIDIA/AMD
unavailable; [WK27](https://github.com/maize-genetics/wavekernel/issues/37)
does not gate M5.
