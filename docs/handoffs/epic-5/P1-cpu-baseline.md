# Epic 5 P1 · 100 kb CPU baseline

**P1 smoke passed on 18 December 2026.** All 50 ordered Rust scores matched
the archived C observations, including the unequal lengths. The same IDs
and costs survived 1, 4 and 10 workers, reuse, swapping query/candidate and
reversing batch order. This is a synthetic development result, not an
independent performance confirmation or a result on maize.

Replay the [compact evidence](P1-smoke.jsonl) from the repository root:

```sh
python3 -B tools/wk_long.py replay docs/handoffs/epic-5/P1-smoke.jsonl
```

This needs Python 3.9+ and the [handoff](wavekernel-100kb-handoff.md) beside
the evidence. No binary, external data, network or GPU is required. The
summary matched local replay of the raw records exactly.

## What ran

Apple M5, 24 GiB, macOS 26.6.2 arm64, AC, low power mode off. No operator
rest attestation. Release Rust 1.96.1, WFA2 2.3.5, no heuristics, one
native thread per active worker. Exact end-to-end cost: match 0, mismatch 1,
gap of length k costs k+1, including terminal gaps. No local alignment,
screening, trimming, routing or device submissions.

Each row is a fresh process, one inline scorer, one cold warmup at trial 0
and five distinct measured inputs. The same five backgrounds recur across
rows. Both lengths are 100,000 except IDs 35–44 (100,000 / 95,000).
Times are ms; nearest-rank p95 is the maximum of five. RSS is the process
high-water mark, not the aligner's allocation.

| Job / IDs | Changes | Cost | Median score | p95 score | Median pipeline | Peak MiB |
|---|---|---:|---:|---:|---:|---:|
| 0 / 0–4 | Identical | 0 | 0.0091 | 0.0094 | 0.106 | 3.08 |
| 1 / 5–9 | 100 substitutions | 100 | 0.0290 | 0.0300 | 0.118 | 3.11 |
| 2 / 10–14 | 250 substitutions | 250 | 0.0931 | 0.0948 | 0.174 | 3.11 |
| 3 / 15–19 | 300 substitutions | 300 | 0.118 | 0.119 | 0.197 | 3.11 |
| 4 / 20–24 | 1,000 substitutions | 1,000 | 1.107 | 1.158 | 1.176 | 3.22 |
| 5 / 25–29 | 5,000 substitutions | 5,000 | 24.295 | 24.386 | 24.354 | 4.28 |
| 6 / 30–34 | 10,000 substitutions | 10,000 | 98.088 | 98.466 | 98.152 | 5.70 |
| 7 / 35–39 | 5 kb deletion | 5,001 | 22.611 | 22.729 | 22.673 | 4.22 |
| 8 / 40–44 | Same deletion + 950 substitutions | 5,951 | 33.916 | 33.987 | 33.977 | 4.64 |
| 9 / 45–49 | 5 kb deletion + separate 5 kb insertion | 10,002 | 93.603 | 93.672 | 93.667 | 5.70 |

The score clock covers `CpuScorer::score`, including backend return checks.
Pipeline runs from `Pair::new` / `Batch::new` through serialization of
ordered `[id,cost]` records to memory. Generation, input hashing, scorer
creation, validation against the oracle and file I/O are outside it. Replay
also reports generation, construction, setup, first score, serialization
and throughput in pairs/s and total input bases/s. For identical inputs,
construction alone took 0.097 ms, much longer than the score itself.

**Throughput.** The 8/32/128 panels are nested prefixes of 128 distinct
100,000 / 100,000 pairs with 1,000 substitutions, seeded by `20261218 + id`
for IDs 100–227. One checked cold call then five repetitions of each panel.
These are timing repeats, not new inputs. Entries below are **1 / 4 / 10**
workers; they parallelize independent pairs, not one alignment.

| Pairs | Median scoring ms | Score pairs/s | Peak MiB |
|---:|---:|---:|---:|
| 8 | 8.14 / 2.36 / 2.05 | 982 / 3,395 / 3,894 | 4.47 / 5.73 / 8.41 |
| 32 | 35.19 / 9.40 / 6.84 | 909 / 3,405 / 4,679 | 9.77 / 11.02 / 13.67 |
| 128 | 130.47 / 38.75 / 25.78 | 981 / 3,303 / 4,965 | 30.95 / 32.19 / 35.08 |

