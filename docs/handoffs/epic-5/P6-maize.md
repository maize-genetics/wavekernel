# Epic 5 P6 · Independent maize loci: development pilot

**18 December 2026 · Development tested, confirmation pending.** All 16
primary pairs and 12 separately drawn diagnostics returned an exact global
score and a replayable full path. Four primary pairs took 99.1% of score
time. Keep inline WFA2 as the control. This pilot did not compare routes,
measure a speedup or change defaults. All 28 chr1–4 loci are consumed for
development. No new chr5–6 panel has been selected or scored; chr7–10 stay
reserved.

Offline from the repository root, Python 3.9+, no external data or Metal:

```sh
python3 -B tools/wk_long_maize.py replay docs/handoffs/epic-5/P6-maize.jsonl
```

The [compact evidence](P6-maize.jsonl) and [ordered manifest](P6-development/manifest.tsv)
join on zero-based ID. Replay verifies the panel and prior locks, ordering,
input digests, measured stages, resource bounds, endpoint and score agreement
and the ordered cost regression hash. It reports each founder within each
stratum and every locus. It cannot verify base identities in a CIGAR without
the local raw logs and bases. See below for full replay.

## What the caller got

One release process per locus, one inline worker, one first score then one
first checked owned BiWFA result. Times below are **medians across distinct
loci**, not repeated trials. Score and path are separate API times in ms;
neither includes input, setup, serialization or the independent Python check.
RSS is the maximum of the combined worker processes, not memory per API.
Every row had 100% completion and path validity. No GPU or capped search,
so no recovery or candidate wins to report.

| B73 / partner rule | Founder | n | Cost | Excess | Score ms | Path ms | Peak MiB |
|---|---|---:|---:|---:|---:|---:|---:|
| 100 kb / ≤100 kb | all | 16 | 193.5 | 163.5 | 0.0605 | 0.2094 | 27.97 |
| | B97 | 4 | 15,216 | 3,652 | 451.399 | 534.850 | 23.14 |
| | Ki11 | 3 | 166 | 161 | 0.057 | 0.191 | 4.73 |
| | CML247 | 4 | 4,425.5 | 199 | 21.247 | 22.465 | 27.97 |
| | Oh43 | 5 | 203 | 155 | 0.063 | 0.211 | 22.89 |
| 92.5 kb / ≤100 kb | all | 8 | 2,349.5 | 201 | 8.931 | 7.793 | 16.56 |
| | B97 | 3 | 4,411 | 238 | 17.762 | 15.299 | 16.56 |
| | Ki11 | 2 | 4,074 | 487.5 | 28.755 | 25.521 | 10.69 |
| | CML247 | 2 | 9,395 | 9,147.5 | 161.293 | 160.863 | 14.67 |
| | Oh43 | 1 | 9 | 4 | 0.016 | 0.080 | 3.58 |
| 100 kb / (100,110] kb | all | 4 | 22,176.5 | 20,056 | 991.455 | 1,108.632 | 34.27 |
| | B97 | 1 | 17 | 15 | 0.019 | 0.091 | 3.72 |
| | CML247 | 1 | 55,396 | 46,649 | 2,844.084 | 3,256.373 | 34.27 |
| | Oh43 | 2 | 22,176.5 | 20,056 | 991.455 | 1,108.632 | 32.23 |

No Ki11 oversize locus in the draw. Small, unbalanced groups do not support
ranking founders. The strict partners ranged from 76,872 to 100,000 bp,
the short-stratum partners from 88,327 to 99,549, and the four over-cap
partners from 100,002 to 108,747. No resizing or TE excision.

- Strict IDs 6, 9, 10 and 11 took 99.1% of the 4.791 s scoring and
  99.2% of the 5.983 s path time. ID 11 alone took 1.633 s / 2.094 s
  (cost 40,963, excess 32,535). Contrast ID 12: similar length difference
  (7,794 vs 8,428 bp), excess 204, 41.9 / 43.8 ms. IDs 4 and 13 (costs
  0 and 3) needed the P2 metadata verification call inside the path time.
