# WaveKernel | Exact alignment of 100 kb maize intervals

**Desktop implementation handoff · December 18, 2026 · Proposed long-sequence epic**  
[WaveKernel](https://github.com/maize-genetics/wavekernel) · [Reviewed main at c3a04c5](https://github.com/maize-genetics/wavekernel/tree/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b) · [Phase 3 evidence](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/poc/wavekernel-phase-3.md)  
**Target machine** — Apple M5 MacBook Air with 24 GiB unified memory. Rust, Rayon, WFA2 2.3.5 and wgpu/Metal.

## Assignment for the desktop agent

Work in the WaveKernel checkout. Implement and test the priorities below, starting with **P1**. Produce working code, reproducible measurements, an offline results check and a short recommendation. The first useful milestone is one exact Rust score for each of 50 reproducible long pairs, followed by a checked full alignment for a 100 kb pair. Keep the work usable on a CPU-only build.

**Working assumption.** The collaborator supplies two corresponding, consistently oriented intervals with known endpoints. Compare their entire lengths, including terminal gaps. The primary use case is a pair up to 100,000 bases per sequence. Real homologous intervals can have different lengths. Record both. If the collaborator needs to locate a shorter match anywhere inside two intervals, document a separate local-alignment requirement with its own objective, endpoints and reference tests. Do not claim a Smith–Waterman replacement from global scores.

**First session.** Inspect the checkout, run the available baseline tests, build the P1 smoke runner and replay, and reproduce the P2 score-field edge case. If time permits, complete P2 and the 100 kb P3 comparison. Continue independently available work through P7. Record any missing inputs or hardware, the checks that still ran and exact resume commands. A GPU speedup is optional. An accurate CPU result is a successful milestone.

This epic can proceed alongside Epic 4. Reuse any completed API, measurement, chunking or exclusion work from that effort. Preserve its short-window policies, reserved loci and measurements. Keep changes reviewable by priority and leave public defaults, publication, pushes and GitHub issue creation unchanged.

| Work | Question to answer | Evidence required |
|---|---|---|
| [P1](#p1) | Can the existing CPU path score 100 kb pairs reliably? | Rust parity, latency, throughput and memory by workload |
| [P2](#p2) | Can callers obtain a complete alignment? | Owned, replayable operations with exact endpoints and cost |
| [P3](#p3) | When does the excess-cost method help long pairs? | Matched CPU trials on isolated, noisy and compensating gaps |
| [P4](#p4) | Can a sequence screen save more time than it costs? | End-to-end results with every ambiguous case resolved exactly |
| [P5](#p5) | Can Metal reduce total time on eligible long pairs? | Capacity checks, device parity, fallback counts and CPU comparisons |
| [P6](#p6) | Do the findings apply to real maize intervals? | A disjoint, frozen panel with documented sampling and exclusions |
| [P7](#p7) | How far can the verified implementation scale? | Staged 250 kb, 500 kb and 1 Mb resource measurements |

Start the P6 data inventory during P1. Use development data for P3–P5. Freeze the candidate and sampling plan before scoring the P6 evaluation panel. P7 can follow CPU validation independently of P4 and P5.

## Starting point and constraints

- Read the checkout instructions and inspect the current revision, branch and working tree. Compare with the reviewed revision before changing anything. Preserve existing work and use a fresh directory under ignored `runs/` for each launch. Keep raw sequence files under ignored `data/`. Track only small fixtures, methods, manifests, tests and reports.
- [The core contract](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/lib.rs) accepts uppercase A/C/G/T and empty strings. An exact global match costs 0, a substitution costs 1 and each nonempty gap of length `k` costs `1 + k`. Lower scores win. Preserve caller IDs, input order, duplicate-ID rejection, existing error behavior and every tie in ranking mode.
- [The CPU implementation](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/cpu.rs) uses one single-threaded WFA2 aligner per active worker, with heuristics off. Its length guard allows 100 kb. It currently returns only scores. Keep `default = []` and `publish = false`. Confirm feature boundaries in [Cargo.toml](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/Cargo.toml).
- [The ordinary Metal kernel](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/WK05.md) had an inclusive **total cost** limit of 288 on the measured M5. A 100 kb pair with cost 100 is within that bound. A cost of 300 exceeds it. Neither observation determines whether the device is faster. Read the granted limits at runtime.
- [The CPU experiment](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/cpu/excess.rs) currently restricts eligibility to a longer sequence of at most 14,000 bp. [The tiled Metal pilot](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/excess-metal.md) used length differences of 6,001–10,000 bp, 64 jobs maximum and an inclusive **excess** cap of 640. Neither experiment established 100 kb performance. Keep these historical configurations reproducible.
- [WK29](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/WK29.md) confirmed a ten-worker CPU improvement on its shorter mixed panel. [The earlier 21-mer screen](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/maize-prescreen.md) avoided some additional Metal misses but increased total time. Use both as experimental controls. Recheck every conclusion at long lengths.

### Evidence to reproduce

The embedded pilot called the [pinned WFA2 source](https://github.com/Marco-Sola-Lab/WFA2-lib/tree/cf3eb92dd0aa9bf067d5488a606d8c91173e74eb) directly on an AMD EPYC 9V74 Linux CPU, one thread, GCC 14.2 with `-O3`. Each row summarizes five deterministic backgrounds after a warmup. Backgrounds repeat across conditions. The figures are medians in milliseconds per pair for `wavefront_align` alone. They exclude Rust dispatch, allocation of the aligner, path replay and file I/O. Use these costs as fixture checks. Measure all timings again on the M5.

| Bases A / B | Planted changes | Observed cost | Excess | Score only, ms | BiWFA path, ms |
|---|---|---:|---:|---:|---:|
| 100,000 / 100,000 | Identical | 0 | 0 | 0.011 | 0.081 |
| 100,000 / 100,000 | 100 substitutions | 100 | 100 | 0.042 | 0.141 |
| 100,000 / 100,000 | 250 substitutions | 250 | 250 | 0.164 | 0.322 |
| 100,000 / 100,000 | 300 substitutions | 300 | 300 | 0.226 | 0.412 |
| 100,000 / 100,000 | 1,000 substitutions | 1,000 | 1,000 | 2.144 | 2.927 |
| 100,000 / 100,000 | 5,000 substitutions | 5,000 | 5,000 | 49.569 | 63.327 |
| 100,000 / 100,000 | 10,000 substitutions | 10,000 | 10,000 | 187.725 | 246.011 |
| 100,000 / 95,000 | 5 kb deletion | 5,001 | 1 | 49.272 | 42.081 |
| 100,000 / 95,000 | 5 kb deletion + 950 substitutions | 5,951 | 951 | 72.612 | 69.873 |
| 100,000 / 100,000 | 5 kb deletion + separate 5 kb insertion | 10,002 | 10,002 | 207.340 | 194.732 |

The 50 paths consumed both sequences and reproduced the score-only costs. A CIGAR metadata issue surfaced on identical inputs and also on very low costs in a follow-up probe. See P2. The C program and all 50 original measurements are embedded at the end of this file. No earlier chat or separate attachment is needed.

A separate rolling-row Smith–Waterman check completed one 100,000 × 100,000 local score with 800,008 bytes in two DP arrays. It still visited 10 billion cells. That measurement excludes other process memory. The local scoring system differs from WaveKernel's global cost, so do not compute a speedup between them.

<a id="p1"></a>

## P1 | Establish a reproducible CPU baseline

**Deliver first.** Add a small `wfa2`-gated Rust example, a deterministic generator and a Python standard-library replay tool. Suggested locations are `examples/wk_long.rs`, `tools/wk_long.py` and `tools/test_wk_long.py`. Follow [wk_gap_range.rs](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/examples/wk_gap_range.rs) and [the existing replay tools](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/tools/wk_gap_crossover.py). Keep the benchmark independent of Metal, external maize data and the original frozen experiments.

1. Reproduce the ten pilot conditions. The C generator resets its 64-bit state to `20261218 + trial` for **each** condition. Trial 0 is warmup. Trials 1–5 are measured. Match the unsigned wrapping arithmetic, high 32-bit output, shuffle order and rejection of unchanged bases. Verify both sequences byte-for-byte against C on the first run. The appendix generates `fixtures.tsv` with the original C function and verifies the ordered file hash. Compare Rust-generated bytes with those records and verify the same file hash. Never commit 50 copies of the long sequences.
2. Pass every pair through `Pair::new`, `Batch::new` and `CpuScorer::new(1)`. Give each pair a unique stable ID across the batch. Compare all 50 costs with the embedded rows by condition and trial. Compare inline, four-worker and ten-worker results for identical IDs and order. Reverse inputs, permute batches, repeat one pair under distinct IDs and interleave small and large jobs to expose stale worker state.
3. Add independent correctness tests using [the tiny affine DP](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/tests/common/mod.rs) for small strings. For long strings test identical sequences, known pure gaps, terminal events, common prefixes and suffixes, invalid bases near the end, mixed lengths and offsets past 65,535. Use analytic bounds and exact WFA2 comparisons for large inputs. Planted edits provide an upper bound and can differ from the optimum.
4. Separate preparation, construction, cold startup, steady scoring, serialization and peak memory. Measure single-pair latency with the inline aligner. For throughput start with 8 and 32 distinct pairs, then 128 where affordable. Worker counts describe independent pairs. A single pair does not engage ten workers in this implementation.

### Stage the matrix

| Stage | Longer length | Cases | Purpose |
|---|---|---|---|
| Smoke | 100 kb | Embedded 50 pairs | Cross-language parity and repeatability |
| Length sweep | 10, 25, 50, 100, 250 kb | Identical, 0.1%, 1% and 5% substitutions | Isolate length at fixed divergence |
| Cost sweep | 100 kb | 0, 1–5, 100, 250, 287, 288, 289, 300, 1,000, 5,000 and 10,000 substitutions | Traceback and Metal boundaries |
| Gap sweep | 100 kb | P3 isolated and compensating gaps, both orientations | Isolate structural effects |
| Stress | 100 kb | Exact repeats, near repeats, clustered edits, one expensive job among easy jobs | Detect slow tails and misleading screening results |

Start each costly condition with one pair. Use the budget in P7 before expanding a batch. Save the intended matrix and mark unrun cells. Use different seeds for development and confirmation. The embedded backgrounds are public development fixtures.

**P1 passes** when all 50 Rust costs match, the small DP and lifecycle tests pass, the report reproduces from saved records and at least one 100 kb single-pair and one multi-pair CPU run have measured time and peak process memory. Report the achieved subset if there is a blocker. No new default follows from this test.

<a id="p2"></a>

## P2 | Return a checked alignment path with BiWFA

Add an opt-in CPU path under `wfa2` for callers who need the actual alignment. Keep score-only callers free of traceback work. Use [WFA2's ultralow-memory mode](https://github.com/Marco-Sola-Lab/WFA2-lib/tree/cf3eb92dd0aa9bf067d5488a606d8c91173e74eb) with `compute_alignment`, `wavefront_memory_ultralow`, end-to-end span, the existing penalties, one native thread and no heuristics. Check the symbols available through `biodiff-wfa2-sys` first. Keep all unsafe access in the native wrapper.

**Define the orientation before exposing CIGAR.** A simple public convention is candidate as reference, query as read. Pass candidate as WFA2 pattern and query as WFA2 text for that convention, or explicitly translate the operations if preserving the existing argument order. The embedded C pilot uses A as pattern and B as text. Verify each direction with known asymmetric examples.

| Public operation | Consumes query | Consumes candidate | Check |
|---|---:|---:|---|
| `=` | Yes | Yes | Bases equal. WFA2's raw `M` in this representation denotes a match. |
| `X` | Yes | Yes | Bases differ. Add one per base. |
| `I` | Yes | No | Add the run length plus one. |
| `D` | No | Yes | Add the run length plus one. |

- Return an owned result with pair ID, exact cost, both consumed lengths and run-length operations. Use full-width checked counters. Validate native status, pointers, capacity and offsets before reading. Copy the valid range before reusing or freeing the aligner. Handle zero-length paths explicitly. Coalesce adjacent equal operations. Reject unknown operations, zero-length runs, overflow and endpoint mismatches.
- Replay the operations against both inputs, recompute the cost and compare it with independent score-only WFA2 in validation. Different optimal paths can tie. Require equivalent valid endpoints and cost. A unique breakpoint or byte-identical CIGAR across implementations is unnecessary.
- **Regression to investigate.** In the pinned C build the BiWFA call returned success with `cigar->score == INT32_MIN` on every original identical pair. A second probe reproduced this on all five 100 kb backgrounds at each of 0, 1, 2, 3 and 4 substitutions. At 5 and the higher tested counts the field was populated. The reconstructed costs agreed throughout. Reproduce on the Mac and inspect the [base-case return](https://github.com/Marco-Sola-Lab/WFA2-lib/blob/cf3eb92dd0aa9bf067d5488a606d8c91173e74eb/wavefront/wavefront_bialign.c#L154-L184). Treat the sentinel as missing metadata. Never negate it or silently substitute zero. Do not hard-code a score cutoff.
- For this initial implementation, require a completed status and valid replay. If metadata is unset, verify replay against the score-only path before returning and count that extra call in latency. A populated but inconsistent field, invalid native state or failed replay is an error. Exercise successive low/high/low costs with the same handle and both empty and nonempty inputs.
- Measure score-only, path generation alone and validated owned output separately. Record validation time, missing-field count, output bytes, peak RSS and time through the returned result. Keep a regression fixture even if the M5 build behaves differently.

**P2 passes** when all 50 long paths and the boundary suite replay, an earlier returned path survives later calls, swapped inputs preserve cost, and a downstream-style example prints an abbreviated CIGAR and endpoints. If the binding cannot safely return operations, retain the P1 scorer and a minimal failing test with the specific missing binding or state.

<a id="p3"></a>

## P3 | Test excess-cost scoring beyond 14 kb

**Central experiment.** Hold the upper bound on length difference fixed and vary sequence length first. Compare pairs with the same net length difference but very different internal changes. This isolates whether the algorithm saves real work as divergence grows.

Let `d = |len(A) − len(B)|`, `C` be the optimal global cost and `e = C − d`. For unequal lengths, `C ≥ d + 1`. At equal lengths, `e = C`. Subtracting the endpoint difference preserves the ordering of complete paths. The search still spans diagonals related to `d`, so an excess of one does not imply constant running time. See [the proof](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/excess-wavefront.md) and [the scalar sweep](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/cpu/excess.rs).

| Case from the pilot | Length difference | Cost | Excess | Why include it |
|---|---:|---:|---:|---|
| Single 5 kb deletion | 5,000 | 5,001 | 1 | Large unavoidable cost, minimal additional divergence |
| Same deletion plus 950 substitutions | 5,000 | 5,951 | 951 | Same difference but greater work. Exceeds an excess cap of 640. |
| Separate 5 kb deletion and insertion | 0 | 10,002 | 10,002 | A length-based screen cannot detect the two events. |

### Implementation and comparisons

1. Add a private experimental eligibility function. Start with the existing `6,001 ≤ d ≤ 10,000` band and a longer length up to 100,000. Run the 5,000 bp example through a **separate** extended band, `2,000 ≤ d ≤ 10,000`. Keep the old 14 kb rule as a regression control. Any direct invocation outside policy is a labeled diagnostic.
2. Check lengths, signed offsets, additions, row widths, guard cells, allocation sizes and endpoint conversions before allocation. For the current scalar design, six i32 rows each have `d + 2 × floor(B/2) + 3` elements, where `B` is the maximum excess searched. Record actual allocation and cells visited in separate diagnostic runs. A small observed excess can still have a costly uncapped allocation.
3. Compare WFA2 alone, the unchanged eligibility rule, the new long eligibility rule and the existing [exact preprocessing](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/bench/preprocess/reduce.rs) with WFA2 on residuals. Measure the best development candidate with and without exact trimming. A pure deletion may be solved by matching the ends before any wavefront. Credit that saving to preprocessing.
4. Add centered, terminal, split and opposing gaps, with and without 0.1% and 1% background substitutions. Check differences 0, 1, 287–289, 1,999–2,001, 5,000, 6,000–6,001 and 9,999–10,001. Check lengths 13,999–14,001 and 99,999–100,001 in both orientations. Use a sparse set of cases covering these boundaries. Include difficult cases in which the long pair contains substantial unrelated sequence.
5. Establish an uncapped CPU result first. If the high-excess tail dominates, test a bounded pass followed by an exact, original-input WFA2 restart. Test excess 639, 640 and 641 against an inclusive cap of 640 using verified fixtures. Report the cost of wasted work and recovery. Never select a route using a known optimum.
6. Keep per-pair scores, time by stage, restart fraction, process RSS and the longest task. Give separate verdicts for the full mixed batch and for selected long-gap pairs. Score-only improvements do not generate a CIGAR. Measure a separate second pass if a caller requests one.

**Decision.** Retain the simplest exact route that beats both the matched WFA2 control and the strongest applicable existing CPU control on the same inputs under the shared rule. If the gain is confined to clean gaps or disappears after trimming, report that limited result and keep the current policy.

<a id="p4"></a>

## P4 | Revisit k-mer screening without sacrificing exactness

Only advance an implementation if P1 or P3 shows meaningful time in avoidable alignment work. Reuse [the prescreen](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/bench/adaptive/prescreen.rs), [reference index reuse](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/bench/adaptive/prescreen/reuse.rs) and [sparse sampling](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/bench/adaptive/prescreen/sparse.rs). A region with many exact seeds can still have repeated or misplaced anchors.

1. Compare the fastest applicable exact CPU route without screening, a length-only rule, the existing exact reduction, and masked and unmasked 21-mer approaches. Start with one sparse version. Add one alternative k only if a measured failure warrants it. Record seed count, discarded high-frequency hits, chain coverage, diagonal shifts, time and memory.
2. Measure one-off pair alignment and a separately labeled repeated-reference workload. Charge index construction to the first use. Report cold time, warm time and total time after 1, 4, 16 and 64 queries. If a positive per-query saving exists, compute the number of queries needed to repay indexing. Do not assume all callers reuse references.
3. Use a chain to choose an exact backend, schedule tasks or propose a feasible alignment. A feasible, replayed path is an **upper bound**. Early completion requires a proven matching lower bound under the same gap model. Otherwise align the intact pair exactly. Do not add independent block scores across forced internal anchors. A gap can cross a boundary, an alternative path may skip a seed, and a forced path can lose the optimum.
4. Test tandem repeats, duplicated blocks with conflicting chains, homopolymers, inversions, no usable seeds, equal-length compensating gaps and a gap spanning a proposed split. Fix hit and memory budgets. On exhaustion abandon the screen and use the exact backend. Never mask bases in the sequence being scored.
5. Separate counts for exact certificates, backend choices, bypasses, ambiguous cases and failed predictions. For any optional minimum-only ranking experiment, prune only if a proven lower bound strictly exceeds the best known cost. Preserve all tied IDs. Keep ranking outside comparisons that must return every score.

**Decision.** Pay for screening, indexing, recovery and reconstruction in the measured workload. A reduced miss count alone is insufficient. If only reference reuse wins, report the observed break-even workload. Stop further tuning if the overhead dominates at 100 kb.

<a id="p5"></a>

## P5 | Test Metal on long inputs in two steps

**Step A — verify the existing path first.** Run [ordinary scoring](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/gpu/score.rs) with the current shader, two-bit and byte layouts, and record device limits. Exercise 100 kb pairs at costs 0, 1, 287, 288 and 289 where 288 is available. Otherwise test the granted limit and its neighbors. Use the exact CPU result to check each raw status **after** routing. Check long identical runs, last-base edits, 65,535/65,536 boundaries, misaligned packed offsets, odd tails and mixed lengths. Test empty input, one pair, then 8, 32, 64 and larger feasible batches.

With positive `d`, bypass ordinary Metal when `d ≥ S` for inclusive total limit `S`. For instance a 287 bp pure gap costs 288 and remains eligible at that limit. Verify ordered CPU recovery on the original pairs. Measure the fraction of real work completed by the GPU, not merely submissions. Keep one-pair latency distinct from batch throughput.

**Step B — prototype only where Step A or P3 justifies it.** The [tiled experiment](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/gpu/excess.rs) uses a different recurrence from the [ordinary total-cost shader](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/gpu/score.wgsl). Extending long-gap eligibility and raising the ordinary score limit are separate experiments. Pick one from the measured workloads.

- For long gaps, reuse the [host tile model](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/cpu/excess/tiled.rs), compare active M/I/D states and carries with the scalar sweep, then run the shader. Retain `d ≤ 10,000` and excess cap 640 initially. Vary sequence length first. Check arithmetic and constants throughout the host, packing, dispatch and WGSL paths. Verify that the 100 kb pair actually reaches the tiled path.
- At the reviewed configuration the seven global rows occupy `7 × 4 × (10,000 + 640 + 3) = 298,004` bytes per pair. A 128 MiB binding fits at most 450 such scratch regions before other constraints. The current pilot also caps submissions at 64. Calculate limits from the granted device, staging buffers, descriptors, input bytes, result buffers, scratch, workgroup dimensions and in-flight requests. Check integer overflow and bound retained allocations.
- If ordinary scoring needs a larger limit, estimate the seven-row storage cost before writing a kernel. For a total limit of 1,024, raw rows alone need `7 × 4 × (2 × 1,024 + 3) = 57,428` bytes. The prior workgroup allowance was 16 KiB. Prototype storage-buffer rows with bounded tiles only if a realistic workload merits that cost. Model synchronization, launch time and sequential dependencies. Preserve independent scratch or ping-pong rows wherever in-place writes would race.
- Reuse safe chunking from Epic 4 if available. Otherwise split by validated capacity and test chunk size minus one, equal and plus one, multiple full chunks and a final partial chunk. Preserve global IDs and raw status positions even across chunks. Test repeated scratch reuse, injected invalid records, device errors and recovery on the first and last result.
- Permit CPU recovery only on an explicit valid capacity miss. Ordinary `OverLimit` and the tiled kernel's internal `Exhausted` carry different meanings. Abort on malformed status, unexpected ID, missing result or device failure. Record CPU-only bypass, GPU completion and CPU recovery separately.

**Decision.** Compare against the strongest eligible CPU approach with matched worker counts, including packing, upload, queueing, synchronization, readback, CPU recovery and ordered merge. A useful GPU result requires actual completions and a repeatable end-to-end improvement. Stop an unsuccessful kernel experiment with a clear bottleneck and retain CPU scoring. Leave [WK27](https://github.com/maize-genetics/wavekernel/issues/37) pending for other hardware.

<a id="p6"></a>

## P6 | Validate on independent maize loci

The result that matters is how often a real caller gets a useful score or complete path, how long it takes and which inputs fail. Plan the data split early. Keep confirmation separate from development.

1. **Inventory local inputs.** Follow [WK03](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/WK03.md), the [source lock](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/testdata/golden/maize-v3/panel/sources.tsv), [maize-gap protocol](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/testdata/golden/maize-gaps/protocol.md) and [WK29 panel protocol](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/testdata/golden/wk29-gaps/PROTOCOL.md). Check available B73, B97, Ki11, CML247 and Oh43 assemblies, alignable blocks, repeat annotations and digests. Report missing files. If unavailable, implement and test extraction on small local fixtures and leave the real-data verdict untested.
2. **Reserve loci before scoring.** Build a joint exclusion ledger on both assemblies. Start with [WK29's exclusion logic](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/tools/wk29_panel.py), then explicitly add WK29's own panels, WK03 challenges, WK16, all WK24 splits, all earlier maize-gap cells and any later reserved or evaluated spans including Epic 4. Merge overlapping and nested intervals with flanks. Preserve reserved chromosomes. Prefer available unused chr1–4 development and chr5–6 evaluation loci consistent with current project rules. Do not assume an empty region is available without checking.
3. **Sample fixed homologous intervals.** Propose 100,000 bp B73 interiors in deterministic hash order. Identify corresponding founder boundaries using collinear exterior evidence and the existing 31-base flank rules. Exclude the flanks from scoring. Use zero-based half-open coordinates and record strand, anchor position, source interval and both sequence hashes. Require a common orientation and valid A/C/G/T. Count ambiguous anchors, non-collinear endpoints, ambiguous bases, overlap and out-of-range lengths separately. Never pad, excise a TE or truncate a partner to force equal lengths.
4. **Preserve the length question.** For a strict up-to-100 kb experiment require both lengths ≤100,000. Keep a separate, labeled analysis of homologous intervals with a partner above 100 kb if available. Report length distributions and exclusions so the strict limit's sampling bias is visible. If full-length B73 windows materially bias the direction of differences, add an independently drawn 90–95 kb B73 development stratum.
5. **Proposed pilot quotas.** Start with 16 development loci. If the cost and inventory permit, freeze 64 fresh mixed loci first, selected without filtering on interior events or scores. Separately seek up to 16 new loci per challenge class for long length differences, repeat-rich interiors and compensating structural events. Keep classes disjoint and report shortfalls. Exclude reverse copies and repeated sequence pairs. Never use a timing repeat as another biological locus.
6. **Lock before evaluation.** Save the sampler version, salt, assembly and block hashes, ordered coordinates, reasons for exclusions, input hashes, chosen policies, quotas and timing plan. Test replay on development only. Treat the evaluation data as consumed from the first score, including interrupted runs. Use the same frozen inputs in both measurement rounds. A redesigned policy needs a fresh confirmation set.

**Report by founder and stratum.** Include cost, excess, path validity, latency, CPU recovery, maximum resident memory, candidate wins and cases dominating wall time. For a few challenging paths, inspect the longest gaps and alternative placements in repeats. AnchorWave and annotations support selection and interpretation. They do not independently establish a unique optimal path, structural variant or haplotype identity.

**P6 passes** when the sampling ledger is auditable, every reported result passes its correctness checks, and the conclusion names the actual input population and sample count. Avoid generalizing a panel selected by flanking matches to arbitrary 100 kb sequences.

<a id="p7"></a>

## P7 | Define a safe upper range

Treat 100 kb as the delivery target. Run 250 kb, 500 kb and 1 Mb separately after the preceding size is understood. A 250 kb P1 measurement can be reused here.

- Start with one inline CPU pair, identical and 0.1% substitutions. Then try 1%, a known clean 5 kb gap and a compensating gap case. Add 5% only after measuring the cost of the lower-divergence cases. Run a checked BiWFA path separately for affordable cases. Expand worker count and batch size independently.
- Estimate memory before allocating. Include input storage, retained pools, score buffers, traceback and any copies. Record process peak RSS separately from Metal buffer accounting. Keep the prior **1 GiB process peak RSS** comparison budget for this study. Start with a proposed **60-second per-pair development timeout** in an isolated process. Record the actual configured budget. A terminated process yields an incomplete case and no cost.
- Stop increasing a workload after a correctness failure, unsafe size, exceeded budget, sustained memory pressure or timeout. Preserve logs and test smaller independent cases. A failed high-divergence case does not erase successful lower-divergence evidence.
- Publish a length-by-divergence table in the local report with separate score-only and full-path results. Include the largest verified case, first unsupported or untested case, time, memory, output size and reason for stopping. Never infer a universal maximum from a single easy pair.

## Shared measurement and decision rules

These are proposed criteria for this epic, aligned with the earlier M5 experiments. A feasibility check can proceed immediately. Reserve performance recommendations for qualifying measurements.

- **Correctness first.** Validate warmups and measured calls outside the timed interval against inline WFA2 for scores and independent replay for paths. Include the cost of any checks or recovery required by the returned API within the timed call. A wrong ID, score, status, consumed length or invalid path invalidates the affected result. Preserve the first reproducible failing case.
- **Matched work.** Compare like outputs on identical ordered inputs at the same worker count. Record single-pair latency, batch throughput and full-pipeline latency separately. Establish the control on development before confirmation. No routing from oracle scores, future completion status, fixture names or IDs.
- **Qualifying runs.** Use the same release binary in two fresh processes A and B, AC power, low power mode off, otherwise idle M5. Allow five awake idle minutes after builds, tests or previous runs before each qualifying launch. Only mark `WK_RESTED=1` with actual operator confirmation. Otherwise label the run development. For a Metal recommendation, also follow the three initial/sustained control launches in [WK21](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/WK21.md). CPU validation is independent of them.
- **Paired trials.** In each process run two checked warmups per arm and ten paired timed trials per comparison. Predeclare order, rotate arms every two trials and reverse on odd trials. Retain all trials. Calculate `r = control wall time / candidate wall time` within each matched trial. A win requires `r > 1.05`. A loss requires `r < 1/1.05`. Require at least 8/10 wins against every required control in **each** round. Apply the reciprocal rule for regression. Other complete, valid outcomes are inconclusive. Missing or unstable evidence is unconfirmed.
- **Report.** Give per-round medians, nearest-rank p95 (maximum of ten), paired ratios, paired milliseconds saved, wins/losses, pairs/s, total input bases/s, cold setup, peak process RSS and any device scratch peak. Record absolute counts for completions, bypasses, restarts and validation failures. Distinguish the number of unique pairs from timing repeats. Keep instrumented traces separate from ordinary timings.
- **Replay.** Store the code revision and patch digest, binary hash, dependency lock, machine and power settings, compiler, device limits, exact command, seed, input manifest, configuration, warmups, raw timing records with units, ordered results or digests and error log. Replay must work without Metal or external bases for timing and decision checks. Path revalidation may require regenerated bases. Distinguish those checks.
- **Reject damaged evidence.** Test missing or duplicate trials, wrong units, invalid hashes, changed order, malformed statuses, truncated CIGAR, missing recovery, mismatched worker counts and incomplete rounds. A trial log alone cannot prove a correct algorithm. Retain small independent tests and a way to regenerate and revalidate inputs.

## Desktop commands

### Existing checks at the reviewed revision

From the repository root, run the applicable commands separately. Record missing prerequisites and continue with independent checks. Rust and CMake prerequisites are in [WK03](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/WK03.md).

```sh
git status --short --branch
git rev-parse HEAD
rustc -Vv
cargo --version
cmake --version
python3 -B tools/test_wk_excess.py
python3 -B tools/test_wk_tiled.py
python3 -B tools/test_wk29_panel.py
cargo test --locked
cargo test --locked --release --features wfa2 --lib --test reference
cargo test --locked --features wfa2 --doc
cargo check --locked --features maize
```

On the M5 with the relevant features and local inputs, run the device and data checks independently. A missing external cache should not prevent synthetic CPU work.

```sh
cargo check --locked --features gpu
cargo check --locked --features gpu,wfa2
cargo check --locked --all-features --all-targets
python3 -B tools/check_maize_gaps.py --with-data
python3 -B tools/wk29_panel.py check --with-data
cargo test --locked --release --all-features --lib tiled_metal_edges -- --ignored --nocapture
cargo test --locked --release --all-features --test gpu_batch --test gpu_score --test parity -- --test-threads=1
```

### Proposed P1 interface to implement

These commands describe the intended new interface. They are absent from the reviewed revision. Adapt names to newer repository conventions and supply final commands in the completion report. The runner must refuse an existing nonempty destination.

```sh
set -eu
out="runs/long100-$(date +%Y%m%d-%H%M%S)"
test ! -e "$out"
cargo run --locked --release --features wfa2 --example wk_long -- smoke --out "$out"
python3 -B tools/wk_long.py replay "$out"
python3 -B tools/test_wk_long.py
```

### Return to the maintainer

Provide one short table with a row for each P1–P7, its status, the evidence location and the next decision. Separate implemented, tested on synthetic data, tested on development maize, independently confirmed, inconclusive, regressed and untested. Include changed files, executed commands, failed or skipped checks, consumed loci and a one-command replay for each completed experiment. Keep raw artifacts local.

End with three answers in plain English.

1. Which 100 kb pairs can be scored exactly on this M5, and at what measured cost in time and memory?
2. Can a caller request a valid full path, and what extra work does that require?
3. Under which measured conditions does an optimization beat the simplest applicable CPU implementation?

### Method references

- [Marco-Sola et al., 2021, Fast gap-affine pairwise alignment using the wavefront algorithm](https://doi.org/10.1093/bioinformatics/btaa777) describes the relationship between sequence length and optimal cost.
- [Marco-Sola et al., 2023, Optimal gap-affine alignment in O(s) space](https://doi.org/10.1093/bioinformatics/btad074) describes bidirectional traceback. Its benchmarks use different workloads and hardware.
- [WFA2 2.3.5 as pinned by WaveKernel](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/WK03.md) establishes the native reference. Ordinary score-only WFA2 already avoids keeping full traceback history. The primary reason to test BiWFA here is to return a path with bounded working memory.

## Appendix | Reproduce the pilot from this file

Copy this Markdown file to the desktop machine as a plain file. From a WaveKernel checkout, run the following block in Bash with `WK_HANDOFF` set to its absolute path. It extracts the two embedded files into a new ignored directory, verifies their original SHA-256 hashes and prepares a reproduction script. The original timings stay separate from local measurements. The source files below are an archive of the earlier Linux experiment.

```bash
set -eu
: "${WK_HANDOFF:?Set WK_HANDOFF to the absolute path of the Markdown handoff}"
mkdir -p runs
work=$(mktemp -d "$PWD/runs/long100-pilot.XXXXXX")
python3 -B - "$WK_HANDOFF" "$work" <<'PY'
from hashlib import sha256
from pathlib import Path
import sys

doc = Path(sys.argv[1]).read_text(encoding="utf-8")
out = Path(sys.argv[2])
for name, lang, digest in [
    ("wavekernel-100kb.c", "c", "4650f4035adf60b18fbae4a86b1f1b5831a70a8aa256eea2152c578199405911"),
    ("linux.tsv", "tsv", "73a4f644665e655b23d1aff1a29af7aa07168b8d50ae1e1c0b9e46cf6702ff9e"),
    ("reproduce.sh", "sh", "8f50b57e5ec3486fcf6cb6080b7872557d7774d1b8db7794449cacf0409bd29d"),
]:
    fence = chr(96)*3
    marker = "<!-- archive " + name + " -->\n" + fence + lang + "\n"
    if doc.count(marker) != 1:
        raise SystemExit("Archive marker missing or duplicated for " + name)
    payload = (doc.split(marker,1)[1].split("\n"+fence+"\n",1)[0]+"\n").encode()
    if sha256(payload).hexdigest() != digest:
        raise SystemExit("Hash mismatch for " + name)
    (out/name).write_bytes(payload)
print("Verified archive in", out)
PY
printf 'Pilot directory = %s\n' "$work"
```

The next command uses a fresh checkout of the pinned public WFA2 source inside the pilot directory. To use the pinned local C sources, export `WFA2_SRC` as the absolute path of the directory containing `alignment/`, `system/`, `utils/` and `wavefront/`. The script verifies the content of the 87 source files and headers before building. The Rust smoke implementation can still proceed from the embedded fixtures and generator when an independent C build is unavailable.

```bash
(cd "$work" && bash reproduce.sh)
```

This produces `local.tsv`, `edge.tsv` and `fixtures.tsv` in the pilot directory. The fixture file contains the 50 full pairs in baseline order with IDs 0–49, an `id`, `query`, `candidate` header and LF line endings. Its expected SHA-256 is `7e2c77c5484052d100933eb8bc9959e39a42f3cda11502012ac250658bd738cb`. For score comparison, A is query and B is candidate. For operation comparisons, account for the C pilot's pattern/text convention in P2. The optional `./wk100 --sw` runs the separate local-score check. Run the Rust experiment independently for M5 performance claims.

<details>
<summary>Reproduction script, fixture export and regression checks</summary>

<!-- archive reproduce.sh -->
```sh
set -eu
rev=cf3eb92dd0aa9bf067d5488a606d8c91173e74eb
if [ -z "${WFA2_SRC:-}" ]; then
    git clone --quiet https://github.com/Marco-Sola-Lab/WFA2-lib.git wfa2
    git -C wfa2 checkout --quiet --detach "$rev"
    WFA2_SRC="$PWD/wfa2"
fi
python3 -B - "$WFA2_SRC" <<'PY'
import hashlib, sys
from pathlib import Path
root=Path(sys.argv[1])
h=hashlib.sha256()
files=sorted(p for d in ("alignment","system","utils","wavefront") for p in (root/d).glob("*.[ch]"))
for p in files:
    h.update(p.relative_to(root).as_posix().encode()+b"\0")
    h.update(hashlib.sha256(p.read_bytes()).digest())
if len(files)!=87 or h.hexdigest()!="1b59fb0188d5abfad02ac21bd07c74d7e243aa549f9eec7624aaea0e2d67e352":
    raise SystemExit("Unexpected WFA2 source set. Use the pinned clean source.")
PY
for file in wk100 wkedge wkexport local.tsv edge.tsv fixtures.tsv edge.c export.c; do
    if [ -e "$file" ]; then printf 'Use a fresh directory. Found %s\n' "$file" >&2; exit 1; fi
done
python3 -B - <<'PY'
from pathlib import Path
s = Path("wavekernel-100kb.c").read_text()
s = s.replace("{0,100,250,300,1000,5000,10000}", "{0,1,2,3,4,5,10,16,32,64,287,288,289}")
s = "\n".join(line for line in s.splitlines() if not line.strip().startswith(("run_case(0,5000,", "run_case(950,5000,")))
Path("edge.c").write_text(s+"\n")
PY
cat > export.c <<'C'
#define main pilot_main
#include "wavekernel-100kb.c"
#undef main
int main(void) {
    int cases[][3]={{0,0,0},{100,0,0},{250,0,0},{300,0,0},{1000,0,0},
                    {5000,0,0},{10000,0,0},{0,5000,0},{950,5000,0},{0,5000,1}};
    int id=0;
    puts("id\tquery\tcandidate");
    for (int c=0; c<10; ++c) for (int t=1; t<=5; ++t) {
        int m=make_pair(t,cases[c][0],cases[c][1],cases[c][2]);
        printf("%d\t%.*s\t%.*s\n",id++,N,a,m,b);
    }
    return ferror(stdout) ? 1 : 0;
}
C
compile_pilot() {
    cc -O3 -I "$WFA2_SRC" "$1" "$WFA2_SRC"/alignment/[a-z]*.c \
        "$WFA2_SRC"/system/[a-z]*.c "$WFA2_SRC"/utils/[a-z]*.c \
        "$WFA2_SRC"/wavefront/[a-z]*.c -lm -o "$2"
}
compile_pilot export.c wkexport
compile_pilot wavekernel-100kb.c wk100
compile_pilot edge.c wkedge
./wkexport > fixtures.tsv
./wk100 > local.tsv
./wkedge > edge.tsv
python3 -B - <<'PY'
import csv, hashlib, statistics
from pathlib import Path

def read(name):
    with open(name, newline="") as f:
        return list(csv.DictReader(f, delimiter="\t"))

def check(ok, why):
    if not ok:
        raise SystemExit(why)

digest=hashlib.sha256(Path("fixtures.tsv").read_bytes()).hexdigest()
print("Fixture SHA-256", digest)
check(digest=="7e2c77c5484052d100933eb8bc9959e39a42f3cda11502012ac250658bd738cb", "Wrong generated inputs")
ref, local, edge = map(read, ["linux.tsv","local.tsv","edge.tsv"])
check(len(ref)==len(local)==50 and len(edge)==65, "Wrong row count")
keys="trial length_a length_b substitutions deleted_bp inserted_bp cost".split()
for i,(a,b) in enumerate(zip(ref,local)):
    check(all(a[k]==b[k] for k in keys), f"Mismatch in row {i}")
print("50 score matches. The C harness also checked every path.")
for start in range(0,50,5):
    rows=local[start:start+5]
    print("IDs",start,"to",start+4,"cost",rows[0]["cost"],
          "median local ms",*[round(statistics.median(float(x[k]) for x in rows),6)
                               for k in ["score_ms","biwfa_path_ms"]])
for j,n in enumerate([0,1,2,3,4,5,10,16,32,64,287,288,289]):
    rows=edge[5*j:5*j+5]
    check(all(int(r["substitutions"])==n and int(r["cost"])==n and
              int(r["trial"])==t for t,r in enumerate(rows,1)), "Edge mismatch")
    print("Substitutions",n,"unset fields",sum(r["biwfa_score_field"]=="unset" for r in rows))
PY
```

</details>

<details>
<summary>Original C source, including the optional local-score control</summary>

<!-- archive wavekernel-100kb.c -->
```c
/*
 * Standalone WFA2 feasibility check for 100 kb pairs
 *
 * Use the WFA2-lib sources pinned by WaveKernel c3a04c5, with a POSIX C
 * compiler. From the directory containing this file, run
 *
 *   git clone https://github.com/Marco-Sola-Lab/WFA2-lib.git wfa2
 *   git -C wfa2 checkout --detach cf3eb92dd0aa9bf067d5488a606d8c91173e74eb
 *   cc -O3 -I wfa2 wavekernel-100kb.c wfa2/alignment/[a-z]*.c \
 *     wfa2/system/[a-z]*.c wfa2/utils/[a-z]*.c wfa2/wavefront/[a-z]*.c -lm -o wk100
 *   ./wk100 > wavekernel-100kb.tsv
 *   ./wk100 --sw
 *
 * The optional --sw command runs one unbanded, scalar Smith-Waterman
 * score with two rolling arrays on the first 1% substitutions pair.
 * It tests memory feasibility only. The scoring objectives differ.
 *
 * This calls the C library directly. The first arm mirrors WaveKernel's
 * single-worker, global, score-only CPU settings. The second explicitly
 * requests BiWFA traceback, which is outside WaveKernel's current API.
 * Five distinct synthetic pairs per case after one warmup, both arms on
 * the same inputs. Timings cover wavefront_align only. Order alternates.
 * Use these results for feasibility. For performance claims, benchmark
 * the actual application and representative inputs on the target hardware.
 *
 * Cost is taken from the score-only arm and checked against the entire
 * replayed alignment. WFA2 v2.3.5 can leave the traceback score field at
 * INT32_MIN on identical pairs. This is logged as "unset" in the final
 * column. A populated field is also checked against the score-only arm.
 */
#include "utils/commons.h"
#include "wavefront/wfa.h"
#include <time.h>

enum { N = 100000, TRIALS = 5 };
static char a[N+1], b[N+1];
static int positions[N];
static uint64_t state;

static uint32_t random_word(void) {
    uint64_t z = (state += UINT64_C(0x9e3779b97f4a7c15));
    z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
    return (uint32_t)((z ^ (z >> 31)) >> 32);
}

static void require(int ok, const char *what) {
    if (!ok) {
        fprintf(stderr, "Failed check for %s\n", what);
        exit(1);
    }
}

/* Same background for a given trial across all cases. For a replacement
 * use the first k distinct positions of an incremental shuffle. The
 * inserted and deleted blocks of the balanced case are 50 kb apart
 * in reference coordinates. */
static int make_pair(int trial, int substitutions, int deletion, int balanced) {
    const char *dna = "ACGT";
    state = UINT64_C(20261218) + trial;
    for (int i = 0; i < N; i++) a[i] = dna[random_word() % 4];
    const int cut = N/4;
    int m = N - deletion;
    memcpy(b, a, cut);
    memcpy(b + cut, a + cut + deletion, m - cut);
    if (balanced) {
        int pos = 3*N/4 - deletion;
        memmove(b + pos + deletion, b + pos, m - pos);
        for (int i=0; i<deletion; i++) b[pos+i] = dna[random_word() % 4];
        m += deletion;
    }
    for (int i=0; i<m; i++) positions[i]=i;
    for (int i=0; i<substitutions; i++) {
        int j = i + random_word() % (m - i);
        int p = positions[j];
        positions[j]=positions[i];
        positions[i]=p;
        char alt;
        do { alt = dna[random_word() % 4]; } while (alt == b[p]);
        b[p] = alt;
    }
    b[m] = 0;
    return m;
}

static wavefront_aligner_t *new_aligner(int traceback) {
    wavefront_aligner_attr_t attr = wavefront_aligner_attr_default;
    attr.distance_metric = gap_affine;
    attr.alignment_scope = traceback ? compute_alignment : compute_score;
    attr.alignment_form.span = alignment_end2end;
    attr.affine_penalties = (affine_penalties_t){
        .match = 0, .mismatch = 1, .gap_opening = 1, .gap_extension = 1
    };
    attr.heuristic.strategy = wf_heuristic_none;
    attr.system.max_num_threads = 1;
    if (traceback) attr.memory_mode = wavefront_memory_ultralow;
    wavefront_aligner_t *wf = wavefront_aligner_new(&attr);
    require(wf != NULL, "aligner allocation");
    return wf;
}

/* Independently replay every operation, check both consumed lengths and
 * recompute the affine cost, charging one extra point per gap run. */
static int replay(const cigar_t *c, int m) {
    int i=0, j=0, cost=0;
    char prev = 0;
    for (int k=c->begin_offset; k<c->end_offset; k++) {
        char op = c->operations[k];
        switch (op) {
            case 'M': case 'X':
                require(i<N && j<m && ((op=='M') == (a[i]==b[j])), "diagonal");
                i++; j++; cost += (op=='X'); break;
            case 'I': require(j<m, "insertion"); j++; cost += 1 + (prev!=op); break;
            case 'D': require(i<N, "deletion"); i++; cost += 1 + (prev!=op); break;
            default: require(0,"unexpected operation");
        }
        prev=op;
    }
    require(i==N && j==m, "endpoints");
    return cost;
}

static double now_ms(void) {
    struct timespec t;
    require(clock_gettime(CLOCK_MONOTONIC, &t)==0, "clock");
    return (double)t.tv_sec * 1000 + (double)t.tv_nsec / 1e6;
}

static void run_case(int substitutions, int deletion, int balanced) {
    wavefront_aligner_t *arms[2] = {new_aligner(0), new_aligner(1)};
    for (int t=0; t<=TRIALS; t++) {
        int m = make_pair(t, substitutions, deletion, balanced);
        double ms[2];
        for (int r=0; r<2; r++) {
            int k = (r+t)%2;
            double start = now_ms();
            int status = wavefront_align(arms[k], a, N, b, m);
            ms[k] = now_ms()-start;
            require(status == 0 && arms[k]->cigar->score <= 0, "completion");
        }
        require(arms[0]->cigar->score != INT32_MIN, "score-only result");
        int cost = -arms[0]->cigar->score;
        int path_score = arms[1]->cigar->score;
        if (path_score != INT32_MIN) require(-cost == path_score, "score agreement");
        require(cost == replay(arms[1]->cigar, m), "replayed cost");
        require(cost <= substitutions + (deletion ? (1+balanced)*(deletion+1) : 0), "upper bound");
        require(m==N || cost>=N-m+1, "length bound");
        if (t) printf("%d\t%d\t%d\t%d\t%d\t%d\t%d\t%.6f\t%.6f\t%s\n",
                      t,N,m,substitutions,deletion,balanced*deletion,cost,ms[0],ms[1],
                      path_score==INT32_MIN ? "unset" : "verified");
        fflush(stdout);
    }
    wavefront_aligner_delete(arms[0]);
    wavefront_aligner_delete(arms[1]);
}

/* Separate feasibility check only. Local similarity is a different
 * objective from global cost. Match +2, mismatch -1, gap -(1+length).
 * Rolling rows return only the maximum score. No traceback stored. */
static int local_max(int x, int y) { return x>y ? x : y; }

static int local_score(const char *x, int n, const char *y, int m) {
    int32_t *h = calloc((size_t)m+1, sizeof(*h));
    int32_t *vertical = malloc(((size_t)m+1)*sizeof(*vertical));
    require(h && vertical, "rolling rows");
    for (int j=0; j<=m; ++j) vertical[j]=-2;
    int best=0;
    for (int i=1; i<=n; ++i) {
        int diag=0, left=0, horizontal=-2;
        for (int j=1; j<=m; ++j) {
            int up=h[j];
            vertical[j]=local_max(up-2,vertical[j]-1);
            horizontal=local_max(left-2,horizontal-1);
            int s=diag + (x[i-1]==y[j-1] ? 2 : -1);
            left=local_max(local_max(0,s),local_max(vertical[j],horizontal));
            h[j]=left;
            best=local_max(best,left);
            diag=up;
        }
    }
    free(h);
    free(vertical);
    return best;
}

static void check_sw(void) {
    require(local_score("A",1,"C",1)==0, "local mismatch");
    require(local_score("GACGT",5,"ACG",3)==6, "local ends");
    require(local_score("AAATTCCC",8,"AAACCC",6)==9, "local gap");
    require(local_score("AAACCC",6,"AAATTCCC",8)==9, "local reverse gap");
    int m=make_pair(1,1000,0,0);
    double start=now_ms();
    int score=local_score(a,N,b,m);
    double ms=now_ms()-start;
    require(score>=2*N-3000 && score<=2*N, "local bounds");
    puts("length_a\tlength_b\tsubstitutions\tlocal_score\trow_bytes\tsw_ms");
    printf("%d\t%d\t1000\t%d\t%zu\t%.6f\n",N,m,score,2*(m+1)*sizeof(int32_t),ms);
}

int main(int argc, char **argv) {
    if (argc==2 && strcmp(argv[1],"--sw")==0) {
        check_sw();
        return 0;
    }
    require(argc==1, "usage ./wk100 [--sw]");
    puts("trial\tlength_a\tlength_b\tsubstitutions\tdeleted_bp\tinserted_bp\tcost\tscore_ms\tbiwfa_path_ms\tbiwfa_score_field");
    int levels[] = {0,100,250,300,1000,5000,10000};
    for (unsigned i=0; i<sizeof(levels)/sizeof(levels[0]); i++) run_case(levels[i],0,0);
    run_case(0,5000,0);
    run_case(950,5000,0);
    run_case(0,5000,1);
    return 0;
}
```

</details>

<details>
<summary>Original Linux observations, 50 rows in TSV format</summary>

<!-- archive linux.tsv -->
```tsv
trial	length_a	length_b	substitutions	deleted_bp	inserted_bp	cost	score_ms	biwfa_path_ms	biwfa_score_field
1	100000	100000	0	0	0	0	0.011778	0.081282	unset
2	100000	100000	0	0	0	0	0.011407	0.080061	unset
3	100000	100000	0	0	0	0	0.011488	0.081001	unset
4	100000	100000	0	0	0	0	0.011788	0.080921	unset
5	100000	100000	0	0	0	0	0.011307	0.095584	unset
1	100000	100000	100	0	0	100	0.042774	0.129845	verified
2	100000	100000	100	0	0	100	0.041753	0.142574	verified
3	100000	100000	100	0	0	100	0.041453	0.125899	verified
4	100000	100000	100	0	0	100	0.040892	0.141032	verified
5	100000	100000	100	0	0	100	0.041583	0.149054	verified
1	100000	100000	250	0	0	250	0.164347	0.282835	verified
2	100000	100000	250	0	0	250	0.163356	0.448944	verified
3	100000	100000	250	0	0	250	0.202424	0.321753	verified
4	100000	100000	250	0	0	250	0.162805	0.300752	verified
5	100000	100000	250	0	0	250	0.194843	0.373582	verified
1	100000	100000	300	0	0	300	0.226971	0.411979	verified
2	100000	100000	300	0	0	300	0.224207	0.357957	verified
3	100000	100000	300	0	0	300	0.225118	0.371688	verified
4	100000	100000	300	0	0	300	0.377878	0.419911	verified
5	100000	100000	300	0	0	300	0.225760	0.436496	verified
1	100000	100000	1000	0	0	1000	2.141598	2.885706	verified
2	100000	100000	1000	0	0	1000	2.892286	2.874029	verified
3	100000	100000	1000	0	0	1000	2.299024	3.014850	verified
4	100000	100000	1000	0	0	1000	2.144301	3.312747	verified
5	100000	100000	1000	0	0	1000	2.128959	2.926848	verified
1	100000	100000	5000	0	0	5000	48.943212	63.327325	verified
2	100000	100000	5000	0	0	5000	49.569171	62.121173	verified
3	100000	100000	5000	0	0	5000	50.554091	63.187484	verified
4	100000	100000	5000	0	0	5000	49.077203	64.997785	verified
5	100000	100000	5000	0	0	5000	49.772098	63.991592	verified
1	100000	100000	10000	0	0	10000	187.724552	246.011483	verified
2	100000	100000	10000	0	0	10000	196.058285	257.932295	verified
3	100000	100000	10000	0	0	10000	179.647325	247.167049	verified
4	100000	100000	10000	0	0	10000	187.082497	237.059081	verified
5	100000	100000	10000	0	0	10000	189.941894	237.375627	verified
1	100000	95000	0	5000	0	5001	45.486147	42.123119	verified
2	100000	95000	0	5000	0	5001	64.483572	40.976681	verified
3	100000	95000	0	5000	0	5001	48.256700	43.439271	verified
4	100000	95000	0	5000	0	5001	49.271515	42.081191	verified
5	100000	95000	0	5000	0	5001	54.851589	40.422749	verified
1	100000	95000	950	5000	0	5951	74.421444	70.844010	verified
2	100000	95000	950	5000	0	5951	72.611984	70.160945	verified
3	100000	95000	950	5000	0	5951	68.531998	69.151369	verified
4	100000	95000	950	5000	0	5951	70.045102	67.496498	verified
5	100000	95000	950	5000	0	5951	73.351801	69.872735	verified
1	100000	100000	0	5000	5000	10002	220.681821	194.732373	verified
2	100000	100000	0	5000	5000	10002	207.340063	210.267705	verified
3	100000	100000	0	5000	5000	10002	206.599292	199.314341	verified
4	100000	100000	0	5000	5000	10002	208.171102	183.674382	verified
5	100000	100000	0	5000	5000	10002	193.809700	182.474353	verified
```

</details>
