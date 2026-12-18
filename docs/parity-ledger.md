# WaveKernel parity ledger

## WK08 · 2026-12-15 · passed on Metal

Same Apple M5 release configuration, four recovery workers and inclusive
S = 288 as WK06. Reverified frozen inputs and all three development parity
tests before opening chromosomes 9–10. The WK06 counts and hashes reproduced.

- [Held-out primary and separate challenges](poc/holdout.jsonl): 160 primary
  and 94 challenge pair costs plus the same 254 in reverse-complement
  orientation. Metal completed 366; WFA2 recovered 142. Zero raw, status,
  orientation or merged disagreements. Reverse complements are controls,
  not extra observations.
- [Timing runs and commands](poc/wavekernel-benchmark.md): every Metal
  trial completed all pairs on device; no errors, raw disagreements or
  final disagreements in smoke or full runs. Only the development split
  entered maize timings.

## WK06 · 2026-12-15 · passed on Metal

[Issue #8](https://github.com/maize-genetics/wavekernel/issues/8) ·
[Test inputs and checks](../tests/parity.rs) · [Recovery](../src/fallback.rs)

Both runs agreed on input hashes, statuses and counts. Per run: **66,311
pair evaluations; 66,255 completed on Metal, 56 recovered by WFA2**.
Zero backend errors, wrong GPU costs, wrong capacity classifications, ID
mismatches or wrong merged results. These are correctness cases, not a
workload sample: 65,534 entries repeat a short pair to force a dispatch split.
Neither the fallback fraction nor these timings predict performance.

- Apple M5 integrated GPU, Metal, macOS 26.6.2 (25G83), Rust 1.96.1,
  wgpu 31.0.1. [WK05](handoffs/epic-1/WK05.md) pipeline from `8a173d2`,
  16,384 bytes granted per workgroup, inclusive `S = 288`.
- [WFA2 v2.3.5](handoffs/epic-1/WK03.md), `biodiff-wfa2-sys = 2.3.5`, locked
  release build. A separate one-worker scorer evaluated every input.
  The four-worker recovery pool received only raw `OverLimit` positions.
- The test checks raw completions against WFA2 and `OverLimit` iff the
  optimum exceeds S, then compares every merged ID and cost separately.
  Mixed costs include 287, 288 and 289. The all-miss case checks tied
  minima in input order. The split case has misses on both sides of 65,535.
- Synthetic seed `0x574b3036`: 128 pairs at 150 or 1,000 bases, including
  repeats, substitutions, insertions, deletions and unrelated strings.
  Each is also tested swapped and with both strings reverse-complemented.
- [Frozen development controls](maize-controls.md): 320 self-pairs, 34
  natural substitutions and 14 isolated gaps. The whole manifest was
  integrity-checked, but only chromosome 1–8 development controls were
  scored. No challenge ranking or chromosome 9–10 scoring.

### Reproduce

Use the [WK03 toolchain](handoffs/epic-1/WK03.md) with CMake available. From the
repository root:

```sh
python3 -B tools/check_maize.py
cargo test --locked --features gpu,wfa2 --lib fallback::tests
cargo test --locked --release --all-features --test parity -- --nocapture
```

The library tests inject failures without hardware. They cannot establish
GPU parity. Missing Metal or unavailable/unverified maize inputs mean
**incomplete**, never a pass. A scoring or parity failure writes the ordered
batch to `runs/parity/<case>-S<limit>-<sha256>.tsv`. Preserve that file and
the error log with the environment and seed before changing the implementation.
Any unresolved discrepancy blocks performance claims.

### Second run

SHA-256 covers the exact UTF-8 input TSV, header `id\tquery\tcandidate`,
decimal IDs and LF after every line. `recovery_ns` measures host gathering,
WFA2 and scattering, not the separate oracle or GPU execution.

```text
empty: pairs=0 gpu=0 fallback=0 recovery_ns=0 raw_errors=0 status_errors=0 final_errors=0 sha256=ed41c513104397f45d2acdbc3fe3f07e9f1cda6441576f1760e5fdba0dd3509a
hand: pairs=13 gpu=13 fallback=0 recovery_ns=0 raw_errors=0 status_errors=0 final_errors=0 sha256=88c98f5bba2fcc9f7e1af7196ca0ccc3c79f9ebaa9eb2dd3c853950a6e3dbdeb
mixed: pairs=6 gpu=3 fallback=3 recovery_ns=284791 raw_errors=0 status_errors=0 final_errors=0 sha256=98ec7d94fdd1ebff637118bc6b631676d4338aec8a6a3e2cf76e31f310db02f4
development: pairs=368 gpu=368 fallback=0 recovery_ns=0 raw_errors=0 status_errors=0 final_errors=0 sha256=5a98d1af584308ceff520cb795ab47381724e861a867008ff34f804787a0cf09
all-miss: pairs=3 gpu=0 fallback=3 recovery_ns=249042 raw_errors=0 status_errors=0 final_errors=0 sha256=9d1e701e8c22f0eae3a0bc2231c1db94f8ee75ddb3978c9c246ef1f80e2cf8ca
seeded: pairs=384 gpu=336 fallback=48 recovery_ns=5320125 raw_errors=0 status_errors=0 final_errors=0 sha256=47a5d8be16dd6620c727e48c25330b502cccb57634ca2a80c05dc15a15e9c656
split: pairs=65537 gpu=65535 fallback=2 recovery_ns=177291 raw_errors=0 status_errors=0 final_errors=0 sha256=9b305ed5ff5aea4deb8f95123b3ba886fedda96b9eb395c2af8d5ae677f6ce5a
```
