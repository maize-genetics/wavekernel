# WaveKernel | Desktop Codex handoff

**Project goal** — Find out when a Mac GPU can score a batch of DNA sequence pairs faster than an optimized multicore CPU while returning exactly the same answers.

**Stack** — Rust host, `wgpu`, WGSL compute shaders, Apple silicon first.  
**Time box** — One hackathon week. A reproducible result is useful even if the CPU wins.

## Start here, Codex

Set up **WaveKernel** as a standalone project using the TASSEL 6 planning and issue conventions below. The first session is for project setup and issue planning. Leave the alignment implementation to the individual tasks.

1. Inspect the current workspace, its instructions, Git remotes and branches. If a WaveKernel repository is open, preserve its existing work. Otherwise prepare the files locally in a new `wavekernel/` directory. Treat TASSEL 6 as a read-only reference. The GitHub owner and repository visibility are unspecified.
2. Write `docs/llm_notes/WAVEKERNEL_ROADMAP.md`, `docs/planning/epic.md` and eight task drafts in `docs/planning/issues/<id>-<slug>.md`. Include the dependency diagram and completion criteria in the epic. Expand each task using the issue headings at the end of this file so a fresh session can work from the issue alone.
3. If the user has requested GitHub setup for a confirmed WaveKernel destination, apply the drafts there. Reuse matching issues, labels and project items. Link native sub-issues to the epic, add dependency links where available and put the epic and tasks on the project. Replace planning IDs in issue references with real issue numbers and retain the stable IDs in the roadmap. If access is limited, keep the drafts and list what remains.
4. Verify the issue count, dependencies and links. Return the file paths or GitHub URLs, a short dependency summary, and the first ready task. No changes to TASSEL 6, automatic merges or public releases.

## Parent epic

**Title** — WaveKernel: exact GPU wavefront alignment on Apple silicon  
**Label** — `epic`  
**Suggested project** — WaveKernel · GPU alignment proof of concept

### Research question

For each sequence length and divergence level, what is the smallest tested batch where the complete GPU path consistently beats multicore WFA2 on the same Mac? How often does the GPU need help from the CPU?

Pairwise alignment finds the lowest-cost way to match two sequences while allowing substitutions, insertions and deletions. The Wavefront Alignment Algorithm (WFA) explores increasing costs and advances over runs of exact matches. Similar sequences often require much less work than filling the entire alignment matrix.

The GPU can process independent pairs concurrently. Within a pair, threads can also advance different diagonals at the same cost. The main risks are uneven work across pairs, limited workgroup memory, synchronization and the overhead of preparing small batches.

### Architecture and scope

- **Rust** validates inputs, prepares batches, submits work, restores result order, runs fallback and records timings.
- **wgpu** runs the WGSL shader through Metal on macOS. No CUDA, PyTorch or Metal Performance Shaders dependency is needed. The same shader can later be tested on Vulkan, Direct3D 12 or browser WebGPU.
- **WFA2-lib** supplies independent CPU reference scores, a competitive CPU baseline and exact fallback. Use one worker and a configurable pool across pairs.
- **Demo** — Given a maize window and candidate haplotype windows with the same flanking anchors, rank the candidates by cost and show ties. Use seeded synthetic windows if real examples are unavailable. Window selection and haplotype inference are separate problems.

Defer traceback and CIGAR output, heuristic banding, local and semiglobal alignment, read mapping, browser support and integration with PHG, RopeBWT-PHG, BioKotlin or TASSEL. A second native backend is a stretch test.

### Scoring contract

Compute exact global, score-only alignment of uppercase `A/C/G/T` strings. Return one nonnegative integer cost per pair in input order. Reject unsupported symbols explicitly. A match costs 0, a substitution costs 1, and a gap of length *k* costs *1 + k*. WFA2 parameters are mismatch 1, opening 1 and extension 1. Normalize the reference score sign after checking for errors.

