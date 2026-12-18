# P4 · Equivalent-work CPU comparisons

December 18, 2026 · [Assignment](wavekernel-epic-6-handoff.md#p4) ·
[Driver](../../../tools/wk_long_compare.py) · [Control worker](../../../src/cpu/diagnostic/compare.rs) ·
[Tests](../../../tools/test_wk_long_compare.py) · [Compact development run](P4-compare-01.jsonl)

**Development result:** all 8 compatibility checks and 220 measured processes
passed. All 50 synthetic and 28 maize pairs matched the frozen costs.
Across all panels and repeats, 5,456 checked paths replayed independently.
Zero timeouts, wrong answers, lost IDs or invalid paths. Largest child peak
RSS was 80.17 MiB (strict API paths, ten workers). The optional external
tools were unavailable, so this measures the cost of the WaveKernel
workflow, not its performance relative to another aligner.

## Findings

Milliseconds per complete panel, **score / checked path**. Medians over
`n` cold launches per output and scope. Strict, oversize and scale results
are single observations. Full worker matrix, throughput, peak RSS, p95
and paired differences are printed by replay.

| Panel | Workers | n | In-memory API | Plain FASTA → TSV | Gzip FASTA → TSV |
|---|---:|---:|---:|---:|---:|
| Synthetic ×50 | 1 | 3 | 1,372 / 1,335 | 1,384 / 1,354 | 1,403 / 1,370 |
| Synthetic ×50 | 4 | 3 | 507 / 489 | 521 / 506 | 537 / 550 |
| Synthetic ×50 | 10 | 3 | 404 / 396 | 419 / 417 | 439 / 437 |
| Strict ×16 | 1 | 1 | 4,602 / 5,876 | 4,666 / 5,828 | 4,661 / 5,843 |
| Strict ×16 | 4 | 1 | 1,811 / 2,429 | 1,847 / 2,432 | 1,882 / 2,450 |
| Strict ×16 | 10 | 1 | 1,875 / 2,445 | 1,912 / 2,435 | 1,903 / 2,704 |
| Short ×8 | 1 | 3 | 804 / 954 | 812 / 958 | 814 / 961 |
| Oversize ×4 | 1 | 1 | 4,736 / 5,456 | 4,795 / 5,435 | 4,802 / 5,430 |
| Repeated stream ×128 | 4 | 3 | 1.15 / 3.09 | 21.88 / 23.52 | 67.75 / 70.60 |

- **Strict maize:** four workers are a reasonable starting point for
  this panel. Ten did not improve the plain command here. At four workers
  the plain command took 36.16 ms more than the API for scores and 3.21 ms
  more for paths. At one worker the path difference was −47.95 ms. These
  independent launches are too noisy to attribute small differences to parsing.
- **Native stages:** in the serial strict path diagnostic, traceback took
  5,807.05 ms, run encoding 1.38 ms, validation 0.54 ms and diagnostic
  serialization 2.32 ms. The validation clock includes missing-score
  rechecks for IDs 4 and 13. Synthetic IDs 0–4 also required rechecks.
  Retain the checks; native traceback dominates this strict pass.
- **Stream:** the same easy pair repeated 128 times is a different workload.
  Four-worker plain scores reached 5,851 pairs/s (1.170 billion combined
  bases/s), p95 22.31 ms and peak 9.98 MiB. Gzip reached 1,889 pairs/s,
  p95 68.08 ms and peak 10.00 MiB. Plain input saved a paired median
  46.06 ms for scores and 47.08 ms for paths versus gzip. Input and
  output costs matter here even though the compute calls are short.
- **Separate feasibility probes:** oversize used `--max-bases 110000`.
  At 250 kb, 500 kb and 1 Mb per side, one constant sequence against
  a copy with one terminal substitution cost 1 each. Plain score / path
  times were 7.80 / 7.64, 8.23 / 8.54 and 9.20 / 9.48 ms respectively.
  These check length handling, not performance on divergent intervals.

## Reproduce

From the repository root, with Python 3.9+:

```sh
python3 -B tools/wk_long_compare.py replay docs/handoffs/epic-6/P4-compare-01.jsonl
python3 -B tools/test_wk_long_compare.py
```

Replay uses the pinned Epic 5 references, not the original assemblies, a
compiler, external tools or Metal. It checks the seal, schedule, compatibility
verdicts, settings, canonical input hashes, ordered result digests, timing
units, stage budgets, memory, statuses and control recheck records. It cannot
replay bases or infer path validity from a digest. Run the pilot to recheck
the actual operations.

One command builds both release targets and runs the CPU controls and CLI.
Requires Rust, the WFA2 C build prerequisites, the local verified
`data/long-p6-dev` cache, Unix `wait4` and on macOS access to `sysctl`
and `pmset`. Use a fresh file; prior evidence is never replaced.

```sh
python3 -B tools/wk_long_compare.py run "docs/handoffs/epic-6/P4-compare-$(date +%Y%m%d-%H%M%S).jsonl"
```

## Compatibility

The gate runs before any panel timing. All eight CPU arms must first return
15 known answers: identity, one mismatch, lengths 1 and 3 of leading,
internal and trailing gaps in each direction, and a cost of 32,768.
The last case has disjoint constant alphabets of equal length: every query
base costs at least one, and all substitutions attain the bound. This catches
signed 16-bit saturation. The tests inject linear gaps, free suffixes,
saturation, inverted signs, swapped operations and truncated output.

| Adapter | Verdict | Meaning and limits |
|---|---|---|
| `api-score` | Compatible | `CpuScorer::score` on intact ordered batches; no cutoff, prefilter or heuristic. |
| `api-path` | Compatible | `CpuAligner::align`, including owned extended CIGAR, validation and any missing-score recheck. |
| `plain-{score,path}`, `gzip-{score,path}` | Compatible | Same endpoints and objective, including actual CLI file publication. |
| `native-{score,path}` | Compatible diagnostic | One worker, pinned WFA2 2.3.5 in the same control binary. Instrumented native stages, not a competing library or standalone C executable. |
| KSW2 | Untested | No `ksw2` executable, discoverable library or Python module. Require end-to-end, wide unsaturated arithmetic, correct gap convention, no restrictive band or early termination. |
| Parasail | Untested | No `parasail_aligner`, discoverable library or module. Verify global NW semantics, first gap base cost 2, extension 1, width, saturation flags and traceback separately. |
| minimap2 | Untested | No executable, discoverable library or `mappy` module. Mapping is not an exact global comparator. Report index construction once and state reuse, primary/secondary policy, strand, mapped fraction, spans and partial coverage separately if added. |
| WFA-GPU | Deferred | [WK27](https://github.com/maize-genetics/wavekernel/issues/37) needs a same-host NVIDIA comparison. |

Detection is not certification. A newly detected external package stays
untested until a version-specific adapter verifies its semantics. No external
or quadratic reference was launched. Even one dense 100,001² matrix of
32-bit cells would need over 37 GiB before extra states or traceback.

## What was timed

`P4-compare-01` started at `9228745`, Apple M5, 24 GiB, macOS 26.6.2,
AC, low-power mode off, rustc 1.96.1. Locked release builds, `wfa2` only.
The first record contains the source patch, lockfile and binary hashes,
build commands, CLI argument templates, limits and power snapshot. No
rest attestation or two-round confirmation. No new loci or ledger changes.

- The canonical SHA-256 covers ordered `id<TAB>query<TAB>candidate<LF>`
  rows. Synthetic regeneration must also match the pinned complete export.
  The API consumes these rows; both FASTA encodings derive from them.
  Historical maize orientation is B73 query, founder reference. CLI IDs
  restart at zero; FASTA names preserve source IDs. Cost is minimized with
  match 0, mismatch 1, and `k + 1` per gap, including terminal gaps.
- Process per arm per trial, 60 s watchdog, post-exit 1 GiB peak RSS
  threshold, not a hard limit. P3 cold runs provided the pilot budget.
  Errors stop the run and leave unsealed evidence; timeouts have no result.
  Inputs, compressed files and raw outputs are temporary. No oracle cost
  enters the worker. Before compaction, compare every ordered output with
  the stored costs or known answers and replay every path against both
  inputs with [the independent checker](../../../tools/wk_paths.py).
  Tied placements need not be identical.
- API `elapsed` sums calls on prevalidated in-memory batches. Handle/pool
  setup and diagnostic JSON serialization are separate. Lazy worker handle
  creation is in the call. The native diagnostic uses `Aligner::run` for
  scores and `align_profiled` for paths. Compute includes native status and
  buffer checks. Conversion is score extraction or run encoding; path
  validation includes any score recheck. The diagnostic is a separate pass,
  not subtracted from the public API. Its serialization is not CLI TSV I/O.
- CLI `elapsed` is parent wall time from launch to successful exit, including
  parsing, decompression where applicable, validation, TSV, sync and
  no-clobber `--output` publication. Streaming is one invocation over 128
  copies of synthetic ID 5 (eight batches), including startup. API RSS
  includes the whole input and diagnostic harness; CLI RSS is a separate
  process. Do not interpret the difference as allocator overhead.
- Batch size 16 except 8 at 1 Mb. One, four and ten workers for synthetic,
  strict, short and stream. Three trials each except one for strict.
  Oversize and scale probes are single-worker, single-observation only.
  The native diagnostic runs once per panel. Trial order rotates every two
  and reverses on odd trials. `--matched` requests two checked warmups
  then ten trials for the four multi-worker panels; still development only.
  No speedup decision from this pilot.

Replay prints per-arm medians and nearest-rank p95 in ms (the maximum for
these small samples), maximum child peak MiB, pairs/s and combined input
bases/s at median time. `plain_minus_arm_ms` is the median of matched
plain CLI minus arm times for the same output, input and worker budget.
For API this is a difference in **scope**, not a controlled estimate of I/O
cost. A negative observation is possible. Native stages have no speed ratio.

## Checks

Passed the development cache check, Epic 5 P6 and P7 compact replays,
the 140 Python long-sequence tests and nine independent path tests.
Rust checks passed: default tests, release `wfa2` library, `reference`,
`align`, `wk_long` and `cpu_path`, release all-feature `align`, formatting,
default and all-feature Clippy with warnings denied, and `git diff --check`.
CPU CI now runs the P4 gate and offline replay tests. No GPU device
benchmark or independent performance confirmation was attempted.
