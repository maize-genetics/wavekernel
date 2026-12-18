# WaveKernel on Apple M5

[WK08](https://github.com/maize-genetics/wavekernel/issues/9) · 2026-12-15

**Keep WFA2 on this Mac.** The four-worker pool beat the complete Metal path
in all 24 measured synthetic configurations and all six measured maize
configurations. No tested size met the GPU crossover rule. This is distinct
from both **exactness** (zero disagreements) and **discrimination** (each
held-out founder × length group passed its own 18/20 threshold).

## Timing decision

The closest comparison was synthetic 1,000 bp, 5% edits, 8,192 pairs.
Median warm latency was **14.86 ms pooled vs 17.36 ms Metal** (56.64 ms
single). The median paired pool/Metal ratio was 0.861, middle half
0.815–0.933. Nine of ten ratios favored the pool by the required amount.
This was also the largest median Metal batch time. No timed pair required
recovery: 100% GPU completion and 0 ns recovery, even here. The largest
optimal costs in the timing matrix were 97 synthetic and 74 maize, below
the inclusive limit of 288. Fallback therefore cannot explain the timing gap.
The host timer cannot isolate GPU execution from packing or synchronization.

[All measured sizes, medians, throughput and decisions](timings.tsv) ·
[Synthetic trials](synthetic.jsonl) · [Maize trials](maize.jsonl) ·
[Synthetic smoke](synthetic-smoke.jsonl) · [Maize smoke](maize-smoke.jsonl)

![Median warm pairs per second versus batch size for WFA2 with one and four workers and Metal with recovery](throughput.svg)

### Synthetic

Grouped runs used 1, 32, 256, 2,048 and 8,192 pairs. Mixed starts at 32:
a singleton cannot mix workloads. SplitMix64 seed `0x574b3037`, nominal
80/10/10 substitutions/insertions/deletions. Larger sizes extend prefixes;
the event rate is not the optimal cost. See [WK07](../handoffs/epic-1/WK07.md)
for generation and mixing order.

- **150 bp, 1%:** CPU at every size. One worker had lower median latency
  through 32 pairs; use the pool from 256. Metal never beat one worker.
- **150 bp, 5%:** CPU at every size. Use one worker for a singleton; at
  32 the two CPU medians were close (18.17 vs 17.58 µs). Prefer the pool
  for larger batches. Metal vs one worker was inconclusive at 2,048 and
  8,192 despite favorable median ratios.
- **1,000 bp, 1%:** CPU at every size. Prefer one worker at 1, then the
  pool. Both beat Metal throughout.
- **1,000 bp, 5%:** CPU at every size. Prefer one worker at 1, then the
  pool. Metal first beat **one worker** at 256, not the pool.
- **Mixed:** prefer the pool at all four tested sizes. Metal vs one
  worker was inconclusive at 256 and first won at 2,048.

### Maize development

Only distinct same-locus founder rows from chromosomes 1–8 were eligible.
There are 160 per length; mixed alternates lengths, allowing 320 total.
For **150 bp** and **1,000 bp**, both CPU paths beat Metal at 1 and 32;
one worker had the lowest medians. For **mixed**, use one worker at 32
and the pool at 256. Neither CPU path lost to Metal. Nine configurations
were unavailable: mixed singleton, grouped 256 for both lengths, and all
layouts at 2,048 and 8,192. No padding, cycling or holdout substitution.
The crossover above these measured sizes is unknown.

The CPU worker-count recommendations describe medians, not an additional
paired decision rule. Do not infer a crossover between measurements.

### Configuration and rule

Apple M5 (10 CPU cores, 24 GiB), integrated Metal GPU, macOS 26.6.2
(25G83), **not** the proposed 12-core M2 Max. WaveKernel 0.1.0,
Rust 1.96.1, aarch64-apple-darwin release, opt-level 3, all features,
no custom rustflags, wgpu 31.0.1, pinned WFA2 2.3.5. One inline worker,
four pooled workers, four recovery workers. Cold constructor times in
single/pool/Metal order: synthetic 0.131/0.195/24.173 ms; maize
0.151/0.197/26.903 ms. These exclude lazy first use and are not warm
latencies or fresh-boot estimates.

After two warmups per engine, time identical validated in-memory batches
through ordered host results, including packing, submission, synchronization,
readback and any recovery. Rotate and reverse engine order; repeat small
batches per [WK07](../handoffs/epic-1/WK07.md). For each CPU path separately,
at least eight of ten paired CPU/Metal latency ratios must exceed 1.05 for
Metal or fall below 1/1.05 for CPU. Otherwise inconclusive. The pool is
primary. JSONL `summary` records give all ratios and quartiles, `trial`
records give repeats and totals, and `workload` records give ordered
checksums and every optimal cost. Smoke checks reproduced the matching
full inputs and scores but never count as wins. One machine, one worker
configuration and one run per matrix do not predict other hardware,
thermal conditions or performance on frequent capacity misses.

## Exactness

[Development parity](../parity-ledger.md) passed before opening the holdout:
320 self-pairs, 34 natural substitutions and 14 isolated gaps, plus boundary,
seeded, orientation and split-batch tests. The fixed development demo
returned both founders at 0 and both decoys at 106 in either candidate order.
In the [evaluation stream](holdout.jsonl), all 254 pair costs were also
checked with both strings reverse-complemented. Of 508 checks, 366 completed
on Metal and 142 used WFA2. Every raw in-range score, capacity classification
and final ordered cost agreed with independent one-worker WFA2. Across 900
full and 180 smoke engine trials there were no errors or disagreements.

## Held-out discrimination

[Frozen protocol](../maize-controls.md) · [Checksums](../../testdata/golden/maize/SHA256SUMS) ·
[Pre-score exclusions](../../testdata/golden/maize/exclusions.tsv) ·
[Every locus, cost, signed margin and fallback](holdout.jsonl)

The 40 B73 loci on chromosomes 9 and 10 yield 80 comparisons and 160
original pair costs. Within each cell, ten queries come from each chromosome.
Margin = different-locus cost minus same-locus cost for the same founder.
All four cells had **20 strict wins, 0 ties and 0 losses**. None were
excluded after scoring. Margin minimum / median / maximum and recovery:

- CML247, 150 bp: +78 / +94 / +103; 0 of 40 costs recovered.
- Oh43, 150 bp: +87 / +93.5 / +103; 0 of 40 recovered.
- CML247, 1,000 bp: +526 / +609 / +627; all 20 decoys recovered, no same-locus misses.
- Oh43, 1,000 bp: +553 / +615.5 / +639; all 20 decoys recovered, no same-locus misses.

**Descriptive challenges, never pooled with the primary groups.** Each
available comparison was a strict win; zero ties or losses in each split.
Repeat-rich: 32 development wins (margins +89 to +644, 16/64 costs
recovered), eight holdout wins (+88 to +632, 4/16 recovered). Annotated
transposable-element presence/absence: six development wins (+271 to +457,
9/12 recovered), one holdout win (+295, both costs recovered). The largest
challenge cost was 645. No verified similar duplicated-locus annotation
was available; that class remains unevaluated. One held-out TE case cannot
establish general performance on insertions.

Selection required unique flanking anchors and matched length and GC.
Reciprocal comparisons and the two founders share loci; these are not
independent genome-wide samples. The experiment distinguishes fixed
interiors, not ancestry or haplotypes. It does not locate windows.

## Reproduce

From the repository root, use the pinned Rust toolchain and [WK03 CMake
setup](../handoffs/epic-1/WK03.md). Run on a Mac with Metal access. Stop on any
failure. Only attest parity on the same machine, build and score limit.
Write fresh results outside the checked-in evidence:

```sh
set -e
out=$(mktemp -d)
python3 -B tools/check_maize.py
cargo test --locked --release --all-features
cargo test --locked --release --all-features --example holdout
wk() { cargo run --locked --release --all-features -- "$@"; }
wk demo
cargo run --locked --release --all-features --example holdout -- --parity-verified > "$out/holdout.jsonl"
wk bench --smoke > "$out/synthetic-smoke.jsonl"
wk bench --smoke --maize > "$out/maize-smoke.jsonl"
wk bench --full --parity-verified > "$out/synthetic.jsonl"
wk bench --full --maize --parity-verified > "$out/maize.jsonl"
python3 -B tools/wk08.py "$out"
```

`--parity-verified` is an operator attestation. Unverified inputs, missing
hardware or a failed check leave the corresponding decision inconclusive.
The [report script](../../tools/wk08.py) checks the streams, recomputes
paired outcomes and medians, prints margin ranges and generates the TSV
and SVG. Run it on `docs/poc` to regenerate just those two exhibits from
the recorded raw data. Expect timing variation on new runs.
