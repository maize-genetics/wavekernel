# P1 · Why four maize pairs dominate scoring

December 18, 2026 · Development only · [Assignment](wavekernel-epic-6-handoff.md#p1) ·
[All 16 strict loci](P1-loci-01/strict.tsv) · [1 kb windows](P1-loci-01/windows.tsv) ·
[Chain checks](P1-chains.tsv) · [Worker trials](P1-workers-01.jsonl)

**IDs 11, 9, 6 and 10 took 4.748242 of 4.791181 s (99.1038%)** in the
original cold, one-worker scoring observations. IDs 11 and 9 have many
substitutions; IDs 6 and 10 have large net length differences plus thousands
of gap openings. Net length alone misses both patterns. In a new scaling
pilot ID 11 was the last job at both four and ten workers. Forcing *all*
the plotted anchors would exclude every optimum on three of the four pairs.

## Reproduction and scope

`main` matched `567b75f7096edd1900fcb6b2265b46e1aef55544`; no intervening
commits or tracked edits at start. The supplied handoff was untracked.
The [original evidence](../epic-5/P6-maize.jsonl) and local
`runs/p6-dev-cpu-01/evidence.jsonl` were byte-identical. Replayed all 28
raw CIGARs against the verified local pairs, including the original digests,
order, metadata, global endpoints and costs. No replacement timings in the
locus tables. No new loci, evaluation scores, reservations, edits to prior
evidence, production routing changes or GPU measurements.

- [Strict](P1-loci-01/strict.tsv): 16 × 100,000 bp B73 queries, partners
  ≤100,000 bp. Summed checked path time 5.983122 s. Median score time
  0.06046 ms versus maximum 1,633.06 ms.
- [Short](P1-loci-01/short.tsv): eight 92,500 bp queries, 0.802878 s score,
  0.955139 s path. IDs 16 and 22 have 18,050 and 15,052 cost units from
  opposing gaps, respectively, despite just 128 and 67 mismatches.
- [Oversize](P1-loci-01/oversize.tsv): four 100,000 bp queries, partners
  100,002–108,747 bp. 4.827013 s score, 5.473728 s path. IDs 24 and 27
  dominate here. Neither diagnostic stratum enters the strict denominator.

Only IDs 11 and 12 pass the experimental 2,000–10,000 bp length rule;
only 12 also has excess ≤640. Its entire score time is **0.8751%** of the
strict sum. This is a retrospective opportunity estimate, not a routing
rule. In the separate [P6 matched batch](../epic-5/P6-comparison.jsonl)
the median paired plain/unmasked ratio was 1.0089× with 0/10 wins above
1.05×. Keep intact WFA2 for scores and checked BiWFA for paths.

## What the checked paths show

Each ID links to a full dot plot and a close-up of the largest single
CIGAR diagonal step. B73 is the query (y); the founder is the reference (x).
For each row, `q − c = I − D`, `cost = X + I + D + G` and
`excess = X + opposing + G`, with `opposing = 2 min(I,D)`. `X`, `I`, `D`
count bases, `G` counts maximal gap runs, including terminal ones. All
identities held on all 28 paths.

- **[11 · CML247](P1-loci-01/locus-11.svg)** — 1,633.06 ms. Cost 40,963 =
  8,428 net + 25,029 substitutions + 3,556 opposing + 3,950 openings.
  No insertion exceeds 34 bp. Of 100 windows, 53 have no shared sampled
  start. The largest anchor-free query interval is 30,976 bp.
- **[9 · B97](P1-loci-01/locus-9.svg)** — 1,106.49 ms. Cost 33,598 =
  1,199 net + 19,286 substitutions + 10,518 opposing + 2,595 openings.
  The 4,172 bp deletion implies at least 5,371 inserted bases; observed
  6,458 inserted and 5,259 deleted. A small net difference conceals both.
- **[6 · Oh43](P1-loci-01/locus-6.svg)** — 1,105.92 ms. Cost 33,901 =
  22,600 net + 8,062 substitutions + 708 opposing + 2,531 openings.
  One 5,441 bp insertion accounts for less than a quarter of 22,954
  inserted bases. Its cost and time are close to 9 despite different paths.
- **[10 · B97](P1-loci-01/locus-10.svg)** — 902.78 ms. Cost 30,429 =
  23,128 net + 5,155 substitutions + 178 opposing + 1,968 openings.
  There are 85 gaps ≥50 bp, but the largest is only 558 bp. There is also
  a 22,527 bp exact run.
- **[12 · CML247, contrast](P1-loci-01/locus-12.svg)** — 41.93 ms.
  Cost 7,998 = 7,794 net + 158 substitutions + 28 opposing + 18 openings.
  A single 7,736 bp insertion accounts for nearly the full difference;
  only three windows lack a shared sampled start. Despite similar net
  lengths, 11 took 38.95× as long.

An exact wavefront search must reach the winning cost. More score levels
can also mean wider fronts. As a **proxy** only, cold score ns divided by
cost² is 0.962–0.981 for the four expensive cases. This is consistent with
cost-dependent search work; it is not a measurement of cells, widths, or time
per operation. Neither the paths nor the timings establish a biological cause.

## Can the plotted matches be forced?

**No, not as a general rule.** [The strict chain audit](P1-chains.tsv)
uses the exact forward anchors from the plots. Consider only alignments
forced through every disjoint 21 bp anchor. Each intervening segment,
including the two ends, has fixed lengths. If they differ by `d > 0`, that
segment must incur at least `d` gap bases and one opening. Exact anchors
separate the runs, so these charges add **only within this constrained
family**. This sum is not a lower bound on the unconstrained optimum.

Even before substitutions, the required charges are **54,300 > 33,901**
on 6, **58,308 > 33,598** on 9 and **100,828 > 40,963** on 11.
Thus the full chains cannot be optimal there, independent of traceback
ties. On 10 (27,449 ≤ 30,429) and 12 (7,829 ≤ 7,998) the test is
inconclusive. `on_path` counts anchors fully contained in a checked `=`
run on the same diagonal. A missing anchor on one optimal path alone
does not rule out a tie. The chain is a diagnostic, not an alignment.

**P2 target:** first test whether a sequence-only predictor can put the
limiting job on a worker sooner. Include feature time, restore order and
compare with ordinary and length-only scheduling on all 16. For candidate
paths, measure `U − optimum`, proof, fallback and net batch time, especially
on 6/9/11. Test misleading anchors before optimizing. Do not promote a
forced chain, infer an optimum from its segment bounds, or consult pilot
answers at routing time.

## New work measurements

[P1-workers-01](P1-workers-01.jsonl) used Apple M5, 24 GiB, AC, low-power
off, rustc 1.96.1, locked WFA2 2.3.5, release. Three fresh-process cold
calls per count in order `1,4,10 / 4,10,1 / 10,1,4`, then one separate
instrumented pass at 4 and 10. Same ordered 16 pairs (3,135,963 input
bases), no heuristic cutoff. Times cover in-memory `CpuScorer` batch calls;
exclude TSV load, scorer setup, independent oracle comparison and output.
All 176 returned ordered scores agreed, zero errors or recoveries. The
60 s watchdog and post-exit 1 GiB RSS threshold applied per child; maximum
observed 48.31 MiB. No rested attestation or qualifying speedup claim.

- **1 worker:** 4,618.64 ms median, 4,606.69–4,625.97 ms. Inline, worker
  0 finishes ID 15 by input order.
- **4 workers:** 1,800.02 ms median, 1,798.46–1,856.16 ms (2.57× ratio
  of medians). In the trace, worker 3 ran 12 before 11. ID 11 started
  at 48.07 ms and finished last at 1,811.71 ms.
- **10 workers:** 1,776.91 ms median, 1,776.54–1,786.07 ms (2.60×).
  Worker 3 started 11 at 0.12 ms and finished last at 1,781.91 ms.

The old fixed-time illustration gives `4.791181 / 1.633058 ≈ 2.93×`
if jobs are indivisible. Actual task durations vary with concurrency. In
the four-worker trace even eliminating all of 11's start delay would save
at most 48 ms with other durations fixed. Ten workers left virtually no
such delay. A 5% throughput win would require more than this in either
trace. Three development trials do not establish a four-vs-ten preference.

[P1-loci-01](P1-loci-01/evidence.json) is a separate single-pass Python
diagnostic, not native production overhead. Summed across strict pairs:
584.98 ms indexing both sides, 36.22 ms matching/counting, 13.44 ms chaining,
42.00 ms independent base-level CIGAR validation. Those clocks exclude file
I/O, EDTA, rendering and report generation. Do not add them to the earlier
pilot or treat Python extraction time as the cost of the Rust sampler.

## Reading the exports

- Locus rows preserve input order. `q,c` are lengths; `q0,q1,c0,c1` are
  original zero-based half-open assembly coordinates on `chrom`, forward.
  `score_ms,path_ms,peak_mib` are original per-process observations.
  `ge50,ge500,ge5000` are cumulative descriptive bins across both gap
  types. `slide_left/right` require an adjacent exact match and equal
  exchanged bases, as in P6. `shiftable` counts each locally movable gap
  once, not the number of alternative optimal paths.
- The 2,744 [windows](P1-loci-01/windows.tsv) use original B73 coordinates;
  the final short window is 500 bp. Divide `exact` and `seeds` by window
  width for exact coverage and selected starts per bp. `I` is split across
  windows; a `D` goes to the window containing the next query base, right
  at an internal edge, last at the end. `shared` counts sampled query
  starts with a hit, `multi` those repeated on either side, `hits` all
  corresponding position pairs. `low2` counts full forward 21-mer starts
  containing ≤2 distinct bases, a descriptive low-complexity proxy.
- Verified the pinned B73 FASTA and EDTA GFF3 hashes and all 28 query
  slices. `edta_bp` counts the union of overlapping non-target-site-duplication
  features on `B73_chrN`, converting GFF `[start,end]` to `[start−1,end)`.
  `edta_I` counts overlap with query-only path bases. Respectively 94.2%,
  88.8%, 86.9%, 85.7% and 100% of inserted bases overlap on 6/9/10/11/12;
  even the identical ID 4 has 86.7% whole-query overlap. No founder
  projection, TE event, structural variant or unique breakpoint is implied.
- Plots use local bp and equal scales on both axes within each view.
  [Sampler and renderer](../../../tools/wk_long_dots.py) mirror Rust's
  forward 42-bit encoding and wrapping 1/32 selector. All occurrences of
  a selected key are counted; verify the bases of every plotted hit.
  Separate 4,096-hit display budgets for unique and repeated layers;
  **zero** sampled hits discarded. Coincident pixels share a dot.
  The dashed chain connects centers of two-sided unique hits: increasing
  candidate-start subsequence in query order, then greedy non-overlap on
  both axes. Connectors are not verified matches. `anchor_bp` counts only
  disjoint anchor bases; `uncovered_q,c` and `max_jump` include the ends.

## Reproduce from the repository root

Offline (no assembly, native build or GPU; verifies exported summaries,
not CIGAR bases):

```sh
p=docs/handoffs/epic-6
python3 -B tools/wk_long_loci.py compact
python3 -B tools/wk_long_loci.py replay "$p/P1-loci-01"
python3 -B tools/wk_long_workers.py replay "$p/P1-workers-01.jsonl"
python3 -B tools/test_wk_long_loci.py
```

Desktop (existing P6 inputs/run, WK03 cache; fresh names only):

```sh
p=docs/handoffs/epic-6
tag=$(date +%Y%m%d-%H%M%S)
python3 -B tools/wk_long_panel.py check --with-data
python3 -B tools/wk_long_maize.py replay runs/p6-dev-cpu-01
python3 -B tools/wk_long_loci.py full "$p/P1-loci-$tag" --cache "${TMPDIR:-/tmp}/wavekernel-wk03"
python3 -B tools/wk_long_loci.py chains "$p/P1-chains-$tag.tsv"
cmp "$p/P1-chains.tsv" "$p/P1-chains-$tag.tsv"
python3 -B tools/wk_long_workers.py run "$p/P1-workers-$tag.jsonl"
```

[Locus replay](../../../tools/wk_long_loci.py) · [Worker driver](../../../tools/wk_long_workers.py) ·
[Test-only trace entry](../../../src/cpu/diagnostic.rs) · [Regression tests](../../../tools/test_wk_long_loci.py).
The worker run records the binary, lock, input and source patch digests,
host, order, raw timings and per-task outcomes. The locus run records file
digests and diagnostic clocks; the separate `chains` audit was added after
the initial export. Both run IDs refer to development measurements only.

Passed: P6 panel checks with and without data, compact and raw path replay,
matched comparison and all three P7 compact replays, 128 `test_wk_long*`
and nine path tests, default Cargo tests, release `wfa2` library/reference/
`wk_long` tests, `cpu_path`, formatting, all-feature/all-target Clippy and
`git diff --check`. Host metadata needed macOS system-query access outside
the sandbox. No outstanding P1 data gaps. P2 certification, the P3 CLI,
external benchmarks, evaluation and device work were not run in this phase.
