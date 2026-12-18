# Maize long-gap prescreen: pre-score protocol v1

This is a score-only experiment. Neither an AnchorWave block nor an EDTA
annotation establishes the optimal gap, biological breakpoints or ancestry.
The sampling unit is a new locus, not a reversed pair or a timing trial.

## Freeze inputs before scoring

From the repository root, use the [WK03](../../../docs/handoffs/epic-1/WK03.md)
and [WK16](../../../docs/handoffs/epic-2/WK16.md) external caches. Check all five
assembly hashes, EDTA, Dryad 265581 and the 24 consumed members against
[the WK24 source lock](../maize-v3/panel/sources.tsv). No download or scoring
in [the generator](../../../tools/maize_gaps.py). On a fresh checkout:

```sh
python3 -B tools/maize_gaps.py "${TMPDIR:-/tmp}/wavekernel-wk03" --out runs/gaps-replay
diff -qr testdata/golden/maize-gaps/panel runs/gaps-replay
python3 -B tools/check_maize_gaps.py --with-data
```

Both output directories must be new or empty. `--data` defaults to `data/maize-gaps`.
Keep bases outside Git. The tracked rows give exact assembly spans,
flanking sequences, founder-specific summary block IDs and base hashes.
The summary pins the ordered `id\tquery\tcandidate\n` inputs, including
the header and final newline. IDs restart at zero per cell.

- Split first: chr1–4 development, chr5–6 held-out evaluation. Exclude
  occupied intervals from WK03, WK16 and WK24 and previously selected
  loci in **both** assemblies, including flanks. No new chr7–10 loci.
- Convert summary coordinates from 1-based closed to zero-based half-open.
  Consider both structural insertion labels flanked by `alignable_region`.
  Nominate by absolute difference of block spans, retaining the 1-base
  opposite interval in that calculation. Place exterior 31-mers outside
  2 kb of B73 context on each side. For complex windows use a near-balanced
  `unalignable` block (300–4,000 bp on shorter side) or opposing insertions
  two blocks apart (first difference at least 288, total spans at most
  7 kb). Require net block difference at most 100 for complex nominations.
- Independently nominate 4 kb B73 windows starting at 5,000 + 10,000*i.
  For mixed require alignable exterior blocks but never select on interior
  events. For ordinary/repeat controls require one alignable block.
- Within founder, chromosome and nomination class, order by SHA-256 of
  `wk-gap-v1:{class}:{founder}:{chrom}:{start}:{end}`. Take prefixes
  of 1,400 mixed, 400 control and 120 per other class. Counts start at
  these prefixes. Try moving each anchor inward by 0, 47, 94 or 141 bases.
  Require a unique exact forward match and no reverse hit in each local
  block-clipped ±1,024 bp band (founder position estimated from the block
  edge facing the interior). This is local, not genome-wide uniqueness.
- Exclude anchors from scoring. Keep ACGT interiors without padding;
  founder length 1,000–14,000. Bin insertion cases by **observed** absolute
  length difference 50–287, 288–999, 1,000–3,999, 4,000–6,000, 6,001–10,000.
  Complex and control differences must be ≤100. Repeat means one B73 EDTA
  feature other than a target-site duplication covers ≥80% of the query.
  Ordinary means the criterion was not met, not absence of repeats.
- Select in hash order, mixed first, up to 2,048 mixed and 64 in each
  other cell per split. Record shortfalls; never duplicate or fill from a
  different split. A mixed batch still has ascertainment bias from the
  anchor and size filters. Report cells separately; no deployment weights.

## Frozen scoring rules

The input lock is [panel/SHA256SUMS](panel/SHA256SUMS). The development
coverage check (`cargo test --locked --release --lib development_coverage
-- --ignored --nocapture`) lost at most 2.51 percentage points of covered
query bases to masking in any screened cell. Only 2 of 1,930 masked mixed
chains were weak. Retain strict uniqueness; no low-copy rescue. Never
pass class, coordinate, annotation, ID or oracle to the routing rule.

1. Controls: inline and ten-worker WFA2, all pairs on two-bit Metal
   S=288 with four-worker recovery, and unchanged WK23 `sketch_route`.
2. `length_bypass`: if `d = |len(query) - len(candidate)| >= 288`, score
   on the ten-worker pool. Otherwise submit to Metal. `unmasked` and
   `masked` apply this same rule first. All three score CPU assignments
   before Metal and recover only raw misses using the same four workers.
3. For those still eligible, index every 16th forward query 21-mer.
   Masked counts **all** starts on both sides, ignoring words repeated
   on either side. Chain matching coordinate pairs with a strict longest
   increasing subsequence, capped at 4,096 hits per pair. On overflow
   or weak evidence keep the length decision. A run is three anchors
   within 256 query bases and ±8 diagonal units of the middle one.
   Route to CPU for a shift ≥144 between adjacent supported runs, or
   <40% query coverage with supported first and last triples in opposite
   end quarters. Coverage counts the union of query anchor intervals.
   These are heuristics for dispatch, never lower bounds.
4. `certified_pool` and `certified_metal`: only when d>0, test if the
   shorter string is a matching prefix and nonoverlapping matching suffix
   of the longer. Cost d+1 follows from attaining the global lower bound.
   Send all other pairs to the pool or length-bypass path respectively.
   Certificates are CPU-owned and never counted as GPU completions.
5. After the trials, independently chain **all** pairs with strict masking.
   For the largest supported shift ≥50 with nonoverlapping anchors, extend
   the left match toward the right anchor until mismatch or the shorter
   bridge ends. Force one gap of the shift length, score both full outer
   pieces with inline WFA2 and add the gap cost. Bounds record zero-based
   `[pair_index, query_cut, candidate_cut, query_skip, candidate_skip, cost]`.
   This single timed diagnostic is not a score arm. It includes scanning
   non-proposals, but not full fallback for them. No speed claim from it.

Use one release binary and the [WK21](../../../docs/handoffs/epic-3/WK21.md)
stability controls (three independent initial/sustained launches), then
two [WK22](../../../docs/handoffs/epic-3/WK22.md) evaluation launches. Rest for
at least five idle minutes before each. Two warmups, ten paired trials,
rotate every two and reverse odd trials. Check the ordered oracle and all
raw statuses on every call. For each cell require comparator/candidate
>1.05 in ≥8 trials **in each launch**. Masking must beat length and
unmasked separately. GPU wins require real completions, stable controls
and beating all three CPU arms. No post-evaluation tuning or changes to
public scoring defaults.
