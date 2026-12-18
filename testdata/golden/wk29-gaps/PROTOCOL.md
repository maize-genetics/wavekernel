# WK29 block 3 · independent chr5–6 inputs

This is the unscored input lock for [WK29 block 3](../../../docs/handoffs/epic-3/WK29-freeze.md).
The loci are new, the chromosomes are not. No alignment, score, timing or
confirmation data enter selection.

## Reproduce offline

From the repository root with the WK03 cache, `data/wk16` and the local
Dryad archive, use new or empty output directories:

```sh
python3 -B tools/wk29_panel.py generate "${TMPDIR:-/tmp}/wavekernel-wk03" --out data/wk29-replay
python3 -B tools/wk29_panel.py check --with-data
```

`generate` checks the regenerated panel against the pinned SHA-256 of
[panel/SHA256SUMS](panel/SHA256SUMS) and validates both input TSVs.
`--data` defaults to `data/wk29-gaps`. Use `--data` on both commands to
choose a fresh directory if the bases already exist. `check` alone and
`python3 -B tools/test_wk29_panel.py` need only repository files.

## Selection

- Use the [maize-gaps sampling rules](../maize-gaps/protocol.md), with the
  [WK24 source lock](../maize-v3/panel/sources.tsv), only chromosomes 5 and 6
  and nomination rank SHA-256 of
  `wk29-gap-v1:{class}:{founder}:{chrom}:{start}:{end}`. Verify all five
  assemblies, EDTA, the archive and the eight consumed summary members.
  No repeat classification is needed.
- Reserve the union of WK03 primary and challenge spans, WK16 windows,
  WK24 development and evaluation windows and **every** previously selected
  maize-gaps cell. Include both exterior 31-mers on both B73 and the relevant
  founder. Apply the same exclusion to each new selection before the next
  draw. Coordinates are zero-based half-open; the recorded spans omit anchors.
- Select 2,048 `mixed` pairs first, in rank order. Nominate 4 kb B73 windows
  starting at 5,000 + 10,000*i; retain the first 1,400 per founder/chromosome
  with alignable exterior blocks in hash order. Keep the original local
  anchor uniqueness, inward shifts, ACGT and 1,000–14,000 bp founder size
  filters. Do not filter on interior events or length difference.
- Separately select up to 64 `gap_6001_10000` pairs in rank order. Use the
  original insertion prefixes (120 per nomination bin, founder and chromosome)
  and **observed** absolute difference after extraction. No other cells
  compete for spans. `other_cell` in the summary counts extracted rows outside
  these two cells. No enriched pair contributes to the mixed cell.

[The manifest](panel/manifest.tsv) retains ranks, coordinates, anchors, block
IDs and per-sequence digests. [The summary](panel/summary.json) pins the
ignored `mixed.tsv` and `gap_6001_10000.tsv` byte streams, including
`id\tquery\tcandidate\n` and the final newline. IDs restart at zero in each
cell. Preserve input order and cell membership on replay.
