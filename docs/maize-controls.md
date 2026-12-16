# Maize controls v1

This is a **pre-scoring protocol**, not a panel or a validation result. WK03
must verify the inputs, generate the panel twice and freeze identical artifacts
before any alignment scoring or tuning. Do not use costs, timings, backend
limits or observed wins to choose, replace or exclude a window.

## Population and split

Use the [MaizeGDB NAM assemblies](https://maizegdb.org/NAM_project): B73 v5
as query, Oh43 v1 and CML247 v1 as founders. Pin the exact FASTAs, chromosome
name maps and the [published AnchorWave summaries](https://doi.org/10.5061/dryad.5qfttdz9t)
(`summarised_AnchorWave_Regions.tar.gz`) by SHA-256. The summaries nominate
regions only. They do not establish endpoints or expected scores.

For each B73 chromosome 1–10 take ten disjoint 150 bp and ten disjoint
1,000 bp interiors, shared across both founders. Target: 200 B73 loci,
400 locus–founder comparisons. Chromosomes 1–8 are development (160 loci).
Chromosomes 9–10 are holdout (40 loci). Preparation and integrity checks may
read both splits; no holdout scoring, parity runs, benchmarking, parameter
selection or exploration before WK08. Never borrow across splits or strata.

## Coordinates and eligibility

1. Use zero-based, half-open forward assembly coordinates in bases. Record
   the source conventions and conversion to this convention in WK03.
   Uppercase FASTA sequence for extraction, retaining all scaffolds for
   uniqueness checks. Reject uncertain builds, chromosome aliases, coordinate
   conversions or out-of-bounds intervals. Unverifiable sources make the
   biological evaluation incomplete.
2. For length `L` enumerate B73 starts `s = 100 * n` for integers `n >= 1`
   where the full span `[s-31, s+L+31)` fits the chromosome. Require that
   in each founder's summary exactly one corresponding region contains
   this full B73 span, maps to the same numbered chromosome and has known
   orientation. Collapse identical region records before checking ambiguity.
   Reject any non-ACGT base in the full span.
3. Use the **two separate** B73 31-mers immediately outside `[s,s+L)`.
   For each flank in each of the three entire assemblies, count all exact,
   overlapping occurrences of that word or its reverse complement on every
   sequence, including unplaced contigs. Require exactly one hit per flank
   per assembly, at the expected B73 coordinates and within the nominated
   founder region. No mismatches or ambiguous-base matches.
4. In each founder, require two nonoverlapping hits on the same strand
   consistent with the summary. For forward hits with left/right starts
   `a,b`, take `[a+31,b)`; for reverse hits take `[b+31,a)` and reverse
   complement the interior. Reject inverted order, empty interiors and
   non-ACGT bases. Store coordinates on the forward assembly even for `-`.
   Exclude both flanks from all scores. Preserve natural lengths; no trimming,
   padding, realignment or search for a better endpoint.
5. Require disjoint **full spans including both anchors** in each of the
   three assemblies, across lengths as well as within lengths. Touching
   half-open intervals are disjoint. Resolve conflicts by selection order
   below, never by sequence similarity.

## Deterministic selection and negative controls

Seed: `wavekernel-maize-v1`. Visit chromosomes in numeric order and lengths
in order `150`, `1000`. The locus ID is `B73v5:<chr>:<s>:<L>` (decimal
integers without padding). Within each stratum visit starts by ascending
SHA-256 of UTF-8 `wavekernel-maize-v1|<locus_id>` without a newline, breaking
digest ties by numeric start. This order does not depend on FASTA or archive
record order.

For each stratum, start an empty waiting list. Skip failed eligibility checks
and spans overlapping any committed locus. For each new eligible locus `Y`,
look for the **earliest** waiting locus `X` disjoint from `Y` in all three
assemblies and satisfying the following for **each founder independently**:

- Consider the two B73 interiors and the two oriented interiors from that
  founder. Across these four sequences, require `max(length) - min(length)
  <= floor(L/20)` (7 or 50 bp).
- Require `max(GC) - min(GC) <= 0.05` across the same four sequences, where
  GC is `(G+C)/length`. Compare exact fractions by cross multiplication;
  the boundary is inclusive. This is five percentage points, not five
  percent of the query GC.

If none matches, append `Y` to the list. Otherwise commit `X,Y` together.
Remove `X` and all waiting spans conflicting with either committed locus.
For each founder, query `X` gets that founder's `X` as its positive and that
founder's `Y` as decoy; query `Y` gets the reciprocal comparison. Never use
B73 as a candidate or a locus as its own decoy. Natural sequence equality
at distinct loci is not grounds for exclusion. Each candidate serves once
in each role; reciprocal comparisons are not independent replicates.

Stop at five pairs per stratum or exhaustion. Record unmatched waiting loci
separately from unvisited starts. Do not backtrack, relax tolerances, change
the seed or fill a shortfall from another chromosome. This panel measures
discrimination in matchable, uniquely anchored windows, not all maize DNA.

## Frozen artifacts for WK03

Store small artifacts in `testdata/golden/maize/`. Use UTF-8 TSV with the
specified headers, LF endings, no quoting or embedded tabs/newlines, decimal
integers and lowercase hexadecimal SHA-256. Keep assemblies outside git.

- `sources.tsv`: `source_id, build, url, sha256, member, coordinate_convention`.
  Identify each FASTA, archive and region/annotation member; use `.` for no
  member. Include chromosome-name mappings and exact regeneration commands,
  tool versions and generator revision in an accompanying README.
- `manifest.tsv`: one row per query and founder in the primary panel. Header
  (shown on one line, **tab** separated):

```tsv
seed	split	locus_id	decoy_id	length_bp	chr	b73_source	b73_contig	b73_start	b73_end	query	query_sha256	founder	founder_source	founder_contig	founder_start	founder_end	strand	candidate	candidate_sha256	region_id
```

`split` is `development` or `holdout`; `length_bp` is B73 length. Source
columns reference `sources.tsv`. `region_id` identifies the nomination record
in the corresponding founder summary. Coordinates are interior endpoints.
`query` and `candidate` are uppercase, query-oriented strings, hashed as
ASCII without a newline. `strand` is `+` or `-` for the founder. The unique
key is `(locus_id, founder)`. Resolve the decoy by `(decoy_id, founder)` in
this same manifest, using its `candidate`, not its B73 query. Require a
reciprocal link, identical chromosome, length and split, and consistent
query data across the two founder rows. Sort by numeric chromosome, B73
length, B73 start, then founder name in ASCII order.

- `exclusions.tsv`: `split, chr, length_bp, reason, count`. Count each start
  once, using the first failing step above: `region`, `ambiguous_b73`,
  `flank`, `orientation`, `interior`, `overlap`, `unmatched`, or `unvisited`.
  Check that committed loci plus these counts reconcile to the grid size.
- `SHA256SUMS`: digest and relative path for each frozen input artifact,
  including the manifest, source list, exclusions, preparation README and
  any challenge files. Verify against independently regenerated artifacts,
  rechecking quotas, links, disjointness, orientation and tolerances. Missing
  or unverifiable data are incomplete, not synthetic replacements.

## Held-out decision (WK08 only)

Freeze the GPU limit and finish development parity checks before opening the
holdout. For each query and founder compute the signed margin
`cost(query, decoy) - cost(query, same)` using exact global costs and signed
arithmetic. Positive is a strict win, zero a tie, negative a loss. Record all
margins, counts and fallback use. Never count an unresolved result as a loss
or drop it from the denominator.

Evaluate these four cells separately, each with ten queries from chromosome 9
and ten from chromosome 10:

- Oh43 v1 × 150 bp: at least 18 strict wins out of 20.
- Oh43 v1 × 1,000 bp: at least 18 strict wins out of 20.
- CML247 v1 × 150 bp: at least 18 strict wins out of 20.
- CML247 v1 × 1,000 bp: at least 18 strict wins out of 20.

This requires 80 comparisons (160 pair costs) for 40 held-out queries.
Missing, duplicate, invalid or unresolved comparisons make the affected cell
and the overall decision **inconclusive**. Otherwise pass only if all four
cells pass; report any complete cell below threshold as a failure. No pooling,
tie breaking, post-score exclusions or resampling.

Report separate, descriptive challenge sets for repeat-rich windows, annotated
transposable-element presence/absence and similar duplicated loci. Use
independent annotations, not costs, and freeze their sources, labels,
coordinates, selection rules and candidate sequences before scoring. Keep
these additional loci disjoint from the primary panel and respect the same
split. Report missing classes, ties, losses, margins and fallback separately;
never add them to the four denominators. Self-pair and natural single-edit
checks are development correctness controls only. None of these comparisons
establishes ancestry or calls a haplotype.
