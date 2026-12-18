# Epic 4 P4 · Explicit Rust CPU policies

**Implemented and tested on development data, 18 December 2026.** Base
`e0477f4e72cc4097f828c23f61b216e2c0069509`. No default-feature, dependency
or publishing changes. No new timing claims, holdouts or consumed loci.

## Calling the crate

Use a local dependency in the caller's `Cargo.toml`, adjusting the path:

```toml
[dependencies]
wavekernel = { path = "../wavekernel", features = ["wfa2"] }
```

With the [native prerequisites](../epic-1/WK03.md), run these from WaveKernel's root:

```sh
cargo run --locked --release --features wfa2 --example cpu_policy
cargo run --locked --release --features wfa2 --example rank_minimum
```

[CPU example](../../../examples/cpu_policy.rs): `Pair::new` borrows uppercase
A/C/G/T slices, including empty slices. `Batch::new` owns the vector of
pairs, not their bytes. IDs are arbitrary `u32` values unique within each
batch. Keep the bytes alive through the call. Each `CpuScorer` owns its
inline aligner (one worker) or private Rayon pool (more than one). Create
and reuse it on one thread. Separate scorers have independent resources;
budget their worker counts together.

`CpuScorer::score_with_policy(&batch, policy)` returns an owned vector in
input order, empty for zero pairs. Every result is `Score::Complete`.
Match costs 0, substitution 1, and a gap of length `k ≥ 1` costs `1 + k`,
including terminal gaps. Invalid input fails validation; construction
errors return `CpuError`, and scoring failures return `BatchError<CpuError>`
without a partial vector. The policy lasts one call:

- `CpuPolicy::Wfa2` is the existing `score(&batch)` behavior.
- `CpuPolicy::Excess6001` uses the [WK29](../epic-3/WK29.md) 6,001 bp cutoff.
- `CpuPolicy::Excess2000` uses the [P1](P1-cpu-cutoff.md) 2,000 bp cutoff,
  independently confirmed on mixed M5 maize at ten and four workers.

Both cutoffs are inclusive through an absolute length difference of 10,000
bp with neither sequence above 14,000 bp. `policy.uses_excess(&pair)`
reports the shared length-only predicate. Eligible pairs use the original
[uncapped scalar sweep](../epic-3/02-exact-alignment/P1C-excess-wavefront.md); all others use WFA2. These
choices never dispatch to a GPU.

[Minimum-only example](../../../examples/rank_minimum.rs): `Ranker::fixed`
accepts one nonempty common-query group. Its inclusive attempt bound is
not a bound on the answer. If no completion establishes a minimum within
the bound, WFA2 resolves the outstanding contenders. All ties retain input
order. This does not produce the full score vector.

**Metal is optional and hardware-dependent.** With `gpu`, `GpuScorer`
reports `OverLimit` above the inclusive score limit. With `gpu,wfa2`,
`ExactScorer::score` preserves raw statuses and recovers only those misses
using plain WFA2. Device errors abort the call. Reuse the scorer to amortize
device creation, pipeline compilation and pool startup. No tiled public API.

## Verification

All three policies matched every inline WFA2 ID and cost on the 2,048
original mixed development pairs at four and ten workers. The respective
excess counts were 0, 35 and 53. This checks the API, not speed. With the
locked development TSV present:

```sh
cargo test --locked --release --features wfa2 --lib bench::adaptive::p1 -- --include-ignored
```

Both examples, both doctests, the [appendix](00-brief.md#appendix--commands-available-at-the-reviewed-revision)
manifest, work-model, Rust feature and local hardware checks passed.
Metal required device access outside the sandbox. The default contract
tests cover invalid bases and duplicate IDs; `tests/reference.rs` checks
policy reuse, independent scorers, ranking errors and tied recovery.
`src/cpu.rs` injects a native failure after a routed pair to check that
an error aborts the batch. Additional checks:

```sh
python3 -B -m unittest discover -s tools -p 'test_wk*.py'
python3 -B -m unittest discover -s tools -p 'test_p[123].py'
python3 -B tools/p1.py replay runs/epic4-p1-confirm-20261218
cargo fmt --all -- --check
cargo clippy --locked --release --all-features --lib --tests --examples -- -D warnings
RUSTDOCFLAGS='-D warnings' cargo doc --locked --no-deps --features wfa2 --lib
```

The P1 replay requires the local archive, not raw bases. Skipped opt-in
WK29 oracle regeneration and optional legacy pilot launches: this change
needs neither new oracle files nor fresh performance measurements.

## Follow-up

P1 independently confirmed; [P2](P2-metal-scaling.md) development only;
[P3](P3-cpu-profile.md) inconclusive for speed. P4 keeps that guidance. P5's
literature comparison is next. WK27 remains untested on NVIDIA/AMD.

For future Kotlin/TASSEL work, specify how stable caller IDs map to
batch-local `u32` IDs, who owns or copies sequence buffers for the duration
of each synchronous call, and where batches end. Keep each ranking group
intact or define how to merge tied minima in order. No C ABI or JNI bridge
is part of this change.
