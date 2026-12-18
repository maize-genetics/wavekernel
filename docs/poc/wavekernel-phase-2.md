# WaveKernel phase 2: backend recommendation

**Apple M5: keep explicit backend choices.** For the measured mix,
use ten-worker WFA2. Use inline WFA2 for singletons and the small,
cheap short batches tested in [WK19](../handoffs/epic-2/WK19.md). Do not
enable automatic selection. This recommendation is for warm, exact,
score-only batches on one 10-core, 24 GiB M5, not all Apple silicon.

## Why the Metal win does not imply a routing rule

At 8,192 pairs of length 2 kb with 5% synthetic edits, two-bit Metal
beat ten workers by more than 5% in 8/10 and 9/10 fresh paired trials.
This was the smallest **tested** repeatable win over that pool in
WK19's narrow comparison; 2,048 was inconclusive. At 8,192 the
medians were 21.48 and 20.09 ms on Metal versus 24.97 and 24.98 ms
on CPU. No pair needed recovery. This is worth retesting for a known,
stable workload. It is not a general crossover: [WK15](../handoffs/epic-2/WK15.md)
found no confirmed win across its broader CPU sweep and independent
replay, including this shape.

At the same size and length, the pool won every trial at both 1% and
13%. The first had zero misses, the second about 77% recovery. Edit
rate was an experiment label, not available to the router. A rule
using batch size and query lengths sent all three to Metal.

Across eleven batches, the pool took **208 / 207 ms** versus
**333 / 322 ms** for the timed policy. The paired pool/policy ratios
were 0.623 and 0.638; the pool won 10/10 both rounds. The deliberate
high-recovery stress case accounts for most of the gap. This rejects
the tested policy, not every possible mix. All 880 timed records
agreed with WFA2. Peak process RSS was 216 MB with all engines present.
See [WK19](../handoffs/epic-2/WK19.md) for quartiles, misses, costs, route
reasons, commands and [per-batch results](../handoffs/evidence/WK19-results.tsv).

## What to retain

- [WK09](../handoffs/epic-2/WK09.md) attributed about 91% of the profiled
  1 kb, 5% control latency to the compute pass. [WK10](../handoffs/epic-2/WK10.md)
  found no consistent reason to replace 64 lanes.
- [WK11](../handoffs/epic-2/WK11.md) reduced that workload below the original
  13.02 ms target with S=128. [WK12](../handoffs/epic-2/WK12.md) independently
  reached 8.23 / 7.44 ms with two-bit encoding at S=288. Keep two-bit
  for comparisons. Neither experiment tested the combination or proved
  a win over a contemporaneous ten-worker pool.
- [WK13](../handoffs/epic-2/WK13.md) supports four pairs per group for a narrow
  short workload at S=32. [WK14](../handoffs/epic-2/WK14.md) supports depth
  two for some streams, at a cost in tail latency and buffers. Keep
  one pair and synchronous calls for the latency comparison.
- [WK15](../handoffs/epic-2/WK15.md) confirmed wins over **four** workers
  at 8,192 × 1 kb (10%), 8,192 × 2 kb (5%) and 32,768 × 1 kb (5%).
  Four workers alone were not a competitive baseline for those cells.
- [WK16](../handoffs/epic-2/WK16.md) favored ten workers in all three
  performance mixtures. Separately, at matched evaluation loci,
  founder ties fell from 35/48 to 16/48 with longer windows. All 96
  long decoys needed recovery. This is not ancestry truth; verified
  similar duplicates remain untested. These results did not train
  the router or enter the WK19 timing mix.

## Evidence gaps

[WK17](https://github.com/maize-genetics/wavekernel/issues/26) Vulkan
validation and [WK18](https://github.com/maize-genetics/wavekernel/issues/27)
same-host CUDA comparisons are pending. NVIDIA and AMD remain
unclassified. Repeat parity and calibrate on each machine before a
separate evaluation. Missing hardware is not a CPU win.
