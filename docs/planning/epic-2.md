# WaveKernel Epic 2 | Desktop Codex handoff

**Repository** [maize-genetics/wavekernel](https://github.com/maize-genetics/wavekernel) · **Scope** One parent epic and eleven linked tasks, WK09–WK19 · **First ready task** WK09

## Start here, Codex

Set up Epic 2 in the existing WaveKernel repository, following the structure of [Epic 1](https://github.com/maize-genetics/wavekernel/issues/1), [WK07](https://github.com/maize-genetics/wavekernel/issues/7) and [WK08](https://github.com/maize-genetics/wavekernel/issues/9). This session covers planning and GitHub setup only. Leave implementation, benchmarking and merges for subsequent issue sessions.

1. **Inspect the destination.** Check the active repository, current instructions, permissions, labels, parent relationships and any GitHub Project used by Epic 1. Use the existing project and fields if present. Leave Epic 1, its closed tasks and the frozen evidence intact. Do not create a second board, invent owners or set dates.
2. **Check for existing work.** Search open and closed issues for the parent title, WK identifiers and equivalent work. Reuse matches. Treat WK identifiers as stable task names independent of GitHub issue numbers. If a WK identifier already means something else, flag the conflict and continue with unambiguous items.
3. **Create the parent and children.** Use the next section as the parent issue with the `epic` label. Use each subsequent WK heading as the full child title with the `agent-task` label. Each body ends at the next horizontal rule or end of file. Promote its ten subsection headings to level two. Keep the setup instructions out of the published issues.
4. **Link the work.** Attach each child as a native sub-issue. Replace each document-local parent link with the actual parent issue URL and replace WK references in the dependency fields with actual issue links. Add native blocking relationships where supported. Link the parent’s task table to the children. Keep the diagram labels readable. Apply existing project fields only where they match. WK09 starts ready. The rest follow the graph.
5. **Verify the result.** Re-read the parent and children. Confirm one epic, eleven distinct children, the listed labels, eleven parent links, fourteen prerequisite edges, no unresolved placeholders and no duplicate project items. Return the URLs, priority, dependencies and first ready task. If GitHub access is missing, save the remaining drafts locally under `docs/planning/epic-2/` and report exactly what was applied.

### Notes for the setup session

- The priority column is a planning recommendation. Epic 1 used `epic` and `agent-task` labels. Avoid creating extra labels for these priorities.
- All commands in the drafts are **existing baseline checks**. During implementation, add the concrete command for each new variant, its targeted tests and the observed output to the associated handoff in `docs/handoffs/epic-2/WKNN.md`. A baseline test alone cannot verify a proposed feature.
- Each task can be assigned independently once its prerequisites are resolved. Give each task a focused branch and PR following current repository practice. Keep the default build GPU-free. Use the current [CI workflow](https://github.com/maize-genetics/wavekernel/blob/main/.github/workflows/ci.yml) for headless checks.
- Hardware-dependent work may return an explicit evidence gap. Missing hardware leaves that platform unverified. Preserve the sequencing through WK18, while allowing WK19 to summarize available Apple results separately from pending vendor tests.

---

## WaveKernel: GPU performance optimization and scalability

### Research question

Where does the current GPU path spend its time, and for which sequence pairs, batch sizes and devices can exact WaveKernel scoring consistently beat optimized multicore WFA2? Use the answer to recommend a backend for each measured workload.

[WK08 at d8742f5](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/poc/wavekernel-benchmark.md) established the baseline on an Apple M5 with 24 GiB of unified memory. The four-worker pool won all 24 synthetic and six maize configurations. The timed batches had zero CPU recoveries and zero disagreements. The host timer could not isolate GPU execution.

| Selected warm workload | Pairs | One WFA2 worker | Four WFA2 workers | Metal, including host work |
| --- | ---: | ---: | ---: | ---: |
| Synthetic, 1 kb, 1% edits | 8,192 | 8.53 ms | 2.21 ms | 12.41 ms |
| Synthetic, 1 kb, 5% edits | 8,192 | 56.64 ms | 14.86 ms | 17.36 ms |
| Mixed maize development | 256 | 103.06 µs | 52.64 µs | 601.60 µs |

**Initial target.** Reduce complete GPU latency on the closest workload, 1 kb at 5% edits and 8,192 pairs, by roughly 25% to about 13.02 ms. A uniform 25% reduction applied to the [recorded trials](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/poc/synthetic.jsonl) would have passed eight of ten paired comparisons with unchanged CPU times. This is a planning estimate. Only fresh measurements establish a win.

**Why expand the maize test?** Every primary same-locus comparison beat its matched decoy in WK08. Yet all 40 primary 1 kb decoys needed CPU recovery. A separate exploratory calculation from the [held-out scores](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/poc/holdout.jsonl) found equal CML247 and Oh43 same-locus costs for 15 of 20 short windows and 4 of 20 long windows. The 150 bp and 1 kb groups include different sets of loci. Use matched windows in a new panel to investigate the length effect.

### Three separate decisions

- **Numerical correctness.** Preserve global, score-only affine alignment on uppercase A/C/G/T. Match = 0, substitution = 1 and a gap of length *k* costs *1 + k*, including terminal gaps. Compare raw in-range costs, capacity classifications and every final ordered result with WFA2. Only `OverLimit` triggers exact CPU recovery. Report unexpected failures.
- **Performance.** Keep the [WK07 protocol](../handoffs/epic-1/WK07.md). Time validated in-memory pairs through ordered host results, including packing, synchronization, readback and recovery. Separate cold setup, warm each engine twice and rotate order across ten paired trials. GPU wins require CPU time divided by GPU time above 1.05 in at least eight trials. CPU wins require that ratio below 1/1.05 in at least eight. Otherwise report inconclusive. Require release builds, same-configuration parity, zero disagreements and real GPU completions in every qualifying trial.
- **Biological usefulness.** Report candidate discrimination, between-founder ambiguity and fallback by candidate class separately. Preserve the original frozen panel as regression data. Evaluate new hypotheses with independent inputs.

### Dependency order

| Task | Experiment | Priority | Depends on |
| --- | --- | --- | --- |
| WK09 | Profile the GPU path | Critical | Ready |
| WK10 | Vary workgroup size | Critical | WK09 |
| WK11 | Vary score limits | Critical | WK09 |
| WK12 | Pack DNA and extend matches | High | WK09 |
| WK13 | Share groups across pairs | High | WK10, WK11 |
| WK14 | Pipeline batch transfers | High | WK09 |
| WK15 | Measure the crossover | High | WK12, WK13, WK14 |
| WK16 | Validate on new maize windows | High | WK15 |
| WK17 | Validate Vulkan | Medium | WK15 |
| WK18 | Compare CUDA libraries | Medium | WK17 |
| WK19 | Decide backend selection | Medium | WK16, WK18 |

```mermaid
flowchart TD
    WK09["WK09 · Profile the GPU path"]
    WK10["WK10 · Vary workgroup size"]
    WK11["WK11 · Vary score limits"]
    WK12["WK12 · Pack DNA and extend matches"]
    WK13["WK13 · Share groups across pairs"]
    WK14["WK14 · Pipeline batch transfers"]
    WK15["WK15 · Measure the crossover"]
    WK16["WK16 · Validate on new maize windows"]
    WK17["WK17 · Validate Vulkan"]
    WK18["WK18 · Compare CUDA libraries"]
    WK19["WK19 · Decide backend selection"]
    WK09 --> WK10
    WK09 --> WK11
    WK09 --> WK12
    WK10 --> WK13
    WK11 --> WK13
    WK09 --> WK14
    WK12 --> WK15
    WK13 --> WK15
    WK14 --> WK15
    WK15 --> WK16
    WK15 --> WK17
    WK17 --> WK18
    WK16 --> WK19
    WK18 --> WK19
```

### Completion criteria

- [ ] Reproduce the control, measure profiling overhead and identify the largest observed costs. Preserve the [original timings](https://github.com/maize-genetics/wavekernel/blob/main/docs/poc/timings.tsv) alongside the new comparisons.
- [ ] Record parity, raw trial data, supported configurations, fallback counts, memory and reproducible commands for every claimed result. Preserve original fixtures, checksums and WK08 evidence.
- [ ] Summarize each experiment as keep, reject or inconclusive. Publish the smallest **tested** GPU-winning batch where one exists and identify the best measured CPU choice elsewhere.
- [ ] Document new maize results separately from software parity, report missing challenge classes and explicitly mark untested devices.
- [ ] Deliver a final recommendation in `docs/poc/wavekernel-phase-2.md`. A correct, reproducible CPU win is a valid outcome. Distinguish unfinished experiments from negative results.

### Boundaries

This epic covers exact score-only performance, portability and workload selection. Defer traceback, CIGAR output, mapping, haplotype calls, a general FASTA CLI, browser support and production integration with PHG or TASSEL. Preserve existing reports under `docs/poc/`. Write new raw runs to a separate directory under `runs/`, keep large input data under `data/` and document access, hashes and reproduction commands for the retained evidence.

---

## WK09 · feat(bench): profile the complete Metal scoring path

### Goal

Find where the 17.36 ms goes on the closest WK08 workload. Separate time spent preparing results on the host from time on the GPU.

### Roadmap section and todo id

[Parent epic](#wavekernel-gpu-performance-optimization-and-scalability) · Profiling · WK09 · `profile-metal` · Critical priority

### Reference sources

[src/gpu.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu.rs) · [src/benchmark.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/benchmark.rs) · [src/bench/mod.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/bench/mod.rs) · [docs/handoffs/WK07.md](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/handoffs/WK07.md)

### Contracts and ADRs to build on

Keep the existing uninstrumented end-to-end timer and JSONL v1 reports reproducible. Mark profiling runs explicitly. Version changes to report semantics.

### What to build

- Measure packing, staging, encoding, submission, waiting, readback, decoding and recovery. Capture device timestamps where supported. Otherwise record device time as unavailable. Document overlapping intervals and avoid double counting.
- Replay the 8,192-pair 1 kb workloads at 1% and 5% edits, plus the 256-pair mixed maize workload. Compare profiling on and off, separating cold construction from warm scoring.

### Done when

- [ ] A phase breakdown and raw trials identify the largest measurable costs and quantify instrumentation overhead. Unsupported timing fields remain null.
- [ ] Report tests cover missing timestamps, unchanged scores and ordering. Save the baseline configuration and the commands to reproduce it.

### Out of scope

Shader changes, workload selection and changing the winner rule.

### Verification commands

Run these baseline checks and record the new experiment’s commands and results in `docs/handoffs/epic-2/WK09.md`.

```sh
cargo test --locked --test bench_report
cargo test --locked --release --all-features --test parity -- --nocapture
cargo run --locked --release --all-features -- bench --smoke
```

### Where should this run

Headless for report tests. Apple silicon with Metal for profiling.

### Depends on

None. First ready task in Epic 2.

---

## WK10 · perf(gpu): benchmark workgroup sizes for one pair per group

### Goal

Test whether fewer lanes help low-cost alignments with narrow wavefronts.

### Roadmap section and todo id

[Parent epic](#wavekernel-gpu-performance-optimization-and-scalability) · Kernel experiments · WK10 · `workgroup-size` · Critical priority

### Reference sources

[src/gpu/score.wgsl](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu/score.wgsl) · [src/gpu/score.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu/score.rs) · [tests/gpu_score.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/tests/gpu_score.rs)

### Contracts and ADRs to build on

Keep the same score cap, encoding, batch order and one pair per workgroup. The control uses 64 lanes. Barriers must remain uniform for idle lanes.

### What to build

- Compare 16, 32, 64 and 128 lanes where supported. Compile pipelines outside the warm timer. Record the actual settings and adapter limits.
- Compare low-cost maize, short synthetic pairs and the 1 kb, 5% target. Report time by workload. Treat potential lane utilization as a hypothesis until measured.

### Done when

- [ ] All tested widths match WFA2 and pass short exhaustive cases, terminal gaps, wide diagonals and the inclusive limit.
- [ ] Report each configuration against the unchanged 64-lane control. Preserve the control when gains are inconsistent.

### Out of scope

Packing several pairs into a group or changing the storage limit.

### Verification commands

Run these baseline checks and record the new experiment’s commands and results in `docs/handoffs/epic-2/WK10.md`.

```sh
cargo test --locked --release --features gpu --test gpu_score -- --nocapture
cargo test --locked --release --all-features --test parity -- --nocapture
cargo run --locked --release --all-features -- bench --smoke
```

### Where should this run

Apple silicon with Metal.

### Depends on

WK09.

---

## WK11 · perf(gpu): specialize wavefront storage by score limit

### Goal

Measure whether allocating fewer wavefront cells per group saves enough time to offset more frequent CPU recovery.

### Roadmap section and todo id

[Parent epic](#wavekernel-gpu-performance-optimization-and-scalability) · Kernel experiments · WK11 · `score-capacity` · Critical priority

### Reference sources

[src/gpu/score.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu/score.rs) · [src/gpu/score.wgsl](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu/score.wgsl) · [src/fallback.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/fallback.rs) · [docs/handoffs/WK05.md](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/handoffs/WK05.md)

### Contracts and ADRs to build on

The bound S is an inclusive alignment cost. Preserve the baseline kernel and the frozen WK08 configuration. Only explicit capacity misses enter WFA2 recovery.

### What to build

- Try S = 32, 64, 128 and 288 when legal. Derive actual allocations from seven rows, guards, alignment and the granted device limit. Report memory per group.
- Test controlled batches with zero, occasional, frequent and universal misses. Include recovery in end-to-end time. Keep precomputed optimal scores out of runtime selection.

### Done when

- [ ] For each S, cases at S−1, S and S+1 have the correct raw status, ordered recovered cost and ID. Unsupported configurations are reported.
- [ ] Compare throughput, GPU completions, recovery time and memory. Show where a smaller bound hurts. An all-miss run cannot establish a GPU win.

### Out of scope

Approximate banding, clipped scores and automatic routing.

### Verification commands

Run these baseline checks and record the new experiment’s commands and results in `docs/handoffs/epic-2/WK11.md`.

```sh
cargo test --locked --features gpu --lib
cargo test --locked --release --features gpu --test gpu_score -- --nocapture
cargo test --locked --release --all-features --test parity -- --nocapture
```

### Where should this run

Headless for storage tests. Apple silicon with Metal for comparisons.

### Depends on

WK09.

---

## WK12 · perf(gpu): compare packed DNA and word-wise match extension

### Goal

Measure whether compact storage or comparing more bases per operation improves long matching runs.

### Roadmap section and todo id

[Parent epic](#wavekernel-gpu-performance-optimization-and-scalability) · Kernel experiments · WK12 · `packed-extension` · High priority

### Reference sources

[src/gpu/pack.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu/pack.rs) · [src/gpu/input.wgsl](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu/input.wgsl) · [src/gpu/score.wgsl](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu/score.wgsl)

### Contracts and ADRs to build on

Keep uppercase A/C/G/T validation, byte-coordinate semantics at the public API, exact gap costs and the original byte-based kernel as the control.

### What to build

- Compare the current byte loop, a word-wise byte comparison and a two-bit DNA variant. Use XOR and a first-difference operation appropriate to the chosen bit order.
- Handle unaligned query and candidate offsets, tails, padding, empty inputs and sequence boundaries. Include host encoding time.

### Done when

- [ ] Test every starting offset within a word, first and last mismatches, equal runs across words and adjacent pairs with different padding. All costs match WFA2.
- [ ] Report bytes transferred, packing time, device time where available and end-to-end latency for each variant.

### Out of scope

Changing the alphabet, scoring model or existing on-disk fixtures.

### Verification commands

Run these baseline checks and record the new experiment’s commands and results in `docs/handoffs/epic-2/WK12.md`.

```sh
cargo test --locked --features gpu --lib
cargo test --locked --release --features gpu --test gpu_batch -- --nocapture
cargo test --locked --release --features gpu --test gpu_score -- --nocapture
cargo test --locked --release --all-features --test parity -- --nocapture
```

### Where should this run

Headless for packing tests. Apple silicon with Metal for shader tests and timing.

### Depends on

WK09.

---

## WK13 · perf(gpu): evaluate multiple alignments per workgroup

### Goal

Test whether sharing a workgroup among short alignments improves throughput when each pair uses only a few diagonals.

### Roadmap section and todo id

[Parent epic](#wavekernel-gpu-performance-optimization-and-scalability) · Kernel experiments · WK13 · `pairs-per-group` · High priority

### Reference sources

[src/gpu/score.wgsl](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu/score.wgsl) · [src/gpu/score.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu/score.rs) · [tests/parity.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/tests/parity.rs)

### Contracts and ADRs to build on

Give every pair independent scratch space and completion state. Keep all lanes in uniform control flow through workgroup barriers, even when a pair finishes early.

### What to build

- Compare one, two and four pairs per group where storage and lane limits allow. Include partial final groups. Document skipped combinations.
- Compare grouped and mixed inputs, including identical strings beside over-limit pairs. Evaluate any grouping overhead and restore the original result order.

### Done when

- [ ] No stalls, overwritten state or missing IDs in uneven batches, repeated submissions or dispatch splits. Raw and recovered scores pass parity.
- [ ] Compare against a single-pair control at the same cap. Report throughput, tail latency and recovery counts.

### Out of scope

Changes to CPU recovery or the scoring objective.

### Verification commands

Run these baseline checks and record the new experiment’s commands and results in `docs/handoffs/epic-2/WK13.md`.

```sh
cargo test --locked --release --features gpu --test gpu_score -- --nocapture
cargo test --locked --release --all-features --test parity -- --nocapture
cargo run --locked --release --all-features -- bench --smoke --maize
```

### Where should this run

Apple silicon with Metal.

### Depends on

WK10, WK11.

---

## WK14 · perf(gpu): overlap batch preparation, execution and readback

### Goal

Measure whether keeping multiple independent batches in flight improves sustained throughput.

### Roadmap section and todo id

[Parent epic](#wavekernel-gpu-performance-optimization-and-scalability) · Transport · WK14 · `async-batches` · High priority

### Reference sources

[src/gpu.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu.rs) · [src/gpu/pack.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu/pack.rs) · [src/fallback.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/fallback.rs) · [tests/gpu_batch.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/tests/gpu_batch.rs)

### Contracts and ADRs to build on

The synchronous path remains a reference. Preserve ordered results and explicit device failures. Keep memory use bounded and avoid reusing a buffer before completion.

### What to build

- Start with two buffer sets. Compare one and two outstanding submissions, staging the next batch while a previous one runs. Record memory and queue depth.
- Measure single-batch latency separately from a stream including fill and drain. Keep total pairs, input order, result handling and CPU work comparable.

### Done when

- [ ] Tests exercise out-of-order callbacks, uneven final chunks, split batches, buffer reuse and failed submissions. No stale or duplicated results.
- [ ] Report total elapsed time, sustained pairs per second, latency distribution and peak buffer usage. Retain the simpler path if overlap does not help.

### Out of scope

Kernel tuning, unbounded queues and changes to the public scoring contract.

### Verification commands

Run these baseline checks and record the new experiment’s commands and results in `docs/handoffs/epic-2/WK14.md`.

```sh
cargo test --locked --release --features gpu --test gpu_batch -- --nocapture
cargo test --locked --release --all-features --test parity -- --nocapture
cargo test --locked --test bench_report
```

### Where should this run

Headless for ordering and failure tests. Apple silicon with Metal for measurements.

### Depends on

WK09.

---

## WK15 · feat(bench): extend crossover tests across lengths, edit rates and worker counts

### Goal

Find which workloads, if any, favor the best verified GPU variant over competitive CPU configurations.

### Roadmap section and todo id

[Parent epic](#wavekernel-gpu-performance-optimization-and-scalability) · Performance validation · WK15 · `scale-benchmarks` · High priority

### Reference sources

[src/bench/workload.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/bench/workload.rs) · [src/bench/mod.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/bench/mod.rs) · [src/benchmark.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/benchmark.rs) · [docs/handoffs/WK07.md](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/handoffs/WK07.md) · [docs/poc/timings.tsv](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/poc/timings.tsv)

### Contracts and ADRs to build on

Keep the original matrix reproducible. Use a separate versioned plan with integer basis points for fractional edit rates. The existing single-worker engine is separate from the pool, which requires at least two workers.

### What to build

- Screen lengths 150, 500, 1,000, 2,000, 5,000, 10,000 and 25,000 bp at 0.1%, 1%, 2%, 5%, 10% and 15% nominal edits. Include 1, 32, 256, 2,048, 8,192, 32,768 and 131,072 pairs where feasible. Use grouped, mixed and fallback-heavy cases.
- Predeclare a manageable subset before each sweep. Estimate memory and run time first, use bounded chunks, log unavailable cells and reserve fresh seeds for confirmation. Include the WK08 controls.
- Compare one worker and pools of 2, 4, 6, 8 and 10 where feasible. Keep four workers as the historical comparator. Select a competitive pool on development runs and freeze it for confirmation. Record recovery worker counts separately.

### Done when

- [ ] A reproducible report includes raw paired trials, checksums, costs, throughput, peak memory, fallback counts and smallest tested winning batch per workload, or a CPU win or inconclusive result.
- [ ] Repeat leading configurations on fresh inputs with profiling disabled. Verify that mocks, all-fallback trials and failed parity runs cannot win.

### Out of scope

An exhaustive Cartesian product, interpolation between tested sizes and changing the historical benchmark in place.

### Verification commands

Run these baseline checks and record the new experiment’s commands and results in `docs/handoffs/epic-2/WK15.md`.

```sh
cargo test --locked --test bench_report
cargo test --locked --release --all-features --test parity -- --nocapture
cargo run --locked --release --all-features -- bench --smoke
```

### Where should this run

Headless for plan and schema tests. Apple M5 for direct comparison if available. Report other Apple chips separately.

### Depends on

WK12, WK13, WK14.

---

## WK16 · test(maize): evaluate more founders, difficult loci and ranking ties

### Goal

Test whether scores separate plausible candidates at the same locus, and quantify the cost of difficult candidates and fallback.

### Roadmap section and todo id

[Parent epic](#wavekernel-gpu-performance-optimization-and-scalability) · Biological validation · WK16 · `maize-validation` · High priority

### Reference sources

[docs/maize-controls.md](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/maize-controls.md) · [docs/handoffs/WK03.md](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/handoffs/WK03.md) · [docs/handoffs/WK08.md](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/handoffs/WK08.md) · [docs/poc/holdout.jsonl](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/poc/holdout.jsonl) · [tools/check_maize.py](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/tools/check_maize.py)

### Contracts and ADRs to build on

Preserve the original panel. Chromosomes 9–10 from WK08 have already been examined. Freeze a new independent evaluation split, eligibility criteria, annotations, exclusions, checksums and decision rules before tuning or scoring.

### What to build

- Add distinct NAM founder windows and new loci with verified coordinates. Compare 150 bp and 1 kb windows, adding longer windows where justified. Report matched decoys, same-locus founder ties, repeat-rich windows, transposable elements and verified duplicates separately.
- Report score margins, all tied minima, reverse-complement and order checks, and fallback by class. Include realistic mixtures of true candidates and decoys in separate performance runs. Never duplicate rows to reach a batch size.

### Done when

- [ ] A versioned manifest, integrity check and independent parity run reproduce counts and costs. Record missing annotations, overlaps and sample sizes by unique locus.
- [ ] Report same-locus vs decoy accuracy separately from between-founder ties. Without independent truth, describe score separation only. No inference of ancestry or haplotype accuracy.

### Out of scope

Relabeling the prior holdout as unseen, changing past thresholds or adding a production haplotype caller.

### Verification commands

Run these baseline checks and record the new experiment’s commands and results in `docs/handoffs/epic-2/WK16.md`.

```sh
python3 -B tools/check_maize.py
cargo test --locked --release --features wfa2 --test reference
cargo test --locked --release --all-features --test parity -- --nocapture
cargo run --locked --release --all-features -- bench --smoke --maize
```

### Where should this run

Headless for data integrity. Local machine with verified assemblies for preparation and a Metal Mac for timing.

### Depends on

WK15.

---

## WK17 · feat(gpu): validate the WGSL scorer on Vulkan with NVIDIA and AMD

### Goal

Determine how much of the existing shader and Rust transport can run unchanged on non-Apple hardware.

### Roadmap section and todo id

[Parent epic](#wavekernel-gpu-performance-optimization-and-scalability) · Portability · WK17 · `vulkan-portability` · Medium priority

### Reference sources

[Cargo.toml](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/Cargo.toml) · [src/gpu.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu.rs) · [src/gpu/score.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/gpu/score.rs) · [src/benchmark.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/benchmark.rs) · [.github/workflows/ci.yml](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/.github/workflows/ci.yml)

### Contracts and ADRs to build on

Preserve the current Metal path and GPU-free default build. Make Vulkan opt-in. An unavailable GPU or software adapter must be distinguishable from a qualifying hardware run.

### What to build

- Isolate backend discovery from packing and scoring. Enable Vulkan explicitly, remove Metal-only assumptions from reporting and use the actual adapter limits. Document every shader divergence.
- Run identical fixtures and a bounded WK15 subset on available NVIDIA and AMD hardware. Record GPU, driver, OS, limits, CPU and worker count. Compare with WFA2 on each host.

### Done when

- [ ] Headless checks and Metal regression tests pass. Each vendor has either a real parity log and timing report or a clear untested status.
- [ ] The report identifies device-specific limitations. A successful build alone cannot establish device support or speed.

### Out of scope

Browser integration, Direct3D 12 support and CUDA-specific code.

### Verification commands

Run these baseline checks and record the new experiment’s commands and results in `docs/handoffs/epic-2/WK17.md`.

```sh
cargo test --locked
cargo clippy --locked --all-features --all-targets -- -D warnings
cargo test --locked --release --features gpu --test gpu_batch -- --nocapture
cargo test --locked --release --features gpu --test gpu_score -- --nocapture
cargo test --locked --release --all-features --test parity -- --nocapture
```

### Where should this run

Linux with Vulkan hardware for vendor tests and an Apple silicon Mac for regression checks. Use the new documented backend selection for device tests.

### Depends on

WK15.

---

## WK18 · perf(gpu): compare WaveKernel with WFA-GPU and Accelign on NVIDIA

### Goal

Estimate the performance difference between portable WGSL and native CUDA libraries on the same NVIDIA GPU.

### Roadmap section and todo id

[Parent epic](#wavekernel-gpu-performance-optimization-and-scalability) · Portability · WK18 · `cuda-comparisons` · Medium priority

### Reference sources

[docs/handoffs/WK07.md](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/handoffs/WK07.md) · [src/cpu.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/cpu.rs) · [WFA-GPU](https://github.com/Marco-Sola-Lab/WFA-GPU) · [Accelign](https://github.com/fkallen/Accelign)

### Contracts and ADRs to build on

Compare exact global affine score-only modes with identical inputs, terminal gap behavior and signed cost normalization. Accelign uses tiled dynamic programming. Explicitly check the one-base gap cost because library conventions differ.

### What to build

- Pin revisions and flags. Use WFA2 as an independent reference, then compare WaveKernel Vulkan, WFA-GPU and Accelign where equivalent scoring is possible. Verify one- and three-base gaps cost 2 and 4. Disable approximate modes.
- Include input preparation, transfers, synchronization, conversion and recovery. Separate kernel-only timings and record any CPU work. Document unsupported combinations.

### Done when

- [ ] All comparable results match WFA2, including ordering and boundary cases. Publish a compatibility table and exclude mismatched modes from speed claims.
- [ ] A per-workload report links exact commands, versions, input checksums, trials and exclusions. Record unavailable hardware explicitly.

### Out of scope

A mandatory CUDA dependency, cross-machine speedup claims and comparisons that silently change scoring.

### Verification commands

Run these baseline checks and record the new experiment’s commands and results in `docs/handoffs/epic-2/WK18.md`.

```sh
cargo test --locked --release --features wfa2 --test reference
cargo test --locked --release --all-features --test parity -- --nocapture
cargo test --locked --test bench_report
```

### Where should this run

One NVIDIA host supporting both Vulkan and CUDA. Add the actual external build and run commands to this issue during implementation.

### Depends on

WK17.

---

## WK19 · feat(core): evaluate automatic CPU and GPU selection

### Goal

Decide whether a simple, opt-in policy can beat the best fixed backend on representative inputs. Retain a CPU recommendation wherever the evidence favors it.

### Roadmap section and todo id

[Parent epic](#wavekernel-gpu-performance-optimization-and-scalability) · Decision · WK19 · `backend-selection` · Medium priority

### Reference sources

[src/lib.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/lib.rs) · [src/cpu.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/cpu.rs) · [src/fallback.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/fallback.rs) · [src/bench/mod.rs](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/src/bench/mod.rs) · [docs/poc/wavekernel-benchmark.md](https://github.com/maize-genetics/wavekernel/blob/d8742f52adc3099d01f3ae94c785a613fc938fdb/docs/poc/wavekernel-benchmark.md)

### Contracts and ADRs to build on

Preserve explicit backend choices, exact costs, ties and order. Use only information available before scoring. Never use true optimal cost, known synthetic divergence, hidden labels or post-run fallback counts to route a batch.

### What to build

- Compare a single CPU worker, a worker pool and validated GPU configurations using batch size, lengths and measured device characteristics. Include policy overhead. Freeze thresholds before separate evaluation.
- Test unseen batches, distribution shifts, device absence and high fallback. Report the selected route and reason. Distinguish preflight CPU selection from unexpected device errors.

### Done when

- [ ] The final report gives each tested machine a recommendation, with speed, uncertainty, fallback, memory and cases where selection made performance worse. Unsupported platforms remain unclassified.
- [ ] Enable automatic selection only as an opt-in experiment if it demonstrates repeatable end-to-end gains and exact results. Otherwise retain explicit controls and document the negative result.

### Out of scope

Automatic production rollout, traceback, mapping and integration into TASSEL or PHG.

### Verification commands

Run these baseline checks and record the new experiment’s commands and results in `docs/handoffs/epic-2/WK19.md`.

```sh
cargo test --locked
cargo test --locked --release --all-features
cargo run --locked --release --all-features -- demo
cargo test --locked --test bench_report
```

### Where should this run

Headless for policy tests and each available validated hardware setup for timing. Record missing platform evidence separately.

### Depends on

WK16, WK18.
