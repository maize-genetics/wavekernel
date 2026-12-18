# Experiment 2 · When does an insertion make GPU scoring faster?

**The GPU beat 10 CPU workers at 50, 100 and 200 bp, but for different
score limits.** At 200 bp, changing the limit from 128 to 288 took the GPU
from completing no pairs to completing all 50,000. At 300 and 500 bp,
neither GPU configuration finished a single pair.

![Paired speedup and CPU fallback by insertion length and GPU score limit](heatmap.svg)

[PNG](heatmap.png) · [Timings and decisions](timings.tsv) · [Batch medians](primary.csv) ·
[Round 1](primary-1.jsonl.gz) · [Round 2](primary-2.jsonl.gz)

## Apple M5 results · 17 December 2026

We compared each 2,000-base synthetic sequence with its own edited copy.
Each copy had a 1% chance of a substitution per base and one centered
insertion of the indicated size. Zero means no insertion, not identical
sequences. Both rounds used 50,000 pairs per size. All 420 timed batch
calls passed the reference score and GPU completion checks.

- **0 and 10 bp:** CPU-only WFA2 was fastest, even though both GPU settings
  completed every pair.
- **50 bp:** Metal at limit 128 was 1.39× and 1.53× as fast as CPU-only
  WFA2. At limit 288, neither side won consistently.
- **100 bp:** Both GPU settings beat the CPU. Limit 128 was fastest at
  1.42× and 1.63× despite sending 4.91% and 5.23% of pairs to the CPU.
- **200 bp:** Metal at limit 288 completed every pair in 328 and 315 ms
  per batch, versus 450 and 553 ms on CPU alone. Paired speedups were
  1.38× and 1.73×.
- **300 and 500 bp:** CPU-only WFA2 was fastest. Both GPU settings sent
  every pair to CPU recovery because the gap alone exceeded both limits.
  Recovery used four workers, so the time difference from ten-worker CPU
  scoring cannot be attributed to GPU overhead alone.

## Reading the chart

128 and 288 are **alignment cost limits**, not sequence lengths. Matches
cost zero, substitutions cost one, and a gap costs its length plus one.
A 300 bp insertion therefore costs at least 301. Sending such a pair to
either GPU setting guarantees a second pass on the CPU. No preprocessing
or gap collapsing was used here. This experiment tests the existing score
limits, not whether GPUs in general can handle structural variants.

As in Experiment 1, compare each setting with 10-worker WFA2. A win
requires a time ratio greater than 1.05 in the same direction in at least
8 of 10 paired trials **in each round**. “Unclear” means neither side
cleared that bar. “All fallback” takes precedence over a timing verdict:
every pair needed CPU scoring in at least one round. R1 and R2 use
independent backgrounds, with the second round run in reverse size order.

The TSV reports median milliseconds per batch and the median of ten
paired CPU-to-GPU time ratios, not the ratio of the displayed medians.
`wins` and `losses` count trials favoring the GPU and CPU respectively;
`fallback` counts pairs rescored per batch. Results describe these seven
tested sizes, not a precise crossover point or a frequency in real maize.

## Pilot results (Apple M5)

Both rounds passed all 61 cases: 28,296 pair comparisons per round before
timing repeats, with no disagreements in GPU completion status or final
scores. [Pilot medians and fallback counts](pilot.csv) are from the
[first](pilot-1.jsonl.gz) and [second](pilot-2.jsonl.gz) raw trial logs.

- With no other differences, the 128 configuration completed every 127 bp
  gap and no 128 bp gaps. The corresponding boundary for 288 was 287 vs
  288 bp. This follows from the scoring rule: one gap costs its length
  plus one. This is a score limit, not a limit on sequence length.
- With 1% background substitutions, the 288 configuration completed every
  200 bp insertion. Its median time was 3.61 and 3.62 ms per batch versus
  4.53 and 4.42 ms for CPU alone. At 267 bp, about 42% needed CPU recovery;
  the combined path took about 10.6 ms versus 7.0 ms for CPU alone.
  At 300 bp both GPU configurations needed recovery for every pair.
- One 500 bp insertion and 500 separate single-base insertions both exceeded
  both bounds. The latter took about 3.2–3.3 times as long on CPU alone.
  Their median optimal costs were 501 and 916, respectively.
- The six maize segments and their length-matched random controls both had
  50% recovery at 288. This small control cannot establish rates for real
  maize alignments.

## Design

- Each row starts with random 2,000-base DNA. We compare that sequence to
  its own edited copy, reusing the same backgrounds and insert prefixes
  across sizes within a round. Single insertions are centered. Deletions
  reverse the exact same pairs, so a 5 kb deletion starts from 7 kb.
- Test 0% and 1% background substitution probability through 500 bp.
  Also compare 500 altered bases as a single block, five 100 bp blocks,
  500 single-base insertions, or 500 substitutions. Multiple events use
  distinct random interior sites. The optimal alignment can differ from
  the planted edits.
- Insert six B73 transposon annotation intervals (126–362 bp, development
  split of the frozen maize challenge panel) into synthetic backgrounds
  and compare with random inserts matched by length and row. These are
  mixed synthetic controls, not a genome-wide sample of maize.
- Pilot: 512 pairs per ordinary batch, 510 for balanced transposon controls,
  and small pure-gap probes at 1 kb (64), 5 kb (4) and 10 kb (2). Do not
  compare their raw batch times with larger batches.
- Primary run (`--structural-50k`): 50,000 pairs at each of 0, 10, 50, 100,
  200, 300 and 500 bp inserted with 1% background substitution probability.
  Each round extends the corresponding pilot inputs; the pilot is not an
  additional independent replicate.
- Each round uses fresh backgrounds; round 2 reverses the workload order.
  For each batch, compute reference scores with single-worker WFA2 outside
  the timer. Warm up twice per method, then time ten calls per method in
  rotating, alternating order. Include GPU submission, readback and any CPU
  recovery; exclude input generation, validation and scorer construction.
  A GPU attempt with 100% recovery is not GPU acceleration.

## Reproduce

Regenerate the primary chart and TSV from the original logs without a GPU
(Python 3 standard library; PNG export uses `rsvg-convert` from librsvg):

```sh
set -eo pipefail
d=docs/poc/experiment-2
python3 -B tools/structural.py "$d/primary-1.jsonl.gz" "$d/primary-2.jsonl.gz" \
  --report-dir runs/experiment-2 | cmp - "$d/primary.csv"
rsvg-convert runs/experiment-2/heatmap.svg -o runs/experiment-2/heatmap.png
```

For fresh measurements, run from the worktree root on a Metal Mac with
CMake available:

```sh
set -eo pipefail
cargo test --locked --release --all-features --test parity -- --test-threads=1
for mode in structural structural-50k; do
  for r in 1 2; do
    cargo run --locked --release --all-features -- bench "--$mode" "$r" --parity-verified \
      | gzip -n > "$mode-$r.jsonl.gz"
  done
  python3 -B tools/structural.py "$mode-1.jsonl.gz" "$mode-2.jsonl.gz" > "$mode.csv"
done
```
