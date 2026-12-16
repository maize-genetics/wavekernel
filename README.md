# WaveKernel

An experiment in wavefront alignment on Apple silicon using Rust, wgpu and Metal.

## Build and test

Install [rustup](https://rustup.rs/). You’ll also need Xcode Command Line Tools
on macOS or `build-essential` on Ubuntu. Default tests need no GPU or external data.

```sh
cargo build --locked
cargo test --locked
cargo run --locked -- --help
```

See [WK03](docs/handoffs/WK03.md) to build the optional WFA2 CPU reference or reproduce the maize panel.

On an Apple silicon Mac, verify [WK04 batch transport](docs/handoffs/WK04.md)
and [WK05 bounded scoring](docs/handoffs/WK05.md) on a real Metal device:

```sh
cargo test --locked --release --features gpu --test gpu_batch -- --nocapture
cargo test --locked --release --features gpu --test gpu_score -- --nocapture
```

`wavekernel::gpu::GpuScorer` returns exact costs through `score_limit()`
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

## Benchmarks

Check the [WK07 report format and comparison rule](docs/handoffs/WK07.md)
headlessly. After parity passes, run a smoke check on Apple silicon:

```sh
cargo test --locked --test bench_report
cargo run --locked --release --all-features -- bench --smoke
```

The runner writes JSON Lines to stdout. Use `--workers N` for the CPU pool
and recovery, or `--maize` for separate frozen development workloads. For
the full matrix use `bench --full`; add `--parity-verified` only after
verifying this machine and build. Smoke runs never declare winners.

