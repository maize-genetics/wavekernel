# WaveKernel

An experiment in wavefront alignment on Apple silicon using Rust, wgpu and Metal.

[Documentation](docs/README.md) · [Benchmark reports](docs/poc/README.md) · [Engineering handoffs](docs/handoffs/README.md)

For mixed long maize windows on the tested Apple M5, use the
[explicit CPU policy](#exact-cpu-scoring-from-rust) with ten workers and
`CpuPolicy::Excess2000`. [Epic 4 P1](docs/handoffs/epic-4/P1-cpu-cutoff.md) confirmed
the cutoff at ten and four workers. Plain WFA2 remains the default CPU
method. [Tiled Metal](docs/handoffs/epic-4/P2-metal-scaling.md) is experimental and test-only.

[Phase 2 recommendation](docs/poc/wavekernel-phase-2.md): keep explicit
backend choices. On the tested M5, ten-worker WFA2 beat the automatic
selection experiment in both rounds. Metal won a specific 2 kb workload,
but the same batch size and lengths also produced clear CPU wins.

On the [WK08 Apple M5 runs](docs/poc/wavekernel-benchmark.md), four-worker
WFA2 beat the complete Metal path at every measured batch size. The report
includes separate synthetic and maize trials, throughput curves and the
held-out maize evaluation.

## Build and test

Install [rustup](https://rustup.rs/). You’ll also need Xcode Command Line Tools
on macOS or `build-essential` on Ubuntu. Default tests need no GPU or external data.

```sh
cargo build --locked
cargo test --locked
cargo run --locked -- --help
```

See [WK03](docs/handoffs/epic-1/WK03.md) to build the optional WFA2 CPU reference or reproduce the maize panel.

## Align two FASTA files on CPU

Choose corresponding intervals, strand and endpoints first. This is global
alignment, not mapping or local search. Record 1 pairs with record 1, etc.
Use nonempty A/C/G/T sequences up to 100,000 bases each (plain or gzip).

```sh
cargo build --locked --release --features wfa2
target/release/wavekernel align --reference B73.fa --query CML247.fa.gz \
  --pairing order --threads 4 --cigar --output paths.tsv
```

B73 is the reference here. Omit `--cigar` for scores only. Lower costs
are better. Use a new output path, or omit `--output` for stdout and
check the exit status. See the [usage guide](docs/handoffs/epic-6/P3-cli.md)
and [sample TSV](docs/handoffs/epic-6/P3-sample.tsv).

## Exact CPU scoring from Rust

Enable `wfa2` on a local path dependency. No Metal device, benchmark
modules or maize data are required. Run the two standalone examples:

```sh
cargo run --locked --release --features wfa2 --example cpu_policy
cargo run --locked --release --features wfa2 --example rank_minimum
```

- [Every score](examples/cpu_policy.rs): validate uppercase A/C/G/T with
  `Pair::new` and unique IDs with `Batch::new`. Reuse a `CpuScorer` and call
  `score_with_policy(&batch, policy)` for ordered, exact costs. `Wfa2` is
  equivalent to `score(&batch)`. `Excess6001` and `Excess2000` use uncapped
  CPU excess scoring for absolute length differences from 6,001 or 2,000
  through 10,000 bp inclusive, with both lengths ≤14,000; otherwise WFA2.
- [Minimum only](examples/rank_minimum.rs): `Ranker::fixed` requires a
  nonempty batch with one common query. It returns the exact minimum and
  all tied IDs in input order, even if the minimum exceeds the attempt limit.

One worker runs inline. Larger counts create a private pool; reuse it
across calls to avoid repeated startup. See the [Rust API handoff](docs/handoffs/epic-4/P4-rust-api.md)
for ownership, error handling and the measured scope of these policies.

## Metal scoring and recovery

On an Apple silicon Mac, verify [WK04 batch transport](docs/handoffs/epic-1/WK04.md)
and [WK05 bounded scoring](docs/handoffs/epic-1/WK05.md) on a real Metal device:

```sh
cargo test --locked --release --features gpu --test gpu_batch -- --nocapture
cargo test --locked --release --features gpu --test gpu_score -- --nocapture
```

Device creation and pipeline compilation have a startup cost. Reuse the
scorer. `wavekernel::gpu::GpuScorer` returns exact costs through `score_limit()`
inclusive and `Score::OverLimit` for higher costs. It never uses the CPU
for recovery.

With `gpu,wfa2` enabled, reuse `wavekernel::fallback::ExactScorer::new(workers)`
to recover only those misses. `score(&batch)` returns the original `raw_gpu`
statuses, ordered `results`, completion and fallback counts, and recovery time.
Device and scoring errors abort the batch.

See the [WK06 parity ledger](docs/parity-ledger.md) for the verified hardware,
test cases and checksums. With the WK03 build prerequisites installed:

```sh
cargo test --locked --release --all-features --test parity -- --nocapture
```

## Candidate ranking demo

From the repository root on a Metal Mac with the WK03 prerequisites:

```sh
cargo run --locked --release --all-features -- demo
```

The demo ranks the first frozen B73 development window's two founder
interiors and their matched decoys by exact cost. Both CML247 and Oh43
tie at 0; both decoys cost 106. It checks the reversed candidate order
and marks every minimum. This compares fixed windows, not ancestry or
haplotype identity. It does not score the holdout; see the
[separate parity-gated evaluation](docs/poc/wavekernel-benchmark.md#reproduce).

[WK16](docs/handoffs/epic-2/WK16.md) compares B97 and Ki11 at 48 new evaluation
loci. The two founders tied at 35 loci with centered 150 bp windows and
16 with the full 1 kb windows. Check the frozen inputs and replay
the results headlessly with `python3 -B tools/test_wk16.py`.

[WK24](docs/handoffs/epic-3/WK24.md) adds separate query-to-many groups with
nested short and full windows. Run `python3 -B tools/test_wk24.py` to
check the splits and `cargo test --locked --release --features wfa2 --example wk24`
to replay every development cost and tied minimum. [WK29](docs/handoffs/epic-3/WK29.md)
completed the final evaluation; those groups are no longer held out.

[WK25](docs/handoffs/epic-3/WK25.md) found a unique short-window winner that
lost at full length. [WK26](docs/handoffs/epic-3/WK26.md) instead prunes only
proven nonwinners, preserving the exact minimum and every tied ID.
Run `cargo run --locked --release --features wfa2 --example wk_rank`
for synthetic and development groups, or `python3 -B tools/test_wk_rank.py`
to replay the shared CPU/Metal pilot without hardware. This minimum-only
experiment does not change all-score behavior.

For the [independent-query CPU pilot](docs/handoffs/epic-3/02-exact-alignment/P3A-rank-groups.md), run
`cargo run --locked --release --features wfa2 --example wk_rank -- --groups`.
It compares inline, four- and ten-worker ranking on WK24 development only.
On Apple silicon, the [batched Metal pilot](docs/handoffs/epic-3/02-exact-alignment/P3B-rank-metal.md)
uses `--all-features` and `--metal-groups` to compare submission sizes
and rerun the fixed-bound CPU controls.

## Benchmarks

These experiments run separately from the original frozen benchmark plans.
Each takes a round number (`1` or `2`):

- [Experiment 1](docs/poc/experiment-1/README.md): synthetic CPU/GPU crossover
  heatmap (`--sweet-spot` and `--sweet-spot-full`).
- [Experiment 2](docs/poc/experiment-2/README.md): long insertions and deletions
  (`--structural` and `--structural-50k`).
- [Experiment 3](docs/poc/experiment-3/README.md): four-way structural
  preprocessing comparison (`--preprocess` and `--preprocess-50k`).

Check the [WK07 report format and comparison rule](docs/handoffs/epic-1/WK07.md)
headlessly. After parity passes, run a smoke check on Apple silicon:

```sh
cargo test --locked --test bench_report
cargo run --locked --release --all-features -- bench --smoke
```

The runner writes JSON Lines to stdout. Use `--workers N` for the CPU pool
and recovery, or `--maize` for separate frozen development workloads. For
the full matrix use `bench --full`; add `--parity-verified` only after
verifying this machine and build. Smoke runs never declare winners.

Use `bench --profile-metal` for the [WK09 paired replay](docs/handoffs/epic-2/WK09.md).
It compares ordinary and instrumented Metal on three fixed WK08 workloads
and reports host phases and optional device timestamps without declaring a winner.

Use `bench --workgroup-sizes` for the [WK10 lane comparison](docs/handoffs/epic-2/WK10.md).
It tests supported widths of 16, 32, 64 and 128 lanes with one pair per
workgroup. After all-width parity passes, add `--parity-verified` for
release decisions against the unchanged 64-lane default.

Use `bench --score-limits` for the [WK11 storage comparison](docs/handoffs/epic-2/WK11.md).
It holds width at 64 lanes and measures inclusive limits 32, 64, 128 and
288, including exact CPU recovery. Add `--parity-verified` only after
all-limit parity passes. Ordinary scoring still uses the original bound.

Use `bench --extensions` for the [WK12 match-loop comparison](docs/handoffs/epic-2/WK12.md).
It pairs ordinary and profiled runs of scalar bytes, word-wise bytes and
two-bit DNA. Only ordinary latency counts toward `--parity-verified`
decisions. The scalar byte loop remains the default.

Use `bench --pairs-per-group` for the [WK13 sharing comparison](docs/handoffs/epic-2/WK13.md).
It divides 64 lanes among one, two or four pairs at the same inclusive
limit of 32. Mixed workloads also time grouping and restoring input order.
Run parity before adding `--parity-verified`. Ordinary scoring still uses
one pair per workgroup.

Use `bench --async-batches` for the [WK14 transport comparison](docs/handoffs/epic-2/WK14.md).
It measures isolated calls and eight-batch streams with one or two
outstanding Metal submissions. Only stream throughput is eligible for
`--parity-verified` decisions. The public scorers remain synchronous.

Use `bench --crossover-plan` to inspect [WK15](docs/handoffs/epic-2/WK15.md)
without a GPU. `bench --crossover` screens inline WFA2 and pools of 2,
4, 6, 8 and 10 against two-bit Metal, then repeats the frozen comparisons
on fresh synthetic inputs. Recovery always uses four workers. Run release
parity before adding `--parity-verified`.

Use `bench --selection` for the [WK19 M5 comparison](docs/handoffs/epic-2/WK19.md).
It times a frozen rule against inline WFA2, ten workers and two-bit Metal.
Run release parity before adding `--parity-verified`. Replay the retained
evidence without a GPU with `python3 -B tools/test_wk19.py`.

Use `bench --packed-limits` for the [WK20](docs/handoffs/epic-3/WK20.md)
byte/two-bit by score-limit sweep. [WK21](docs/handoffs/epic-3/WK21.md)'s
`bench --metal-variance` pairs ordinary and profiled calls before and
after 60 seconds of Metal load. Both use ten-worker WFA2 and four recovery
workers. Follow the handoffs for parity, host labels and independent launches.
Replay both pilots headlessly with `python3 -B tools/test_wk_controls.py`.

Three opt-in all-score experiments share paired WFA2 and two-bit Metal
controls: [WK22](docs/handoffs/epic-3/WK22.md) `bench --progressive` retries
only capacity misses, [WK23](docs/handoffs/epic-3/WK23.md) `bench --similarity`
groups by sampled matches, and [WK28](docs/handoffs/epic-3/WK28.md)
`bench --hybrid` compares sequential and concurrent splits. Replay the
pilots with `python3 -B tools/test_wk_adaptive.py`. These single launches
do not establish winners or change the explicit backend recommendation.

[Long maize prescreen](docs/handoffs/epic-3/01-prescreen/01-baseline.md) compares length
bypass, masked and unmasked 21-mer chains, and certified single gaps.
On 2,048 held-out mixed pairs, length alone avoided 128 of 156 Metal
misses. Chaining avoided another 15 but increased total time. The
anchor-forced gap estimates are diagnostics only. Replay the evidence
with `python3 -B tools/test_wk_adaptive.py` or prepare the
[external inputs](testdata/golden/maize-gaps/protocol.md) for the
opt-in `bench --prescreen` development run.

`ExactScorer::score_with_length_bypass` sends proven capacity misses
directly to the configured WFA2 pool. Use `ExactScorer::score` for raw
Metal statuses on every pair. The [worker-matched comparison](docs/handoffs/epic-3/01-prescreen/P1-length-bypass.md)
(`bench --length-matched`) uses the same four or ten workers for bypass
and recovery in each comparison.

The [Phase 3 results](docs/poc/wavekernel-phase-3.md) separate exact ranking
from returning every score. [WK29's rested evaluations](docs/handoffs/epic-3/WK29.md#rested-results)
confirmed full-window CPU ranking with all ties and the 6,001 bp
[excess-cost policy](docs/handoffs/epic-3/02-exact-alignment/P1C-excess-wavefront.md). [Epic 4 P1](docs/handoffs/epic-4/P1-cpu-cutoff.md)
then confirmed the 2,000 bp extension on different loci. Run the offline
WK29 checks with `python3 -B tools/test_wk29.py`.

