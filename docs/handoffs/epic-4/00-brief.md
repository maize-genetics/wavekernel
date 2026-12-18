# WaveKernel | Validate the CPU cutoff and measure Metal scaling

**Proposed Epic 4 · Desktop coding-agent handoff · December 17, 2026**  
[Repository](https://github.com/maize-genetics/wavekernel) · [Reviewed main at c3a04c5](https://github.com/maize-genetics/wavekernel/tree/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b) · [Phase 3 results](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/poc/wavekernel-phase-3.md) · [Previous handoff](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/wavekernel-m5-priorities-handoff.md)

## Start here

Use this file as your assignment in the WaveKernel checkout. Implement the work, run the available checks and return the changes, evidence and decisions. Begin with **P1**. The first question is whether moving just 18 additional jobs to the CPU excess-cost algorithm on the development batch translates into a repeatable improvement on fresh maize loci.

Work on the **Apple M5 MacBook Air with 24 GiB of unified memory**. Use Rust, Rayon, WFA2 and the existing wgpu/Metal implementation. Everything in this handoff can be developed on this machine. Leave [WK27](https://github.com/maize-genetics/wavekernel/issues/37) pending until NVIDIA or AMD hardware is available. Record unavailable measurements as untested. Keep the current public defaults throughout this work.

1. Read the repository instructions, inspect the branch, current revision, local changes and ignored run directories. Compare later work with the snapshot above. Reuse completed work and preserve existing edits, frozen data and trial logs. Keep the changes for each priority separately reviewable.
2. Start with the offline checks in the appendix. Locate the pinned local maize inputs and establish which independent loci are still available. The [WK29 confirmation](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/WK29.md) is complete and [issue 39](https://github.com/maize-genetics/wavekernel/issues/39) is closed. Its data and WK24 final groups have already been evaluated.
3. Build and test the P1 sampler, comparator and replay on development data. Freeze the protocol and implementation before scoring fresh inputs. If local bases, power conditions or operator confirmation of rest are missing, finish the infrastructure, tests and other independent work. Leave exact resume instructions.
4. Keep raw evidence under a new ignored `runs/` directory. Keep large sequence data under the existing local data conventions. Add compact methods, tests, manifests and decision summaries to the checkout. Leave publishing, pushing and issue creation to the maintainer.

| Order | Deliverable | Decision it supports |
|---|---|---|
| P1 | A fresh, disjoint CPU confirmation panel and replayable comparison | Can 2,000 bp replace 6,001 bp in M5 guidance? |
| P2 | A matched Metal scaling experiment with safe chunking | Is there a workload where the tiled scorer reduces wall time? |
| P3 | A measured CPU profile and isolated implementation changes | Which optimization helps the complete mixed batch? |
| P4 | An explicit Rust scoring policy with examples and compatibility tests | What can a downstream caller safely depend on? |
| P5 | A literature comparison and short method note | Which claims are supported and what remains open? |

These are proposed work items. P2 is a bounded experiment. If it finds no repeatable advantage, spend the next implementation effort on P3. P5 can proceed while waiting for data or hardware access.

## Evidence to preserve

All A / B values are separate rounds. Ratios are medians of paired wall-time ratios. Each comparison has its own inputs and control, so keep the ratios separate.

| Evidence | Outcome | How to use it |
|---|---|---|
| [Rested WK29](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/WK29.md), ten workers, 6,001–10,000 bp | 34 of 2,048 jobs changed on independent mixed maize. Speedups over ten-worker WFA2 were **3.62× / 3.47×**. The separate 64-job enriched panel reached **25.46× / 24.43×**. | Preserve this as the confirmed CPU control. |
| [CPU crossover](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/gap-crossover.md), two unrested development runs | Lowering the cutoff to 2,000 bp changed 35 routed jobs to 53. At ten workers, mixed medians fell from 71.92 / 77.23 ms to 51.16 / 54.44 ms, **1.423× / 1.431×** paired. | Validate just this extension. At 1,000 bp only 6/10 trials won in each round against 2,000 bp. Caps of 64, 128 and 256 on the 1,000 bp rule did not qualify. |
| [CPU with concurrent ordinary Metal](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/excess-overlap.md) | At 2,000 bp the concurrent path won only 3/10 and 4/10 against the same CPU policy on the full batch. | Use optimized CPU as the comparator. A gain over sequential dispatch alone is insufficient. |
| [Tiled Metal pilot](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/excess-metal.md) | Metal lost on 35 mixed targets and won on a different set of 64 enriched targets. | Keep this kernel experimental. The complete mixed batch was never timed with this kernel. |

Keep the earlier [ranking and synthetic decisions](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/poc/wavekernel-phase-3.md) intact. Full-window fixed CPU ranking preserves all ties. The static CPU/Metal split won on specific synthetic workloads, including 2 kb with 5% edits and periodic insertions. Neither result establishes a general GPU dispatch rule for maize.

## Shared correctness and measurement rules

**Scoring contract.** Return exact global scores on uppercase A, C, G and T. A match costs 0, a substitution 1 and a nonempty gap of length `k` costs `1 + k`, including terminal gaps. Let `d = |n − m|` and `e = optimal_cost − d`. For unequal lengths the minimum cost is at least `d + 1`. A single pure gap has excess 1. The value `d` describes a length difference. It does not identify the location or number of gaps.

- Use intact input sequences. Never excise a presumed gap, fix an alignment path, select a backend using an oracle score or drop an unresolved result. Compare every ordered ID and cost with inline WFA2 outside timing, including warmups. Use the independent affine DP in `tests/common` on small inputs. Validate statuses, recovery positions and all tied IDs wherever applicable.
- Pin the source revision, patch, binary, dependency versions, machine, worker counts, ordered inputs, protocol and random seeds. Save their hashes, raw per-trial records, errors and telemetry. Build before resting. A diagnostic run with extra tracing is separate from timing.
- For a decision, use two fresh evaluation processes A and B on the otherwise idle M5, on AC with low power mode off. Before **each** process allow at least five awake, idle minutes after builds, tests or previous runs. Record the actual conditions. Only set `WK_RESTED=1` with operator confirmation. Keep development pilots clearly labeled.
- In each process use two checked warmups per arm, then ten paired trials per arm per workload and worker count. Rotate arm order every two trials and reverse on odd trials. Predeclare the order. Time the complete call through ordered results, including routing, packing, synchronization, readback, recovery and merging where applicable. Report cold initialization separately. Keep all outliers.
- Let `r = control_wall / candidate_wall` for one paired trial. Count a win if `r > 1.05` and a loss if `r < 1/1.05`. Require at least eight wins out of ten **in each round** for a repeatable gain. Apply the same rule to losses. Otherwise report inconclusive. Missing evidence or unstable controls leave the decision untested. Any incorrect score or malformed response invalidates that run.
- Report raw counts, median wall time, nearest-rank p95 (the maximum of ten), throughput, median paired ratio, paired milliseconds saved, wins and losses, and peak process RSS. Compute ratios from matched trials. Record power and memory pressure before and after runs. Retain the prior 1 GiB peak process RSS limit per measured launch. Stop scaling if exceeded and explain the allocation.
- For any **Metal confirmation**, additionally follow [WK21](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/WK21.md) with three fresh rested controls, each with initial and sustained blocks around at least 60 seconds of checked load. Require stable controls in both conditions. Keep CPU-only P1 independent of Metal availability.

## P1 | Independently validate the 2,000 bp CPU cutoff

**First deliverable.** Add a versioned panel generator that selects pairs without using scores, a three-arm CPU runner and a replay command that works without the Mac or raw bases. Document their exact invocations. Reuse [the existing sampler](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/tools/maize_gaps.py), [WK29 panel checks](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/tools/wk29_panel.py), [the CPU example](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/examples/wk_gap_range.rs) and [the paired replay](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/tools/wk_gap_crossover.py). Keep their existing frozen modes reproducible.

### P1A. Reserve fresh loci

1. Inventory the pinned assemblies, alignment blocks and all earlier panels. Try unused loci on chromosomes 5–6 first. Verify availability before promising counts. Describe independence as new genomic regions in the same source population. Reserve a different assembly or founder study for external generalization.
2. Build an exclusion index by assembly and chromosome. Start with `wk29_panel.exclusions()`, then explicitly add **both WK29 panels themselves**, all consumed WK24 splits including final where relevant, and any later development or evaluation loci. Verify coverage of WK03, WK16 and all maize-gap splits. Include both B73 and founder intervals, retain the 31-base flanks on each side and merge overlapping or nested intervals. Check the new selection against prior spans and against itself. Test nested intervals, boundary contact, swapped inputs and duplicated sequence pairs.
3. Freeze the eligibility rules, a new deterministic hash salt, source hashes and selection order. Draw **2,048 mixed pairs first** without a length or score filter. Separately seek up to 64 eligible pairs each at `d = 2,000–3,999` and `4,000–6,000`. Rebin by the observed lengths, since the older lower bin begins at 1,000. Keep separate IDs, checksums and reports. Record candidates, exclusions, accepted counts and shortfalls.
4. Before scoring, lock the ordered panel, the comparison plan, the source and binary, and the expected routing masks derived only from lengths. Record new assembly coordinates and sequence digests in the exclusion ledger for future experiments. Test replay on development inputs first. If the mixed quota is unavailable, report the deficit and predeclare a revised sampling plan before looking at any costs. Never top it up with recycled pairs.
5. Generate inline WFA2 oracle vectors once the freeze is secure. Store ordered digests. After scoring, report the changed jobs by interval, orientation and excess, with a prespecified diagnostic stratum of `e ≥ 200`. Report sparse or empty strata honestly. An enriched challenge set cannot substitute for a mixed result.

### P1B. Compare three exact policies

| Arm | Route to uncapped CPU excess scorer | All remaining pairs |
|---|---|---|
| Plain WFA2 | None | WFA2 |
| Confirmed control | `6,001 ≤ d ≤ 10,000` and longer length ≤14,000 | WFA2 |
| Candidate | `2,000 ≤ d ≤ 10,000` and longer length ≤14,000 | WFA2 |

Run each arm with the same input order and the same reusable pool for its worker count. Use **ten workers as the primary comparison** and four as a separate sensitivity check. The only routing changes must fall in `2,000 ≤ d ≤ 6,000` with both lengths eligible. Assert this for every ID. Test differences 1,999, 2,000, 2,001, 5,999, 6,000, 6,001, 10,000 and 10,001, and longer lengths 13,999, 14,000 and 14,001 in both orientations.

Run a separate trace on development data. For newly routed jobs record work time, excess, slowest regressions, per-worker finish times and idle share. Inspect the earlier `d = 2,525`, `e = 480` regression as a readily available stress case. Keep per-job tracing outside the qualifying comparison.

**Decision.** Recommend the 2,000 bp policy for ten-worker mixed maize only if it clears the paired rule against **both** controls in both rested rounds, with exact parity and actual changed assignments. Give four workers its own verdict. Flag material tail regressions and quantify whether a handful of jobs account for the gain. Otherwise retain the confirmed 6,001 bp recommendation. Treat the panel as consumed from the first score computation, even if a run fails. A threshold tuned after seeing them needs fresh evidence.

## P2 | Find out when tiled Metal helps

The original [Metal pilot](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/excess-metal.md) changed two things at once. It increased the job count and changed the difficulty distribution. Reproduce the following comparison from the archived development metadata using the appendix. The tile counts are a work model, not measured GPU time.

| Target set | CPU ms A / B | Metal ms A / B | Median / max excess | Total tiles | Longest job in tiles |
|---|---|---|---|---|---|
| 35 mixed targets | 26.69 / 25.76 | 29.77 / 29.73 | 36 / 616 | 99,871 | 17,375 |
| 64 enriched targets | 32.75 / 31.80 | 25.19 / 25.20 | 36 / 358 | 141,598 | 13,962 |

The 35-job batch contains the longer single job by this model. With one workgroup per pair, a slow final group could dominate elapsed time. Test that hypothesis before assigning a crossover to batch size.

### P2A. Make large submissions safe

- Start in [the test-only host](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/gpu/excess.rs), [pilot](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/gpu/excess/pilot.rs), [WGSL](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/gpu/excess.wgsl), [scalar tile checks](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/cpu/excess/tiled.rs) and [replay](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/tools/wk_tiled.py). Preserve the existing 64-job pilot. Its `MAX_PAIRS = 64` affects admission and layout, and the current call expects a single dispatch. Introduce a separate chunk planner and a versioned replay path. Keep the kernel test-only.
- Hold the original `6,001–10,000` admission range and 14,000-base ceiling fixed initially. Use 256 lanes per pair, 2,112 bytes of workgroup storage and the **inclusive excess cap 640**. The ordinary Metal total-score cap of 288 belongs to a different experiment.
- At cap 640, seven i32 rows of pitch 10,643 need **298,004 scratch bytes per job**. The observed 128 MiB storage binding fits at most 450 such jobs. A 256 MiB buffer allowance does not raise that binding limit. Query granted limits on the actual device. Check each binding, buffer, workgroup, packed input, descriptor, output and offset with checked arithmetic. Reject unsupported layouts before submission.
- Start with up to 256 jobs per chunk, clamped to every applicable limit. Reuse scratch in sequential chunks. A full chunk needs about 72.76 MiB of scratch. At that size, 512 and 1,024 jobs take two and four dispatches. Test 0, 1, 63–65, 255–257, 449–451 and a final partial chunk. Exercise a deliberately small mock limit. Record high-water allocation separately from cumulative traffic.
- Restore results by original position. Validate every response and preserve miss positions across chunks. Only a valid internal status 3 with zero cost and a genuinely exhaustible cap permits uncapped CPU recovery on the intact pair. Reject bad IDs, impossible scores, malformed status, missing records and device errors. Keep one preallocated result slot per position and fail the entire call if any response is invalid.

### P2B. Separate count, composition and the slow tail

| Experiment | Vary | Hold fixed |
|---|---|---|
| Reproduce the pilot | 1, 8 and 35 original targets, then 64 enriched | Existing IDs, order, controls and original costs |
| Fixed composition | 16, 32, 64, 128, 256, 512 and 1,024 jobs | Repeat a deterministic 16-job development block with unique IDs. Run separate mixed-like and enriched blocks. |
| Slow-tail sensitivity | Replace a single typical job with a difficult one at 32, 64 and 128 | Batch size, other jobs, approximate length difference and orientation mix |
| Distinct real pairs | Deterministic subsets at each feasible size, including 35 and 64 | Match length, orientation and difficulty distributions as closely as the development pool allows. Report residual differences. |
| Correctness under exhaustion | Oracle-verified excess 639, 640 and 641, repeated motifs, both orientations and mixed recovery positions | Same exact CPU oracle, including tile-boundary and last-chunk cases |

Label repeated and synthetic workloads as constructed. Retain a map to each source job. Existing `wk_tiled.model` assumes all jobs complete within the cap. For over-cap cases, model only attempted layers, retain the true cost for verification and measure recovery separately. Do not infer a synthetic pair's optimum from its edit script. Never feed diagnostic excess or tile counts into runtime admission.

Compare each batch with the **same jobs on ten-worker uncapped excess CPU**. Time all chunks through exact results as a single call. Report dispatch count, maximum and summed tiles, misses, retries, pairs/s, peak memory and cold setup. Optional GPU timestamps may overlap host waits. Keep them separate from host wall time.

**Decision.** Use development runs to pick at most one workload and size range for a fresh confirmation. Seek a gain at two adjacent sizes with comparable composition. If the gain requires duplicate jobs or disappears with one long job, document that limit. Advance to whole-batch maize timing only after a target-only win on a representative set. In that comparison include all ordinary CPU jobs and compete against the fastest validated whole-batch CPU policy. A win confined to enriched batches supports only that use case.

## P3 | Reduce CPU time without changing the score

Work in [the scalar sweep](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/cpu/excess.rs), [worker execution](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/cpu.rs) and [diagnostic code](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/cpu/diagnostic.rs). Keep an unchanged reference path for differential tests. Use development data for optimization and separate P1 evidence from any later implementation change.

1. **Profile first.** Break down routing, allocation, initialization, diagonal updates, exact-match extension and worker imbalance. Count visited cells, bytes reset, matching bases examined and the last worker's finish time. Profile with Instruments when available, or collect counters in a separate diagnostic build. Compare ten and four workers.
2. **Reuse the six scalar rows.** The current nontrivial sweep initializes four match and two deletion vectors per pair. Start with worker-local scratch and a full reset to the unreachable value `−1`. Measure this change alone. Then try clearing just the active interval and both guards. Test long → short → long calls, swapped orientations, prefix shortcuts, exhausted bounds, changed worker counts and repeated use across batches. Keep scratch exclusive to the task using it.
3. **Investigate a tighter diagonal range.** For excess layer `t` and budget `B`, returning from diagonal `k > d` costs at least `2(k − d)` more excess, even with an open deletion. Explore the upper bound `k ≤ d + floor((B − t)/2)`. Prove reachability, predecessor reads, same-layer insertion carry, guard handling and the endpoint convention before pruning. Preserve the scalar sweep as a fallback. Compare state traces on retained cells and test the exact budget boundary.
4. **Optimize extension only if profiling warrants it.** Compare safe word-at-a-time matching with the scalar loop. Cover unaligned slices, first and last mismatches, tails and bounds. Consider ARM NEON only after the portable version. The insertion recurrence uses a running maximum in the same layer, so adjacent diagonals cannot simply be updated independently.

**Decision.** Benchmark baseline, each change alone and the best combination with identical routing. Report both target-only and complete mixed results, including extra memory per worker. Retain a speed claim only if the complete batch clears the paired rule with parity. Recheck against the confirmed baseline on new inputs before updating M5 guidance. If a change only cuts allocations, report that narrower result.

## P4 | Make the exact CPU path usable from Rust

[The current crate](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/Cargo.toml) already exposes validated pairs and batches, WFA2 CPU scoring, bounded GPU scoring, [exact recovery](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/fallback.rs) and [ranking](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/src/rank.rs). Preserve each contract. Put the first supported addition behind the existing `wfa2` feature. A caller should be able to reuse a CPU pool without importing benchmark modules.

- **Proposed API.** Add a typed `CpuPolicy` and `CpuScorer::score_with_policy` accepting a borrowed batch. Provide plain WFA2 and the validated 6,001 bp excess policy. Keep 2,000 bp experimental until P1 passes. Keep `CpuScorer::score` behavior unchanged. Share the eligibility predicate between production and benchmark paths. Provide aggregate route counts separately if useful.
- **Show complete examples.** Demonstrate validation, scorer construction, reuse across two batches, ordered exact scores and error handling. Add a separate example for minimum-only ranking with all ties. Explain bounded GPU results, exact CPU fallback and the cost of creating a device or a pool.
- **Protect callers.** Test empty sequences, a zero-pair scoring batch, invalid bases, duplicate IDs, sparse unsorted IDs, common-query ranking, tied minima, empty ranking groups, nonmatching queries, recovery and errors. Compare rankings with exhaustive CPU results. Test independent scorer instances and document ownership.
- **Keep scope narrow.** No automatic CPU/GPU routing, public tiled kernel, arbitrary penalty scheme, traceback, C ABI, JNI bridge or package publication in this batch. Outline any future Kotlin/TASSEL needs separately, including stable IDs, sequence ownership and batch boundaries.

**Decision.** Require a working downstream-style example and doctests, compatibility with existing users and successful feature checks. Preserve `default = []` and `publish = false`. Update the README's Phase 3 status and links to agree with WK29. Clearly label confirmed, experimental and hardware-dependent behavior.

## P5 | Establish what the method contributes

Prepare a short method note and a cited comparison table. Begin with [Papamichail and Papamichail on approximate matching](https://arxiv.org/abs/0807.4368), [WFA](https://pubmed.ncbi.nlm.nih.gov/32915952/), [BiWFA](https://pubmed.ncbi.nlm.nih.gov/36749013/) and [WFA-GPU](https://pubmed.ncbi.nlm.nih.gov/37975878/). Follow their references and later citations. Search for length-difference-sensitive edit distance, affine-gap reweighting, diagonal potentials, zero-cost gap extension and parallel prefix scans in alignment.

1. Record the scoring model, terminal gaps, exactness, score versus traceback, parameter controlling work, memory, long-indel treatment and CPU/GPU strategy for each relevant method. Cite the closest equation or algorithm and link its primary source. Distinguish unit edit distance from this affine model.
2. Derive the transformation from [the implementation note](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/excess-wavefront.md). Orient the shorter sequence first, set `k = j − i` and track `C − k`. Show why the endpoint shift is the constant `d`. Under these penalties the first insertion base costs 1 and continuations 0. The first deletion base costs 3 and continuations 2. Substitutions still cost 1. Explain the increasing-diagonal prefix maximum, state dominance, termination and boundary cases.
3. Account for diagonal width, layers, match extension, row storage, parallel scans and barriers. Separate worst-case bounds from measured work. Include examples with similar length differences and very different excess costs. Compare WFA2 under the same scoring and output requirements.
4. Classify each claim as prior work, established equivalence, measured engineering result or unresolved contribution. Earlier work already considers edit distance minus length difference. Subtraction alone cannot support a novelty claim.

**Decision.** End with a defensible one-paragraph contribution statement, the strongest counterexample or closest prior work, and the smallest remaining experiment that could change the conclusion. A useful implementation result is a sufficient outcome.

## Appendix | Commands available at the reviewed revision

Run each shell block separately from the repository root. The first two use the checked-in evidence and Python 3. They do not launch a benchmark. The new P1 confirmation runner and P2 scaling runner are implementation tasks. Document their real commands alongside their tests once built.

### 1. Check the existing manifests and replay tests

```sh
set -eu
python3 -B tools/check_maize_gaps.py
python3 -B tools/wk29_panel.py check
for suite in wk29 wk29_panel wk_gap_range wk_gap_crossover wk_excess_overlap wk_tiled
do
    python3 -B "tools/test_${suite}.py"
done
```

### 2. Recompute the difficulty comparison and scratch budget

This verifies the archived jobs used in P2 and prints an illustrative plan for sequential 256-job chunks. It relies on the previous M5 limits. Runtime admission must use the device's actual granted limits.

```sh
python3 -B - <<'PY'
import sys
from statistics import median
sys.path.insert(0, "tools")
import wk_tiled as tiled

expected = {"mixed": (35, 36, 616, 99871, 17375),
            "gap_6001_10000": (64, 36, 358, 141598, 13962)}
panels = tiled.inputs()
assert set(panels) == set(expected)
print("panel jobs median_e max_e total_tiles longest_tiles")
for name, (_, jobs) in panels.items():
    work = tiled.model(jobs)
    excess = [cost - abs(a - b) for _, a, b, cost in jobs]
    row = (len(jobs), median(excess), max(excess),
           work["tiles"], work["longest_tiles"])
    print(name, *row)
    assert row == expected[name], (name, row)
    assert work["scratch_bytes"] == 298004 * len(jobs)

per_job = 7 * 4 * (10000 + 640 + 3)
limit = (128 * 1024**2) // per_job
assert (per_job, limit) == (298004, 450)
chunk = min(256, limit)
print("scratch_only_limit", limit)
print("jobs chunks peak_scratch_MiB_if_allocated_on_demand")
for n in (0, 1, 8, 16, 32, 35, 64, 128, 256, 257, 449, 450, 451, 512, 1024):
    print(n, (n + chunk - 1) // chunk,
          round(min(n, chunk) * per_job / 1024**2, 3))
PY
```

### 3. Check the Rust library and feature boundaries

Use the repository's Rust toolchain, a C/C++ compiler and CMake 3.16 or newer as described in [WK03](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/docs/handoffs/WK03.md). Run the GPU feature checks on macOS.

```sh
set -eu
git status --short --branch
git rev-parse HEAD
rustc -Vv
cargo test --locked
cargo test --locked --release --features wfa2 --lib --test reference
cargo test --locked --features wfa2 --doc
cargo check --locked --features maize
cargo check --locked --features gpu
cargo check --locked --features gpu,wfa2
cargo check --locked --all-features --all-targets
```

### 4. Run on the M5 with local sequences and Metal

The first two commands verify locally cached sequences. Use the [maize-gap protocol](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/testdata/golden/maize-gaps/protocol.md) and [WK29 protocol](https://github.com/maize-genetics/wavekernel/blob/c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b/testdata/golden/wk29-gaps/PROTOCOL.md) to locate prerequisites. Skip only checks whose inputs are unavailable. Do not regenerate an old evaluation panel to stand in for P1.

```sh
set -eu
python3 -B tools/check_maize_gaps.py --with-data
python3 -B tools/wk29_panel.py check --with-data
cargo test --locked --release --features wfa2 --lib cpu::excess::tiled -- --include-ignored --nocapture
cargo test --locked --release --all-features --lib tiled_metal_edges -- --ignored --nocapture
cargo test --locked --release --all-features --lib --bin wavekernel --test gpu_batch --test gpu_score --test parity --test reference -- --test-threads=1
```

### 5. Optional development reproduction

Use only to check that the existing pilots still work with the local development TSVs. Each launcher creates its own new output directory. These runs are development evidence and consume no new holdouts. Rest again before any qualifying measurement.

```sh
set -euC
stamp=$(date +%Y%m%d-%H%M%S)
cpu_out="runs/p2b-recheck-$stamp"
metal_out="runs/p4-recheck-$stamp"
test ! -e "$cpu_out" && test ! -e "$metal_out" || exit 1
python3 -B tools/run_gap_range.py --p2b "$cpu_out"
python3 -B tools/wk_gap_crossover.py "$cpu_out" > "$cpu_out/report.json"
python3 -B tools/wk_tiled.py --run "$metal_out"
python3 -B tools/wk_tiled.py "$metal_out"
```

## Return to the maintainer

Provide a short status table for P1–P5. Distinguish **implemented**, **tested on development data**, **independently confirmed**, **inconclusive**, **regressed** and **untested**. Include these items with the handoff.

- The revision and patch, changed files, exact commands, tests run and any skipped checks with reasons.
- A one-command offline replay for each new experiment. Verify hashes, expected trial counts, pair ordering, status handling, timing units and recomputed decisions. Add negative tests for corrupted inputs, missing rounds, dropped trials, incorrect scores and reordered results.
- One row per workload, worker count, control, candidate and round with the shared metrics. Identify any provisional measurements and all newly consumed data.
- A concise recommendation for today's M5 user, a separate list of unverified hypotheses, and the next action most likely to change the recommendation. Keep the prior confirmed baseline visible if the new work cannot yet support a change.