| First sequence | Second sequence | Expected cost | Reason |
| --- | --- | ---: | --- |
| `ACGT` | `ACGT` | 0 | Identical |
| `ACGT` | `ACCT` | 1 | One substitution |
| `AC` | `A` | 2 | One-base gap |
| `ACGT` | `A` | 4 | Three-base gap |
| `ACGTACGT` | `ACTTACAGT` | 3 | Substitution and one-base gap |

### Sub-issues by wave

Use the following IDs for planning only. Each row becomes one `agent-task`. The day is a target, and the dependencies determine when work can start.

| Day | Wave | ID and roadmap todo | Task | Depends on | Run on |
| --- | --- | --- | --- | --- | --- |
| 1 | Foundation | WK01 · `bootstrap` | Rust skeleton and CI | None | Headless |
| 1 | Contracts | WK02 · `score-contract` | Scoring API and fixtures | WK01 | Headless |
| 2 | Baselines | WK03 · `cpu-reference` | WFA2 reference and CPU timing | WK02 | Mac |
| 2 | Baselines | WK04 · `gpu-batches` | Device setup and batch buffers | WK02 | Mac |
| 3 | Compute | WK05 · `wgsl-score` | Bounded GPU scoring | WK04 | Mac |
| 4 | Validation | WK06 · `exact-fallback` | Fallback and score parity | WK03, WK05 | Mac |
| 4 | Validation | WK07 · `bench-runner` | Reproducible benchmark runner | WK03, WK04 | Headless, then Mac |
| 5 | Decision | WK08 · `crossover` | Measure, demonstrate and recommend | WK06, WK07 | Mac |

```mermaid
flowchart TD
    A["WK01 · Bootstrap"] --> B["WK02 · Scoring contract"]
    B --> C["WK03 · CPU reference"]
    B --> D["WK04 · GPU buffers"]
    D --> E["WK05 · WGSL scoring"]
    C --> F["WK06 · Fallback and parity"]
    E --> F
    C --> G["WK07 · Benchmark runner"]
    D --> G
    F --> H["WK08 · Results and demo"]
    G --> H
```

WK03 and WK04 can proceed together. WK07 can develop against the WK02 interface with a test double while WK05 and WK06 progress. Only real device runs count as GPU measurements.

## Expand these into the eight task issues

Use the title verbatim after each ID. The commands below are proposed verification targets for the new project. Make them runnable in the owning task and record actual output when executed.

### WK01 · build: bootstrap the Rust crate and CI

Create a single Cargo package with a library and minimal CLI. Add a reproducible toolchain, lockfile, README and CPU-only CI. Document the development workflow, decision records and handoff templates described below.

- [ ] A clean checkout builds and tests without a GPU or a system WFA2 installation.
- [ ] CI runs `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test --locked`.

### WK02 · feat(core): define the batch scoring contract and fixtures

Specify pair IDs, validation, ordered results and explicit statuses for completed, over-limit and failed work. Define the interface used by both backends. Store hand-checked examples as test fixtures. Test the interface with a stub before either backend exists.

- [ ] Cover the five examples above, both empty inputs, one empty input, repeated bases, unequal lengths, terminal gaps, reversed pairs and invalid symbols. Test ordering and error handling here. WK03 verifies the expected costs.
- [ ] Verify with `cargo test --test contract`. No GPU or WFA2 linkage is needed.

### WK03 · feat(cpu): integrate WFA2 as the exact CPU reference

Pin a WFA2 revision and document how to build it with the optional `wfa2` feature. Use global, score-only mode with heuristics disabled. Generate expected scores with a reproducible script and record the revision, parameters, seed and checksums.

- [ ] The reference agrees with the hand-checked examples. One worker and multiple workers produce identical ordered costs.
- [ ] Verify with `cargo test --release --features wfa2 --test reference`. Keep the CPU reference independent of WGSL.

### WK04 · feat(gpu): submit ordered batches through wgpu on Metal

