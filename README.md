# WaveKernel

WaveKernel asks when a batch of exact, score-only global alignments runs faster
on an Apple silicon GPU than on the same Mac's CPU, including CPU fallback.
See the [experiment plan](https://github.com/maize-genetics/wavekernel/issues/1).

The package currently provides a Rust library scaffold and CLI help. It does
not compute scores or report performance yet.

## Build and verify

Install [rustup](https://rustup.rs/) and a system linker (Xcode Command Line
Tools on macOS, or `build-essential` on Ubuntu). From the repository root,
run the same checks as the headless Linux CI job:

```sh
cargo build --locked
cargo run --locked -- --help
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

On first use, rustup installs Rust 1.96.1 and the matching rustfmt and Clippy
from `rust-toolchain.toml`. Keep `Cargo.lock` in version control. The default
build has no external crate dependencies and needs no Metal device, WFA2
installation, or sequence data.

The optional Cargo features `gpu` (wgpu on Metal) and `wfa2` (native CPU
reference) are reserved for the upcoming backends. Both are off by default.
`cargo build --locked --features gpu,wfa2` currently checks only the feature
declarations; it does not exercise either backend.

## Inputs and outputs

- Commit small, reproducible fixtures under `testdata/golden/`. For hand
  cases, record the expected result and derivation. For generated cases,
  keep the generator version, command, seed and SHA-256 checksums alongside
  the inputs.
- For maize, freeze eligibility and holdout rules in `docs/maize-controls.md`
  before scoring. Record source URLs, assembly versions and checksums, locus
  and decoy IDs, coordinates, strand, split and exclusions with the frozen
  `testdata/golden/maize/manifest.tsv`. Keep synthetic examples separate.
- Use `data/` for local downloads and full assemblies, `target/` for Cargo
  products and `runs/` for scratch measurements. Git ignores all three.

## Experiment records

- Record design decisions and rationale in `docs/decisions/`. Put handoffs
  in `docs/handoffs/WKNN.md` with exact commands, versions, verification
  results and open questions for the next task.
- Use `docs/parity-ledger.md` for correctness evidence: input checksums,
  backend and hardware, limits, completion and fallback counts, and any
  disagreements before and after recovery.
- Publish the benchmark method and conclusions in
  `docs/poc/wavekernel-benchmark.md` with the machine-readable trials alongside
  it. A headless CI pass is not evidence of Metal execution.