The separate 50-pair mixed parity job had only **one** post-warmup forward
call (1,376.12 / 429.86 / 274.26 ms), then a swapped, reverse-order check.
Its peak was 16.33 / 25.19 / 42.95 MiB. Do not treat this one observation
as a latency distribution. Across 22 processes, all 3,534 logged pair
results including warmups completed, with zero bypasses, restarts or
validation failures. Single trial-zero inputs also had an untimed inline
recheck. The 60 s watchdog applies to each entire child, not each call.
`wait4` peak RSS is checked against 1 GiB before advancing, not a hard
allocation limit. No timeouts or budget failures.

## Verification and reproduction

Started on `main` at `44f16924c02f6f3e9d3ef380e496f33f925aa3db`, with only
the supplied handoff untracked. Compared against `c3a04c5`: Epic 4 added
explicit CPU policies and further reservations. Both excess policies still
require lengths ≤14,000. No library, dependency, publication, default
feature, short-panel policy or reservation changes. New code:
[example](../../../examples/wk_long.rs), its [feature gate](../../../Cargo.toml),
[reference tests](../../../tests/reference.rs), [launcher and replay](../../../tools/wk_long.py),
[damage tests](../../../tools/test_wk_long.py).

The Python launcher builds the `wfa2`-only example and runs each worker
in isolation. Use a fresh destination; even an existing empty one is refused.
The optional C reproduction uses the locally cached pinned source, Apple
Clang 21.0.0 `-O3`, and the three SHA-checked appendix payloads. Its 87-file
source check passed. Clang emitted warnings in upstream C; no build failures.

```sh
set -eu
export CMAKE="$PWD/target/wk03-tools/cmake/data/bin/cmake"  # local 3.31.6; omit if on PATH
stamp=$(date +%Y%m%d-%H%M%S)
pilot="runs/long100-pilot-$stamp"
out="runs/long100-$stamp"
export WFA2_SRC="$HOME/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/biodiff-wfa2-sys-2.3.5/WFA2-lib"
python3 -B tools/wk_long.py pilot --out "$pilot"
python3 -B tools/wk_long.py smoke --out "$out" --fixtures "$pilot/fixtures.tsv"
python3 -B tools/wk_long.py replay "$out"
python3 -B tools/test_wk_long.py
```

For CPU smoke without a separate C build, omit `pilot` and `--fixtures`
with its argument. The ordered export must still match SHA-256
`7e2c77c5484052d100933eb8bc9959e39a42f3cda11502012ac250658bd738cb`.
Both local launches also compared the entire Rust export byte-for-byte
with `runs/long100-pilot-20261218-01/fixtures.tsv`. Each condition resets
the generator to `20261218 + trial`. Scores are checked by trial against
the archived Linux rows, not inferred from edits. Inline WFA2 is the
control for additional throughput inputs. Small DP tests are independent
of WFA2; C and Rust share the same native algorithm.

Local raw replay: `python3 -B tools/wk_long.py replay runs/long100-20261218-02`.
The initial rehearsal `runs/long100-20261218-01` established the extra
warmup and throughput digest pins; same binary, also replayed. The second
launch used the final checks; its compact evidence was exported with
`replay runs/long100-20261218-02 --save docs/handoffs/epic-5/P1-smoke.jsonl`.
The first record stores host, command, revision, binary, lock and patch
hashes. Directory replay additionally checks the actual artifacts, raw
JSONL and empty error logs. Compact replay verifies the seal, schedule,
input and ordered result digests, costs, units, timings and budgets; it
does not regenerate bases, execute the scorer or validate a CIGAR.

**Checks passed.** Ran the handoff's baseline commands plus the following
coverage (commands below include the post-change reruns). CMake was absent
from PATH; the existing WK03 install worked. No missing prerequisites.

