# Experiment 3 · Can we skip structural-variant alignments exactly?

**Preprocessing delivered the biggest gain.** For the five tested insertion
sizes from 50 to 500 bp with 1% substitutions, the host proved 448,591 of
500,000 scores (89.72%) without running WFA. Matching the ends alone
resolved none of those pairs. The additional proof using short DNA words
made the difference. At 200 bp, running the remaining work on the GPU
gave a further benefit. At 300 and 500 bp the GPU completed no pairs.

[Primary timings and paired comparisons](primary.csv) · [Round 1](primary-1.jsonl.gz) ·
[Round 2](primary-2.jsonl.gz) · [Pilot results](pilot.csv) ·
[Pilot round 1](pilot-1.jsonl.gz) · [Pilot round 2](pilot-2.jsonl.gz)

## Apple M5 results · 17 December 2026

Both rounds ran on battery. All 700,000 primary comparisons matched the
Experiment 2 input hashes and ordered WFA2 scores. All 560 timed primary
calls and 1,040 pilot calls passed score and GPU completion checks.
Times below include preprocessing and recovery where applicable.

- **0 and 10 bp:** Standard CPU won. Trimming alone did not save enough
  work to cover its cost. The word-based shortcut is disabled below 50 bp.
- **50 and 100 bp:** Both preprocessed paths beat both standard paths;
  neither preprocessed backend beat the other consistently. CPU with
  preprocessing was 1.49–1.51× and 2.86–3.09× as fast as CPU alone,
  respectively.
- **200 bp:** GPU alone was 1.49× / 2.11× as fast as CPU alone.
  Preprocessing on CPU reached 5.11× / 6.34×. Combining preprocessing and
  GPU reached 5.87× / 7.53×, or 1.15× / 1.17× versus preprocessed CPU.
  The GPU scored only the remaining 5,100 / 5,157 pairs.
- **300 and 500 bp:** Preprocessing plus CPU won, at 6.83× / 7.29×
  and 8.66× / 8.60× versus standard CPU. At 500 bp, median CPU batch
  times fell from 2,333 to 270 ms and from 2,784 to 321 ms. In the
  preprocessed GPU arm, 5,102 / 5,218 pairs still went to CPU recovery.
  The other pairs never went to the GPU at all.

The **mixed pilot** also favored preprocessed CPU (5.58× / 5.34× versus
CPU alone). With no background differences the direct shortcut solved
every isolated 500 bp and 5 kb insertion. For the 5 kb deletion probes
with substitutions it took the word-based test to solve 14 of 16 pairs.

These are controlled, mostly single-gap synthetic workloads, not estimates
of shortcut frequency in real pangenomes. The test does not establish a
natural 50 bp crossover, nor does it compare GPU limit 128. Absolute CPU
times varied substantially between rounds; use the paired comparisons.
For future routing, a residual length difference of 288 or more guarantees
a miss at limit 288. Sending such pairs straight to the CPU would be a
separate optimization, not part of this comparison.

## Four approaches

Compare ten-worker CPU WFA2 and optimized two-bit Metal (limit 288, four
recovery workers), each with and without the same ten-worker host pass.
The host pass and scoring run sequentially. No edits to the GPU kernel,
no event discounts, and no access to the planted breakpoint during scoring.

## Design

The seven primary inputs reproduce Experiment 2: 50,000 random 2,000-base
backbones per size, 1% independent substitutions on a copy, then a centered
0, 10, 50, 100, 200, 300 or 500 bp insertion. Each backbone is compared with
its own copy. Two seeds (0x3201, 0x3202) generate different rounds; the
second reverses workload order. Within a round the backbones, substitutions
and payload prefixes are shared across sizes.

The pilot takes the first 5,000 pairs per size. It adds an interleaved batch
cycling through all seven sizes, reversed 200 and 500 bp pairs (deletions),
a pure 500 bp insertion, and two 8-pair stress probes (+5 kb without SNPs,
−5 kb with SNPs). These probes measure feasibility, not throughput at scale.
Pilot and primary overlap; they are not independent replicates.

## Exact preprocessing

