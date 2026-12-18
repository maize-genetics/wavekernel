# Epic 4 P1 v1 · 2,000 bp CPU cutoff

This is a new-region test in the same maize source population, not a new
founder or assembly study. No public policy changes. Run from the repo root.

## Score-free reservation

Use the [original source lock](../maize-v3/panel/sources.tsv), WK03 cache,
`data/wk16` and Dryad archive. Verify B73, B97, Ki11, CML247, Oh43, EDTA,
the archive and all eight chr5–6 summary members. To reproduce into **new**
directories, then check the shipped manifest and local TSVs:

```sh
python3 -B tools/p1_panel.py generate "${TMPDIR:-/tmp}/wavekernel-wk03" --panel runs/p1-regenerated --data data/p1-regenerated
python3 -B tools/p1_panel.py check --with-data --panel runs/p1-regenerated --data data/p1-regenerated
python3 -B tools/p1_panel.py check --with-data
```

For a first install omit `--data` from generation to populate `data/p1-gaps`.
The [summary](summary.json) pins sources, exclusions, quotas, deficits, TSV
hashes and the [ordered exclusion ledger](manifest.tsv). IDs restart at zero
per cell. Reserve both assembly interiors plus 31 bases each side, zero-based
half-open. Merge prior spans by assembly/chromosome, including nested windows.
Use WK03 primary and challenge partners, WK16, WK24 development, evaluation
and confirmation, all maize-gaps cells and both WK29 panels. Subsequent
development experiments at the reviewed revision reused those sources.
Reject unordered sequence-digest pair duplicates across the long panels and
the new draw. Earlier short panels cannot match a ≥3,718 bp B73 interior.

Use [WK29 extraction](../wk29-gaps/PROTOCOL.md) with salt
`wavekernel-epic4-p1-v1`. SHA-256 rank `salt:class:founder:chrom:start:end`
before extraction. Retain the 1,400 mixed nominations per founder/chromosome
from 4 kb windows at 5,000 + 10,000i, with alignable exterior blocks, unique
local anchors, inward shifts 0/47/94/141, uppercase ACGT and 1,000–14,000 bp
founder interiors. No interior-event, score or difference filter for mixed.
Take 2,048 in global rank order first. Then use original insertion prefixes
(120 per nomination bin and source stratum), in global rank order, rebinned
by observed absolute length difference to 2,000–3,999 and 4,000–6,000, up to
64 each. Insert accepted spans immediately. Never top up a shortfall; an
incomplete mixed draw blocks scoring. No scoring during generation or freeze.

## Rehearsal and confirmation

```sh
python3 -B tools/test_p1.py
cargo test --locked --release --features wfa2 --lib bench::adaptive::p1
python3 -B tools/p1.py dev runs/p1-dev
python3 -B tools/p1.py replay runs/p1-dev > runs/p1-dev/report.json
python3 -B tools/p1.py prepare runs/p1-confirm --development runs/p1-dev
```

`dev` builds the release `wk_gap_range` example and runs two nonqualifying
processes on the original chr1–4 development mixed, **old 1,000–3,999**
and 4,000–6,000 cells, plus a separate mixed trace. `prepare` requires a
checked rehearsal, copies the same binary, and pins the revision, patch,
Cargo.lock, protocol, machine, inputs and ID masks. Both output directories
must be new. Keep the checkout, binary and plans unchanged through B.

On the otherwise idle 24 GiB M5, connect AC and disable low power mode.
After preparation allow **at least five awake idle minutes**. Only the
operator, after confirming those conditions, should invoke:

```sh
WK_RESTED=1 python3 -B tools/p1.py launch runs/p1-confirm a
```

Treat the whole panel as consumed even on failure. Keep the marker and logs.
After A finishes, allow **another five awake idle minutes** and reconfirm:

```sh
WK_RESTED=1 python3 -B tools/p1.py launch runs/p1-confirm b
```

Offline replay (Python 3, checkout and complete archive; no Mac, Rust build
or sequence TSVs needed, binary read as bytes only):

```sh
python3 -B tools/p1.py replay runs/p1-confirm
```

## Fixed comparison

Within each process compute inline WFA2 truth on intact pairs before timing.
Hash compact JSON ordered `[id,cost]` vectors. Match 0, mismatch 1, nonempty
gap 1 + length including terminal gaps. Use one pool at ten workers (primary)
then one at four (separate sensitivity); mixed before the two enrichments.
Arms in order: plain WFA2, control and candidate. The latter two route
`6001..=10000` and `2000..=10000` respectively to uncapped excess CPU only
when max length ≤14,000; all else WFA2. No labels or scores in admission.
For repeats 0–11 rotate left by floor(repeat/2) modulo three and reverse on
odd repeats. First two are warmups. Time admission through ordered results
in ns, including routing and counts. Check every ID and exact cost outside
timing, including warmups. Reject any error, restart, drift or malformed
record. Record cold pool creation separately, power and memory pressure
before and after, and `/usr/bin/time -l` peak RSS; stop above 1 GiB.

Keep all ten matched trials. Report median ms, nearest-rank p95 (maximum),
median pairs/s, median paired control/candidate ratio and paired ms saved.
A win requires ratio >1.05, loss <1/1.05. Require ≥8 wins (losses) per
round in both rounds; else inconclusive. Flag p95 increases >5%. Mark
controls unstable if either comparator's sorted eighth time exceeds 1.2×
its third within a round or the larger A/B median exceeds 1.2× the smaller.
Missing evidence, no changed IDs or instability leave the decision untested.
Recommend 2,000 only with mixed wins against **both** comparators; otherwise
retain 6,001. Enrichment and rehearsal do not vote.

Report changed jobs by observed interval, longer assembly and excess
`cost - abs(length difference)` (<200 vs ≥200) including empty cells.
Trace only development: retain worker finishes, idle fraction and per-ID
durations, inspect ID 1724 (`d=2525, e=480`), rank paired worker-ms savings
and report top three share of positive savings. Worker time is not latency.
Any post-scoring policy change requires another independent panel.
