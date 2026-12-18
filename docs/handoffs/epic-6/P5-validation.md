# P5 · Development validation and reservation ledger

December 18, 2026 · [Assignment](wavekernel-epic-6-handoff.md#p5) ·
[CLI evidence](P5-cli-01.jsonl) · [Unscored development ledger](P5-development-01.jsonl)

**Development checks passed. Independent confirmation is unlaunched.**
The CLI returned all 28 historical costs and 28 valid paths. A separate
chr1–4 rehearsal reserved 104 new development pairs without scoring them.
No chr5–6 evaluation panel was drawn, frozen or consumed. Chr7–10 remain
reserved. [P2](P2-anchors.md) did not establish a repeatable whole-batch
improvement, so there is no qualifying candidate.

## Reproduce

Offline from the checkout root, Python 3.9+. No assemblies or native build
needed. The first command reproduces selection and returns the extended
exclusions via `wk_long_reserve.replay()` for the next study. The second
checks the CLI results against the pinned historical vectors.

```sh
python3 -B tools/wk_long_reserve.py replay
python3 -B tools/wk_long_validate.py replay
python3 -B tools/test_wk_long_reserve.py
```

Compact replay checks decisions, counts, hashes, order and budgets. Raw
extraction, annotation overlap and CIGAR bases require the pinned local
inputs. For a fresh reproduction, use the WK03 cache, `data/wk16`, Dryad
archive, and `data/long-p6-dev` from [P6](../epic-5/P6-maize.md#reproduce-and-resume).
The CLI check also requires the release CPU build prerequisites and access
to the host power queries on macOS.

```sh
d=docs/handoffs/epic-6
tag=$(date +%Y%m%d-%H%M%S)
python3 -B tools/wk_long_reserve.py generate "${TMPDIR:-/tmp}/wavekernel-wk03" "$d/P5-development-$tag.jsonl"
python3 -B tools/wk_long_validate.py run "$d/P5-cli-$tag.jsonl"
```

These commands reproduce the same draw and the same 28 historical IDs,
not new sampling rounds. They refuse existing destinations. New raw
sequences are not exported. The sampler publishes a sealed file via a
temporary sibling and no-replace link. An interruption before publication
cannot expose a partial ledger. Two full extractions produced identical bytes,
SHA-256 `7bfec36688a504576fe17103a3ce945624b09f12a1e95706979c7ce70ed38749`.

## Historical CLI validation

[P4](P4-compare.md) measured whole batches. This [fresh run](../../../tools/wk_long_validate.py)
measures one pair per process, first score then checked path, both through
completed plain FASTA → TSV output. B73 is **query**, founder is reference,
forward strand, both endpoints fixed. IDs in FASTA names preserve the
original index; each one-pair CLI invocation starts at `pair_id=0`.
`--max-bases 100000` for strict and short, `110000` for oversize.

| Stratum | Pairs | Score median / p95 ms | Path median / p95 ms | Sum score / path s |
|---|---:|---:|---:|---:|
| Strict | 16 | 9.36 / 1,584.86 | 9.11 / 2,082.32 | 5.140 / 6.018 |
| Short | 8 | 17.10 / 408.84 | 14.93 / 571.72 | 0.864 / 1.011 |
| Oversize | 4 | 916.53 / 2,823.96 | 1,098.30 / 3,255.77 | 4.664 / 5.460 |

56/56 successful processes; **23.157 s** summed child wall time, peak
19.58 MiB. No lost IDs, score or endpoint mismatches, invalid CIGARs,
timeouts or optimization restarts. Python checked the operations against
both sequences outside the timer. The CLI retains internal missing-score
verification; it does not expose recheck counts. P4's direct control
observed rechecks on strict IDs 4 and 13. Nearest-rank p95 here is the
maximum across distinct loci, not a repeated latency estimate. The first
process (ID 0) took 196.6 ms; it is retained. Replay prints founder-by-
stratum medians, p95 and totals. These groups are too small and unbalanced
for founder rankings.

Apple M5, 24 GiB, AC, low-power mode off, no rest attestation. One worker,
locked release `wfa2`, rustc 1.96.1, same binary hash as P4. 60 s watchdog
and post-exit 1 GiB RSS acceptance threshold per child. The CLI header
records the starting revision `9228745`, source patch, binary and lockfile
hashes. Per-pair input hash covers ordered external ID and both base hashes.

## Development-only sampling rehearsal

[Sampler](../../../tools/wk_long_reserve.py) · [P6 extraction](../../../tools/wk_long_panel.py)
· [Tests](../../../tools/test_wk_long_reserve.py)

1. Rebuild the earlier exclusions, including already used chr5–6 regions.
   Add all 28 P6 pairs and both spans including 31 bp on each side.
   P1–P4 reused existing maize loci. Prior: 20,395 merged intervals,
   9,421 unordered pair fingerprints, ledger SHA-256
   `298e45d18c0b84a2f93b1a39c3f9bb3ba31cdbda0d2931b11afbc7b28857a362`.
2. Verify five assemblies, B73 EDTA, Dryad archive and the 16 development
   summary members. Check continuous block coordinates and FASTA lengths.
   Rank starts `5000 + 10000*i` by SHA-256 of
   `wavekernel-epic6-p5-development-v1:founder:chrom:start:end`.
   Take the first 64 starts at 100,000 bp and 16 at 92,500 bp per founder
   and chromosome. Record the first extraction failure or the intact
   candidate's endpoints, strand, flanking blocks/words and hashes.
   Lengths are `q1-q0` and `c1-c0` in zero-based half-open coordinates.
3. Use P6's unique exterior forward 31-mers, block-clipped ±1,024
   neighborhoods, no inward shifts. No clipping, masking or scoring the
   flanks. Reject ambiguous interiors. Select mixed before any targeted
   pool, then short, oversize, large, repeat, opposing. Within each pool
   use ascending rank, then nomination index. A selected pair leaves all
   later pools. Reserve both flanked spans immediately, reject swaps and
   joint reverse complements. A second sorted sweep checks all spans and
   fingerprints before merging touching ranges.
4. Mixed and challenges require 100 kb B73 and partner ≤100 kb. Large
   means absolute length difference ≥10 kb. Repeat requires ≥90% union
   coverage by pinned B73 EDTA features excluding target-site duplications.
   Opposing requires fully internal AnchorWave structural insertion blocks
   with length excess ≥500 bp in **each** direction. These are independent
   nomination criteria, not classifications from a returned path.
   Short uses 92,500 bp and partner ≤100 kb. Oversize uses 100 kb and
   partner in (100,000, 110,000].

| Development pool | Target | Reserved | B97 | Ki11 | CML247 | Oh43 |
|---|---:|---:|---:|---:|---:|---:|
| Mixed | 64 | 64 | 15 | 18 | 16 | 15 |
| Short | 8 | 8 | 4 | 0 | 3 | 1 |
| Oversize | 4 | 4 | 0 | 1 | 1 | 2 |
| Large | 16 | 10 | 3 | 0 | 3 | 4 |
| Repeat | 16 | 16 | 4 | 4 | 4 | 4 |
| Opposing | 16 | 2 | 1 | 1 | 0 | 0 |

All **1,280** nominations accounted for: 321 prior B73 conflicts, 516
exterior failures, 152 absent, four ambiguous and one non-ACGT anchor,
three ambiguous interiors. Of 283 intact candidates, 39 were outside
all length strata, 138 beyond quota, two overlapped new selections and
104 were reserved. No duplicate survived. The 100 kb ceiling excluded
112/229 intact primary nominations (48.9%), versus 202/432 (46.8%) in
P6. For shorter queries it excluded 10/54. These are nomination counts,
not independent population frequencies.

The six large and 14 opposing shortfalls are real. Of 31 strict candidates
meeting the opposing rule, 17 went to mixed, seven to large, four to repeat
and one overlapped, leaving two. No reordering, relaxed thresholds or
backfill. Carry forward **20,603 merged intervals and 9,525 fingerprints**,
ledger SHA-256 `8b2cac2713c9fc98b083eeb1581fed9fe9acebf4966c61d69d1fae4306aaebf9`.
These 104 reservations are for development only; none has a P5 score.

## What remains conditional

- [Synthetic tests](../../../tests/reference.rs) compare substitutions,
  insertions, deletions, compensating changes and repeat placements with
  independent tiny DP. Planted costs are upper bounds, not required paths.
  For collaborator review, [P1](P1-maize.md) IDs 9, 11 and 12 have paired
  exterior support but 659, 1,092 and 14 locally shiftable gap runs.
  A valid path does not validate a biological event. Joint review and
  collaborator-supplied data remain outstanding.
- Require correctness and a repeatable whole-batch development win before
  a performance confirmation. A baseline-only study would require a
  separately authorized feasibility objective. Neither is underway.
- Only then propose a fresh salt and eligible chr5–6 draw against the
  extended ledger. Freeze algorithm, thresholds, quotas, source and ordered
  sequence hashes, exclusions, binary, policies, worker count, timing order
  and pilot-derived time/memory budgets before any score. The sampler has
  no evaluation mode. A future launcher must durably mark the panel
  consumed before dispatch, including on interruption, and permit round B
  only on the identical frozen inputs and policy. A redesign needs fresh
  confirmation. Follow the handoff's two rested rounds and paired rule.

Local checks passed: all 148 long-sequence Python tests, default Rust tests,
release CPU library, reference, `align` and `wk_long`, formatting, all-feature
Clippy and whitespace checks. CPU CI now includes both compact P5 replays.