Use the TASSEL 6 Rust harness as a guide to adapter discovery, buffer reuse and timing. Define the Rust and WGSL layout for bases, offsets, lengths and results. Check adapter limits and split oversized batches safely.

- [ ] A simple round-trip shader preserves every pair ID and length across mixed and split batches. Log the adapter, backend and relevant limits.
- [ ] Verify with `cargo test --release --features gpu --test gpu_batch` on a real Metal device. Report unavailable hardware explicitly.

### WK05 · feat(gpu): compute bounded affine-gap WFA scores in WGSL

Start with one workgroup per pair. Distribute diagonals across threads, keep score iterations on the GPU and retain only the recent match, insertion and deletion wavefronts. Keep barriers in uniform control flow. Document the score bound and storage calculation.

- [ ] The shader returns exact costs for in-range fixtures and an explicit over-limit status when capacity is exhausted. A cost exactly at the bound is valid.
- [ ] Verify with `cargo test --release --features gpu --test gpu_score`. Disable fallback in this test so a CPU answer cannot hide a GPU bug.

### WK06 · feat(core): recover over-limit pairs and verify exact scores

Recompute over-limit pairs through WFA2 and restore input order. Expose GPU completion and fallback counts. Propagate unexpected errors separately. Compare GPU-completed pairs and the final combined output independently against WFA2.

- [ ] Zero cost disagreements across seeded batches, adversarial examples and cases below, at and above the bound. Include a mixed batch with both execution paths.
- [ ] Verify with `cargo test --release --all-features --test parity`. Retain reproducible inputs for any failure.

### WK07 · feat(bench): add a reproducible CPU and GPU benchmark runner

Generate deterministic workloads from the matrix below. Emit machine-readable records with per-trial timings, engine, input checksum, hardware and fallback counts. Support the same in-memory inputs for all engines. Implement the `bench --smoke` and `bench --full` CLI modes.

- [ ] A smoke run reproduces input checksums and validates the report schema. Identify test doubles and exclude them from performance reports.
- [ ] Verify with `cargo test --test bench_report`. WK08 runs the hardware smoke test after both engines are connected.

### WK08 · feat(cli): demonstrate candidate ranking and report the crossover

Connect the combined scorer to the benchmark runner and add a `demo` command that shows ordered candidate costs and every minimum-cost tie. Run the benchmark after parity passes. Write `docs/poc/wavekernel-benchmark.md` with commands, trial data, throughput curves, limitations and a recommendation for each workload.

- [ ] Show the fastest correct backend for each workload, marking ties or inconclusive cases. Report when no crossover was observed. Keep real and synthetic results separate.
- [ ] Verify with `cargo test --release --all-features`. Then use `cargo run --release --all-features --` with each of `bench --smoke`, `bench --full` and `demo`. Document the demo command in the README.

## Measurement and decision rules

| Variable | Initial experiment |
| --- | --- |
| Hardware | Apple silicon Mac, ideally an M2 MacBook Air. Record the actual chip, memory, OS and backend. |
| Starting lengths | 150 and 1,000 bp. Add 5,000 bp after validation. |
| Synthetic edit rates | 1% and 5%. Record the seed, substitution and gap mix, and actual optimal scores. |
| Pairs per batch | 1, 32, 256, 2,048 and 8,192. Test grouped and mixed batches. |
| Comparators | Optimized WFA2 with one worker, multicore WFA2 and the complete GPU path with fallback. |

Start with identical in-memory pairs and stop when ordered results are available on the CPU. Include packing, submission, synchronization, readback and fallback. Separate cold startup from warm operation. Alternate run order over at least five trials and repeat small batches enough to time reliably.

Record median latency, spread, pairs per second, CPU time divided by GPU-path time, score disagreements, GPU completion fraction and fallback time. Preserve build flags, versions, worker count and score limit. Distinguish host dispatch time from GPU execution time.

