# Epic 5 P2 · Checked 100 kb CPU alignments

**Passed on synthetic development inputs, 18 December 2026.** All 50
[pilot](wavekernel-100kb-handoff.md#p2) pairs and 60 additional boundary
pairs returned the expected exact cost and both global endpoints in both
orientations. Independent Python replay accepted all 396 exported CIGARs,
including warmups and diagnostic repeats. No maize loci were sampled or
consumed. This is not a rested comparison or a performance recommendation.

From the repository root:

```sh
cargo run --locked --release --features wfa2 --example cpu_path
python3 -B tools/wk_paths.py replay docs/handoffs/epic-5/P2-paths.jsonl
```

The [consumer example](../../../examples/cpu_path.rs) prints ID 42, cost 15,
query `0..100000`, candidate `0..99996` and an abbreviated 23-run CIGAR
including `4I`. [Compact replay](P2-paths.jsonl) needs only Python 3.9+,
the repository tools and the archived handoff. It regenerates input digests,
checks the seal, schedule, controls, endpoints, output sizes, timings and
budgets. It cannot revalidate operations without the raw records.

## Calling convention and verification

Use `wavekernel::cpu::CpuAligner::new()` once, then `align(&pair)` for each
validated `Pair`. The owned `Alignment` includes the caller ID, exact `cost`,
exclusive `query_end` and `candidate_end`, `runs` and `rescored`. A result
survives subsequent calls and dropping both the inputs and the handle.
The candidate is the reference (WFA2 pattern); the query is the read (text).
`=` and `X` consume both, `I` consumes query only and `D` candidate only.
For query `GTTAC` and candidate `GAC`, the path is `1=2I2=`; swapping gives
`1=2D2=`. Both cost 3. Tied optima need not have identical breakpoints.

The [native wrapper](../../../src/cpu.rs) uses `compute_alignment` with
`wavefront_memory_ultralow` from `biodiff-wfa2-sys` 2.3.5. The score and
path handles share end-to-end span, match 0, mismatch 1, gap opening 1,
extension 1, one native thread and no heuristics. The status, CIGAR pointer,
offsets, capacity, operation count and available native endpoints are
checked before reading the valid range. [Path conversion](../../../src/cpu/path.rs)
copies that range into owned coalesced runs, translates raw `M` to `=`,
checks the actual bases, consumes both sequences and recomputes the affine
cost with checked counters. Two empty strings have no runs. Invalid paths
fail with `CpuError::InvalidPath`; inconsistent populated scores fail with
`InvalidScore`. Downstream exhaustive matches on `CpuError` need the new
variant. Score-only calls do not create a path handle or perform traceback.

**Missing metadata.** In pinned WFA2,
[`cigar_clear`](https://github.com/Marco-Sola-Lab/WFA2-lib/blob/cf3eb92dd0aa9bf067d5488a606d8c91173e74eb/alignment/cigar.c#L79-L90)
resets the score to `INT32_MIN` and endpoints to −1.
[`wavefront_bialign_base`](https://github.com/Marco-Sola-Lab/WFA2-lib/blob/cf3eb92dd0aa9bf067d5488a606d8c91173e74eb/wavefront/wavefront_bialign.c#L155-L184)
appends operations and returns without assigning the outer score. The
successful level-zero breakpoint path sets it. Rust reproduced the
[P1 C probe](P1-cpu-baseline.md): 25/25 measured forward fields unset at
0–4 substitutions, 0/40 unset at 5, 10, 16, 32, 64, 287, 288 and 289.
Zero is shared with the pilot. Only the sentinel triggers a separate,
unbounded score-only check on the original pair. There is no cutoff or
assumption of zero. All 90 such calls across the 396 paths agreed.

## M5 development measurements

Apple M5, 24 GiB, macOS 26.6.2 arm64, AC, low power mode off, Rust 1.96.1
release. One fresh process per condition, one inline worker, trial 0 cold,
trials 1–5 measured. Each trial resets the P1 generator to `20261218 + trial`;
the same five backgrounds recur across conditions. The pilot export matched
the pinned SHA-256. The C pilot was not rebuilt in P2. Each input was also
regenerated separately in Python. Sequence lengths are 100,000 / 100,000
except the two unbalanced deletion conditions (100,000 / 95,000).

Pilot medians in ms; p95 is the maximum of five. Bytes are median full ASCII
CIGAR length, not Rust heap size. RSS is the **whole process** high-water
mark, including the score control, both path and verifier handles, retained
results and export. It does not isolate the path allocation.

| Planted changes | Cost | Score | Trace | Encode | Validate | Owned | p95 owned | Bytes | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Identical | 0 | 0.0092 | 0.0287 | 0.0400 | 0.0120 | 0.0795 | 0.0804 | 7 | 4.72 |
| 100 substitutions | 100 | 0.0210 | 0.0398 | 0.0263 | 0.0028 | 0.0706 | 0.0723 | 634 | 5.36 |
| 250 substitutions | 250 | 0.0700 | 0.1055 | 0.0277 | 0.0037 | 0.1406 | 0.1463 | 1,467 | 6.33 |
| 300 substitutions | 300 | 0.0963 | 0.1398 | 0.0288 | 0.0039 | 0.1739 | 0.1788 | 1,728 | 6.63 |
| 1,000 substitutions | 1,000 | 1.0341 | 1.1972 | 0.0357 | 0.0075 | 1.2312 | 1.2675 | 5,239 | 8.20 |
| 5,000 substitutions | 5,000 | 24.2738 | 27.1693 | 0.0736 | 0.0493 | 27.5156 | 27.9804 | 22,010 | 9.00 |
| 10,000 substitutions | 10,000 | 100.2632 | 109.3930 | 0.1200 | 0.0923 | 110.1645 | 126.1887 | 39,470 | 12.25 |
| 5 kb deletion | 5,001 | 22.7287 | 17.7904 | 0.0234 | 0.0020 | 17.8869 | 17.9505 | 17 | 8.66 |
| Deletion + 950 substitutions | 5,951 | 33.7629 | 31.5088 | 0.0368 | 0.0088 | 31.5055 | 31.5640 | 4,997 | 10.23 |
| Separate 5 kb deletion and insertion | 10,002 | 93.4514 | 83.1881 | 0.0254 | 0.0034 | 83.6864 | 83.8969 | 28 | 11.45 |

The fixed call order was `CpuScorer::score`, `CpuAligner::align` (owned),
`align_profiled` (trace, encode, validate) and a swapped `align` check.
Owned measures through the returned result, including replay and any
rescore. Trace includes native generation and buffer checks. Encode copies
and coalesces operations. Validate includes replay and any rescore. The
three stages come from a **separate** diagnostic call, so do not sum their
medians to estimate owned latency. Preparation, handle creation, formatting,
I/O and external validation are outside these clocks. Replay also reports
cold latency, setup, pairs/s, input bases/s and the 12 additional cases.
At 287/288/289 substitutions the owned medians were 0.1648/0.1651/0.1669 ms.

There were 110 distinct measured forward pairs, 22 warmups, 132 control
calls, 396 path calls and no validation failures or budget overruns. Each
child had a 60 s watchdog and a 1 GiB peak RSS check at exit. A lower path
median than the score control on the three gapped workloads is descriptive:
different outputs, fixed order, no operator rest attestation or A/B rounds.
Keep `CpuScorer` for cost-only callers. Request a path when it is needed.

## Reproduction and checks

Started clean on `main` at `7c2cdcb727ebecfdad0ea55b07b27790626716ba`
after P1. The first evidence record includes the source patch, binary and
lock hashes, exact launch, host and power settings. No dependency, default
feature, publication, short-window policy or ranking changes.

```sh
set -eu
export CMAKE="$PWD/target/wk03-tools/cmake/data/bin/cmake"  # omit if on PATH
out="runs/long100-paths-$(date +%Y%m%d-%H%M%S)"
python3 -B tools/wk_paths.py smoke --out "$out"
python3 -B tools/wk_paths.py replay "$out"
```

The [worker](../../../examples/wk_long/paths.rs) extends the existing
[example](../../../examples/wk_long.rs). The [launcher](../../../tools/wk_paths.py)
shares [P1's process and evidence checks](../../../tools/wk_long.py).
Directory replay checks the local artifacts and empty error logs and
independently parses all raw CIGARs against regenerated bases, including
cost and run boundaries. Raw and compact summaries agreed exactly.

The first launch (`runs/long100-paths-20261218-01`) stopped at sandboxed
`sysctl` before measurements. A five-case rehearsal in
`runs/long100-paths-check-20261218` passed; excluded from the report.
The full run used host access for `sysctl` and `pmset`. Recheck locally:

```sh
python3 -B tools/wk_paths.py replay runs/long100-paths-20261218-02
```

Exported with `--save docs/handoffs/epic-5/P2-paths.jsonl`. Raw logs and
full operations remain under ignored `runs/`. Tests and checks passed:

```sh
cargo test --locked
cargo test --locked --release --features wfa2 --lib --test reference --example wk_long --example cpu_path
cargo test --locked --features wfa2 --doc
cargo check --locked --all-features --all-targets
cargo clippy --locked --release --features wfa2 --lib --example wk_long --example cpu_path --test reference -- -D warnings
cargo fmt --all -- --check
git diff --check
python3 -B tools/test_wk_long.py
python3 -B tools/test_wk_paths.py
```

Default: 67 passed, 2 ignored. WFA2: 71 passed, 8 ignored, plus 3 doctests.
[Reference coverage](../../../tests/reference.rs) includes all 3,969 tiny
ordered A/C pairs versus independent affine DP, empty inputs, asymmetric
and terminal gaps, offsets 65,535/65,536/99,999, low/high/low reuse and
ownership after drop. Unit tests reject invalid buffer ranges, operations,
zero runs, overflow, wrong bases, endpoints and inconsistent scores.
[Python damage tests](../../../tools/test_wk_paths.py) and P1 replay:
9 and 11 passed. The standalone CIGAR test was separated from the evidence
fixture after an initial pre-export setup failure.

**Next: P3.** Use the intact score-only control and compare exact trimming
before attributing any saving to excess-cost scoring. P4–P7 remain at
[P1 status](P1-cpu-baseline.md#remaining-matrix-and-handoff); no long Metal,
real-data or above-100 kb evaluation in P2.