```sh
python3 -B tools/test_wk_excess.py
python3 -B tools/test_wk_tiled.py
python3 -B tools/test_wk29_panel.py
cargo test --locked
cargo test --locked --release --features wfa2 --lib --test reference --example wk_long
cargo test --locked --features wfa2 --doc
cargo check --locked --features maize
cargo check --locked --features gpu
cargo check --locked --features gpu,wfa2
cargo check --locked --all-features --all-targets
python3 -B tools/check_maize_gaps.py --with-data
python3 -B tools/wk29_panel.py check --with-data
python3 -B tools/p1_panel.py check --with-data
cargo test --locked --release --all-features --lib tiled_metal_edges -- --ignored --nocapture
cargo test --locked --release --all-features --test gpu_batch --test gpu_score --test parity -- --test-threads=1
cargo clippy --locked --release --features wfa2 --example wk_long --test reference -- -D warnings
cargo fmt --all -- --check
git diff --check
```

Default: 67 passed, 2 ignored. WFA2 library/reference/example: 68 passed,
8 ignored; 2 doctests passed. Metal edge plus integration: 20 passed on
the existing workloads only. The new Python suite passed 11 tests,
including resealed damage. Rust coverage includes 3,969 ordered tiny DP
pairs, mixed and repeated jobs, terminal and interior gaps, invalid offset
99,999, offsets 65,535/65,536 and duplicate IDs.

## Remaining matrix and handoff

- **Length:** 100 kb at 0/0.1/1/5% covered. 10/25/50/250 kb unrun.
- **Cost:** Rust covered 0/100/250/300/1,000/5,000/10,000. Rust 1–5 and
  287–289 unrun; the C edge probe covered those values.
- **Gaps:** pilot cases in both orientations only. Full P3 boundaries,
  split, terminal and noisy matrix unrun as measurements.
- **Stress:** repeat and mixed-size correctness checks only. Near repeats,
  clustered edits and one-expensive-among-easy timing unrun. All seeds
  above are development only; no confirmation seeds or loci consumed.

**P2 probe.** The appendix replayed all 50 C paths and 65 edge paths
through both endpoints. On all five backgrounds at each of 0–4
substitutions, `cigar->score` was `INT32_MIN` despite success (25/25).
It was populated at 5, 10, 16, 32, 64, 287, 288 and 289 (40/40).
`wavefront_bialign_base` in pinned `wavefront_bialign.c` appends the base
CIGAR and returns status without assigning the outer score. Treat the
sentinel as missing metadata, not zero; never infer a fixed cutoff.
Local evidence: `edge.tsv` and `local.tsv` in the pilot directory.

**P6 inventory only.** `maize_gaps.sources` verified all five assemblies,
the B73 EDTA annotation and Dryad archive against the
[source lock](../../../testdata/golden/maize-v3/panel/sources.tsv) using
`${TMPDIR}/wavekernel-wk03`, `data/wk16` and the WK03 archive in `testdata`.
All 24 chr1–6 member digests matched. Parsed `alignable_region` counts:
B97 118,227; Ki11 133,694; CML247 135,812; Oh43 123,008. These are block
counts, not available loci. No new intervals extracted, reserved or scored.
Start with `tools/p1_panel.py::exclusions`, then explicitly add the
[2,176 Epic 4 spans](../../../testdata/golden/p1-gaps/manifest.tsv) on both
assemblies with flanks and pair fingerprints, plus any subsequent
reservations. Merge nested overlaps and keep chr7–10 reserved.

| Phase | Status and evidence | Next decision |
|---|---|---|
| P1 | Synthetic smoke passed; [records](P1-smoke.jsonl) | Keep plain WFA2 as control; stage the remaining cells above. |
| P2 | C regression reproduced above; Rust path unimplemented | Own and replay operations; verify unset metadata with score-only WFA2. |
| P3 | Untested; P1 gap controls only | Compare exact trimming and long excess eligibility against intact WFA2. |
| P4 | Untested | Require evidence of avoidable work before screening. |
| P5 | Existing Metal regression checks only | Check runtime capacity and long-pair parity separately. |
| P6 | Inventory verified above; real long pairs untested | Build the joint ledger before sampling. |
| P7 | Untested beyond 100 kb | Stage one 250 kb pair at a time under the same budgets. |

**Recommendation.** All ten tested synthetic workloads can be scored
exactly on this M5, with inline medians from 0.009 to 98.088 ms and
3.08–5.70 MiB peak process RSS. Rust callers still get scores only.
Returning a path requires separate traceback, ownership, replay and sometimes
a second score call. More workers increased observed throughput on these
batches, but no competing algorithm or rested paired comparison ran.
No optimization or default change is justified by this smoke test.