**Epic completion** requires exact agreement, evidence of real GPU execution and a reproducible comparison. Recommend further GPU work where end-to-end gains over multicore WFA2 exceed run-to-run noise. A documented CPU win or inconclusive result is valid. A run with no working GPU leaves the hardware question open.

## TASSEL 6 workflow to carry over

### Repository and issue structure

- In `docs/llm_notes/WAVEKERNEL_ROADMAP.md`, keep a short overview and a YAML `todos` list with stable `id`, `content` and `status` fields. Start unimplemented tasks as `pending`.
- Put session instructions in `AGENTS.md`, architecture decision records in `docs/adr/`, the handoff template in `docs/handoff/TEMPLATE.md`, reference fixtures in `testdata/golden/` and benchmark notes in `docs/poc/`. Track CPU and GPU correctness in `docs/parity-ledger.md`.
- Adapt `.github/ISSUE_TEMPLATE/agent-task.yml` and `.github/pull_request_template.md` to Rust. Use the issue headings **Goal**, **Roadmap section and todo id**, **Reference sources**, **Contracts and ADRs to build on**, **What to build**, **Done when**, **Out of scope**, **Verification commands**, **Where should this run** and **Depends on**. Include concrete links and checkboxes. Cite only ADRs that exist.
- Use `epic` for the parent and `agent-task` for each child. Add `adr`, `needs-decision` or `golden-update` only when applicable. Protect generated reference data from hand edits. Explain new dependencies and record architectural changes in an ADR.
- Suggested board columns are **Backlog**, **Ready**, **In progress**, **In review** and **Done**. Use the existing board fields if present. Start WK01 in Ready and promote dependent work as prerequisites merge.

### Session and PR handoff

Read `AGENTS.md`, the selected issue, its roadmap section, cited decisions and the latest relevant handoff. Use one task per session, one `feature/<issue>-<slug>` branch from `develop` and one PR targeting `develop`. Reserve `main` for releases. Use Conventional Commits and leave merging to the maintainer.

Include the issue link, a scope checklist, actual verification output and a handoff covering status, changes, decisions, deviations from WFA2, open questions, next step and out-of-scope observations. Save multi-session notes under `docs/handoff/<issue>-<slug>.md`.

## Reference links

- **TASSEL 6 planning** — [AGENTS.md](https://github.com/maize-genetics/tassel-6/blob/develop/AGENTS.md), [workflow ADR](https://github.com/maize-genetics/tassel-6/blob/develop/docs/adr/0016-agentic-development-workflow.md), [roadmap](https://github.com/maize-genetics/tassel-6/blob/develop/docs/llm_notes/TASSEL_6_KMP_ROADMAP.md), [agent task form](https://github.com/maize-genetics/tassel-6/blob/develop/.github/ISSUE_TEMPLATE/agent-task.yml), [PR template](https://github.com/maize-genetics/tassel-6/blob/develop/.github/pull_request_template.md), [handoff](https://github.com/maize-genetics/tassel-6/blob/develop/docs/handoff/TEMPLATE.md).
- **Examples** — [GPU epic #111](https://github.com/maize-genetics/tassel-6/issues/111), [Rust benchmark task #113](https://github.com/maize-genetics/tassel-6/issues/113), [phased epic #181](https://github.com/maize-genetics/tassel-6/issues/181), [Rust GPU harness](https://github.com/maize-genetics/tassel-6/tree/develop/spikes/gpu-gram/rust).
- **Alignment** — [Original WFA paper](https://doi.org/10.1093/bioinformatics/btaa777), [WFA2-lib](https://github.com/Marco-Sola-Lab/WFA2-lib), [WFA-GPU](https://github.com/Marco-Sola-Lab/WFA-GPU) for the CUDA design and [Accelign](https://github.com/fkallen/Accelign) for comparison with tiled dynamic programming.
- **GPU stack** — [wgpu](https://github.com/gfx-rs/wgpu), [Naga](https://github.com/gfx-rs/wgpu/tree/trunk/naga) and the [WGSL specification](https://www.w3.org/TR/WGSL/).
