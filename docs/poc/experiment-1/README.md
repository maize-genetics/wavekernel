# Experiment 1 · Where does GPU scoring beat multicore WFA2?

**Edit rate changed the winner even at the same length and batch size.**
At 100,000 pairs of 1 kb each, 10 CPU workers beat both GPU settings
at 1% edits. At 5%, both GPU settings beat the same pool. Batch size alone
is not a reliable way to choose the backend.

![Repeatable winners by batch size, length and nominal edit rate](heatmap.svg)

[PNG](heatmap.png) · [Timings and decisions](timings.tsv) · [Round 1](round-1.jsonl.gz) · [Round 2](round-2.jsonl.gz)

## Apple M5 results · 17 December 2026

On this 10-core, 24 GiB M5 (AC power, macOS 26.6.2, wgpu 31.0.1,
WFA2 2.3.5), the GPU won **28 of 138** measured cases against the
10-worker pool: 12 with only limit 128, 6 with only 288, and 10 with
both. The CPU beat both GPU settings in 80 cases; 30 were inconclusive.
Against 4 workers the corresponding totals were 61 GPU wins, 59 CPU wins
and 18 inconclusive. All 11,040 timed method records passed correctness
checks. The workload mix is not an estimate of production frequencies.

- **100,000 pairs, 500 bp, 15% edits:** GPU limit 128 took 100.85 and
  105.18 ms versus 200.78 and 205.09 ms on 10 workers. Paired speedup
  was 1.95× and 1.99×. This is a short sequence with many scattered edits,
  not a simulation of a large structural variant.
- **100,000 pairs, 1 kb, 5%:** GPU limit 128 took 74.80 and 69.96 ms
  versus 121.41 and 129.52 ms on 10 workers, with no recovery.
- **100,000 pairs, 2 kb, 5%:** limit 288 took 248.28 and 245.79 ms
  versus 342.80 and 342.97 ms on 10 workers. Limit 128 sent 20,344 and
  20,359 pairs to the CPU; its advantage did not clear the decision rule.
- **No repeatable GPU wins against 10 workers** at edit rates of 1% or
  below, or lengths of 5 kb and above, in this screen. Many long,
  high-divergence cases were not timed. There was no single crossover size.

Timing varied between launches. At 50,000 pairs of 2 kb and 5% edits,
the 10-worker median grew from 166.59 to 232.90 ms and Metal at limit
288 from 121.69 to 140.25 ms. Both rounds favor the GPU, but the precise
speedup should not be extrapolated to another machine or thermal state.
The original 50K run used different inputs and power conditions.

## What we measured

Each synthetic DNA sequence is paired only with its own mutated copy.
This benchmarks global score-only alignment, not mapping or ranking.
The [WK15 generator](../../../src/bench/crossover.rs) gives every original
position a chance of one event: 80% substitution, 10% single-base insertion,
10% single-base deletion. The nominal rate is neither the measured sequence
divergence nor the alignment cost. No long structural variants are planted.

The [grid](../../../src/bench/sweet_spot.rs) crosses 150, 500, 1,000, 2,000,
5,000, 10,000 and 25,000 bases with 0.1%, 0.5%, 1%, 2%, 5%, 10% and 15%
edits at 1,000, 10,000, 50,000 and 100,000 pairs. The screen selects 40, 37,
32 and 29 cases respectively. A batch may have at most 500 million query
bases. Length × edit probability must not exceed 300, 200, 100 or 100
expected events per query respectively. Those are pre-run resource budgets,
not predictions of which device will win. The other 58 cases are unmeasured.

Within each round, larger batches extend the smaller ones for the same
length and rate. The second launch reverses the workload order and changes
the generator seed from `0x3101` to `0x3102`. The two launches use the same
release binary. Each has an untimed serial WFA2 reference, then four methods:

- CPU-only WFA2, 4 or 10 workers.
- Two-bit Metal, 64 lanes, one pair per group, inclusive limit 128 or 288.
  Only scores above the limit get recomputed by four CPU workers.

After two warmups, measure ten paired trials in rotated and reversed order.
For short timings, choose repeats per method from the faster warmup to
target 2 ms, fixed through the trials. Time one complete validated batch
through ordered host results, including packing, all dispatches, readback
and any recovery. Exclude construction, input generation and correctness
checks. Check every call against the reference, including order, GPU scores
and over-limit classifications. An error or disagreement aborts the run.

## Reading the results

Each comparison requires a latency ratio greater than 1.05 in the same
direction in at least 8 of 10 trials **in each round**. If an entire
batch needs CPU recovery in either round, that GPU configuration cannot
establish a winner. The chart compares each GPU configuration to ten CPU
workers. A number means that limit won; "Both" means both limits won.
"CPU" means the pool beat both. Remaining measured cases are inconclusive.
These are per-setting comparisons, not an automatic procedure for choosing
the faster setting before scoring. Do not infer a crossover between samples.

The TSV also reports comparisons to four workers. Suffixes `_1` and `_2`
denote the two launches. `ms` is median milliseconds per batch, `fallback`
is pairs per batch, `speedup` is the median paired CPU time divided by GPU
path time, and `wins`/`losses` count GPU wins/CPU wins out of ten.

## Reproduce

Replay the archived measurements without a GPU (Python 3, standard library):

```sh
python3 -B tools/test_sweet_spot.py
python3 -B tools/sweet_spot.py docs/poc/experiment-1/round-{1,2}.jsonl.gz --out runs/replayed
# Optional PNG export with librsvg
rsvg-convert runs/replayed/heatmap.svg -o runs/replayed/heatmap.png
```

For a fresh measurement follow the [WFA2 prerequisites](../../handoffs/epic-1/WK03.md)
on an idle Apple silicon Mac with stable power. Run from the repository root.
Use a new output directory each time; do not overlap the two timed processes.

```sh
set -eC
mkdir -p runs/experiment-1
export WK_BENCH_HOST=m5-local
cargo build --locked --release --all-features
cargo test --locked --release --all-features --test parity -- --test-threads=1
for round in 1 2; do
  cargo run --locked --release --all-features -- bench --sweet-spot "$round" --parity-verified \
    > "runs/experiment-1/raw-$round.jsonl"
done
python3 -B tools/sweet_spot.py runs/experiment-1/raw-{1,2}.jsonl --out runs/experiment-1
```

`--sweet-spot-full` in place of `--sweet-spot` removes **both** budgets.
It enables all 196 cases, including 100,000 × 25 kb at 15% edits. Expect
multi-GB inputs and potentially many hours of CPU scoring. It is not the
screen reported here. Never mix a full run with a screen in the replay.
