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

Reuse `wavekernel::gpu::GpuScorer::new()` across batches. `score(&batch)`
returns exact costs through `score_limit()` inclusive, then `Score::OverLimit`
for higher costs. There is no CPU fallback.

