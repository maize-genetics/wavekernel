# WaveKernel

Experimental WFA implementation to run on MPS

## Build and test

Install [rustup](https://rustup.rs/). You’ll also need Xcode Command Line Tools
on macOS or `build-essential` on Ubuntu. Tests currently need no GPU or external data.

```sh
cargo build --locked
cargo test --locked
cargo run --locked -- --help
```

See [WK03](docs/handoffs/WK03.md) to build the optional WFA2 CPU reference or reproduce the maize panel.