- ID 9 differed by only 1,199 bp in length yet cost 33,598. Its longest
  gap consumed 4,172 founder bases at query/candidate offsets 6,707/6,709.
  ID 6's longest consumed 5,441 B73 bases at 1,918/1,918. Each can shift
  left one base across a match without changing cost. This test compares
  the two interchangeable bases on the gap-bearing sequence; it found a
  local alternative for 12 of 14 gapped strict paths. Lack of a one-base
  slide (e.g. ID 11's 669-base gap) does not prove uniqueness. These are
  alignment observations, not validated SVs, TE calls or haplotype labels.
- Short IDs 16 and 22 dominated that diagnostic; over-cap IDs 24 and 27
  accounted for nearly all of theirs. Do not pool strata or extrapolate
  to arbitrary windows. The endpoints here are forward, locally anchored
  and free of ambiguous interior bases; the objective is global, not local.

## Draw and exclusion audit

[Sampler](../../../tools/wk_long_panel.py) v1, salt
`wavekernel-epic5-p6-dev-v1`. [Summary and selection counts](P6-development/summary.json)
SHA-256 `16db10820ddc6d6464be3140699a04169bcfbbfbea3794ba052e9aace64f39a4`
locked before scoring. This binds the manifest, ordered local TSV, quotas,
prior ledger, and the [WK24 source lock](../../../testdata/golden/maize-v3/panel/sources.tsv)
via its pinned checksums. No missing files. Rechecked the five compressed
assemblies, B73 EDTA (inventory only), Dryad archive and all 24 chr1–6
summary members. Parsed continuous collinear block coordinates and checked
chromosome lengths against FASTA on chr1–4. The summary gives per-member
alignable counts; no evaluation sequence extraction was requested.

1. Rebuild [Epic 4's prior ledger](../../../tools/p1_panel.py) including
   WK03 primary and challenges, WK16, all WK24 splits including confirmation,
   all maize-gap cells and both WK29 cells. Add all 2,176 Epic 4 selections;
   later work through P5 added no independent spans. Merge nested, overlapping
   and touching ranges per assembly/chromosome with exterior flanks:
   20,339 intervals, 9,393 unordered gap-panel pair fingerprints. Older short
   windows cannot match a complete long pair. The summary pins the sorted
   ledger hash and counts. An independent sorted sweep checks new vs prior
   and new vs new on both assemblies.
2. For each founder × chr1–4 × B73 width (100,000 or independently ranked
   92,500), take the first 128 grid nominations ordered by SHA-256 of
   `salt:founder:chrom:start:end`. Start at `5000 + 10000*i`. Coordinates
   are zero-based half-open; B73 is query. The left anchor starts at
   `q0-31` / `c0-31` and the right at `q1` / `c1`. Both 31-mers must fit
   alignable exterior blocks. Use the original block-edge founder projection
   and block-clipped ±1,024 start bands, unique forward match and no reverse
   complement in either assembly. Use offset **zero** only: the short-panel
   inward retries would change the fixed width. Anchors are not scored.
3. First failed check wins. Of 4,096 nominations: 956 prior B73 overlaps,
   1,652 exterior failures, 514 absent anchors, 17 ambiguous anchors, 4
   non-ACGT anchors and 5 ambiguous interiors. No further founder conflicts
   or non-collinear hits. Among 948 intact candidates, 180 were outside
   all allowed length strata, 740 beyond quota and 28 selected. Zero new
   overlap or duplicate rejections before quotas filled. Draw in global
   hash order within strict, then short, then oversize. Reserve both flanked
   spans immediately; reject swapped and jointly reverse-complemented copies.
   No interior event, score or time filter. Counts before selection are
   nominations, not independent loci.
4. **Length bias:** of 432 intact 100 kb nominations, 210 partners were
   shorter, 20 equal and 202 longer (46.8% excluded by the strict cap).
   The over-cap diagnostic sampled only through 110 kb. Of 516 intact
   92.5 kb nominations, 237 were shorter, 20 equal and 259 longer, of
   which 105 exceeded 100 kb. Five of the eight selected short-stratum
   partners were longer. This stratum exposes a direction impossible in
   the strict draw, not an estimate of population frequencies.

## Reproduce and resume

Initial clean `main` at `04b58d64f6ef126efa37fac6263861c96ffc550c`
(151 files changed since reviewed `c3a04c5`). Apple M5, 24 GiB, macOS
26.6.2, Rust 1.96.1, WFA2 2.3.5, AC, low power off. **Not rested**;
part of the pilot overlapped the final regeneration. Feasibility only,
no warmups, paired trials or recommendation. One 60 s timeout and 1 GiB
peak RSS acceptance limit per isolated score+path process. Zero timeouts,
budget failures or validation failures. The [driver](../../../tools/wk_long_maize.py)
uses the [P1 process recorder](../../../tools/wk_long.py), which captures
the patch, Cargo lock, compiler, binary, host and power. The
[worker](../../../examples/wk_long/paths.rs) exports owned operations;
Python independently checks each base, both endpoints and the affine
cost. Raw CIGARs and logs remain in `runs/p6-dev-cpu-01`; raw bases in
`data/long-p6-dev`. The ordered cost regression hash was added after replay.

```sh
# Existing local inputs and raw evidence
python3 -B tools/wk_long_panel.py check --with-data
python3 -B tools/wk_long_maize.py replay runs/p6-dev-cpu-01

# Regenerate from the pinned WK03, data/wk16 and Dryad caches; fresh paths only
tag="p6-dev-$(date +%Y%m%d-%H%M%S)"
python3 -B tools/wk_long_panel.py generate "${TMPDIR:-/tmp}/wavekernel-wk03" \
  --panel "runs/$tag-panel" --data "data/$tag"
python3 -B tools/wk_long_maize.py smoke --out "runs/$tag-cpu" --data "data/$tag"
python3 -B tools/wk_long_maize.py replay "runs/$tag-cpu" --data "data/$tag"
```

The initial `/usr/bin/time -l` wrapper could not read sandboxed sysctl
after the draw; host/power capture also required normal host access.
Three fresh regenerations matched the same input and manifest locks.
Separate extraction RSS measured via child `ru_maxrss`: 5,213,323,264
bytes initially, 1,186,332,672 with shared buffers, then 739,196,928
with smaller chunks and a temporary eligible-pair spool under `data/`.
Only the final sampler met the 1 GiB target. This is preparation memory,
not scorer RSS.

Checks run from the root:

```sh
python3 -B tools/check_maize_gaps.py --with-data
python3 -B tools/wk29_panel.py check --with-data
python3 -B tools/p1_panel.py check
python3 -B tools/test_wk29_panel.py
python3 -B tools/test_wk_long.py
python3 -B tools/test_wk_paths.py
python3 -B tools/test_wk_long_maize.py
cargo test --locked
cargo test --locked --release --features wfa2 --lib --test reference
cargo test --locked --release --features wfa2 --example wk_long
cargo fmt --check
git diff --check
```

**Follow-up:** the [matched development comparison](P6-comparison.md)
found no >5% wins against intact WFA2 for P3 `cap640`, exact reduction or
P4 unmasked on either panel. Only strict IDs 11 and 12 and short IDs 17,
22 and 23 met the length gate. Strict IDs 6, 9 and 10 alone took 65.0%
of pilot score time and bypassed it. Keep the confirmation panel unfrozen.

**If confirmation proceeds:** budget the real tail before committing to
two rested rounds. Add this manifest to
the prior ledger, choose a new salt, freeze the candidate, binary, timing
plan and fresh chr5–6 inputs, drawing 64 mixed first and up to 16 each
long-difference, repeat-rich and compensating challenges separately.
Record shortfalls, never backfill from development, and mark confirmation
consumed on the first score even if interrupted. The development-only
commands above cannot launch that evaluation.