1. Strip matching prefixes and nonoverlapping suffixes. A matching first
   column can be taken for free: if the optimum begins with a gap, move
   its first diagonal ahead of the gap without increasing cost. Adjacent
   opposite gaps are dominated by substitutions. Reverse for suffixes.
2. If either remainder is empty, return 0 for equality, otherwise the
   length difference plus one. This meets the length lower bound.
3. For length differences of at least 50 bp, scan **all** possible placements
   of one contiguous gap in the remainder. The best cost including flank
   substitutions is a feasible upper bound, not necessarily the optimum.
4. Independently count disjoint 9-base words from the shorter original
   string that are absent anywhere in the longer string. With length
   difference `d > 0`, any alignment costs
   `d + 2 × deleted bases + gap openings + mismatches` in that direction.
   Each absent word requires a deleted base, mismatch or strictly internal
   insertion opening. Disjoint words cannot share that charge, and at least
   one gap must open. Thus `d + max(1, absent words)` is a lower bound.
   Return the one-gap score **only when the bounds meet**.
5. Batch all remaining trimmed pairs on the selected backend, recover
   over-limit GPU pairs on CPU, then restore the original order.

This certifies costs, not unique breakpoints. A 5 kb gap still costs 5,001
before any other differences. Counting it as one point or forcing paths
through internal anchors would change the objective or restrict the search;
neither is included in the exact performance comparison.

## Timing and verification

Each cell has two warm-ups per method and ten timed calls per method in
rotating, alternating order. Total host time includes reduction, gathering,
scoring, GPU packing, submission, readback, recovery and reassembly. No
preprocessing decisions are cached across calls. Construction, input
generation, single-worker WFA2 reference scoring on the original pairs,
verification and logging are outside the timer. Every call must match the
ordered reference scores and every raw GPU result must match the bounded
reference for the submitted subset. A shortcut is not a GPU completion.

`A_vs_B_speedup` is the median of the ten paired **B time / A time**
ratios, not a ratio of reported medians. A ratio above 1.05 counts as a
win for A, below 1/1.05 a loss. `fastest` requires beating **each** of the
other three methods in at least eight trials in **each** round. Otherwise
the result is inconclusive. When neither preprocessed method submits any
pairs in either round, `shortcut_only` avoids naming a backend.

To isolate the source of a gain, read `gpu_vs_cpu` for the baseline
backend change, `pre_cpu_vs_cpu` for the algorithm alone, and
`pre_gpu_vs_pre_cpu` for the incremental value of switching backends
after preprocessing. `pre_gpu_vs_cpu` is the combined result.
`*_scan_ms` is included in total time and covers scanning and gathering,
but not the final scatter. `direct` counts empty remainders, `certified`
counts nontrivial bound matches, and `submitted` counts residual pairs.
`pre_gpu_completed + pre_gpu_fallback` must equal `submitted`.
Recovery has four workers versus ten for CPU-only scoring. Comparisons
involving recovery measure that entire configuration, not pure GPU time.

## Reproduce

From the worktree root, replay the archived data with standard Python 3
(no Metal required):

```sh
set -eo pipefail
d=docs/poc/experiment-3
for mode in pilot primary; do
  python3 -B tools/preprocess.py "$d/$mode-1.jsonl.gz" "$d/$mode-2.jsonl.gz" \
    | cmp - "$d/$mode.csv"
done
python3 -B tools/test_preprocess.py
```

For fresh results use an Apple silicon Mac with CMake, Rust and Metal:

```sh
set -eo pipefail
cargo test --locked --release --all-features --lib --test parity --test cli -- --test-threads=1
for flag in preprocess preprocess-50k; do
  for round in 1 2; do
    cargo run --locked --release --all-features -- bench "--$flag" "$round" --parity-verified \
      | gzip -n > "$flag-$round.jsonl.gz"
  done
  python3 -B tools/preprocess.py "$flag-1.jsonl.gz" "$flag-2.jsonl.gz" > "$flag.csv"
done
```

The replay checks round order, trial pairing, correctness flags, dispatch
counts and binary identity. For primary runs it also verifies the input
checksums and every ordered oracle score against fingerprints from
Experiment 2, without needing its worktree. Negative `gap` values in the
CSV indicate deletions, and a blank gap denotes the mixed batch.
