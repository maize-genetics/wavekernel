# Engineering handoffs

[Documentation](../README.md) · [Benchmark reports](../poc/README.md)

**Start here:** [Build WFA2](epic-1/WK03.md#build-and-verify) ·
[Use the Rust API](epic-4/P4-rust-api.md) ·
[Choose an M5 CPU cutoff](epic-4/P1-cpu-cutoff.md) ·
[Understand the method](epic-4/P5-method.md)

The archive follows the work in order. `WK` numbers identify project tasks.
`P` numbers restart with each study; `00-brief.md` is the original assignment,
not the final recommendation.

[1. Foundations](#epic-1--scoring-foundations) ·
[2. Metal](#epic-2--metal-performance-and-backend-selection) ·
[3. Long windows and ranking](#epic-3--long-windows-and-exact-ranking) ·
[4. CPU policy and method](#epic-4--cpu-policy-metal-scaling-and-method) ·
[5. Long sequences](#epic-5--long-sequences) ·
[6. Maize and FASTA](#epic-6--maize-and-fasta)

## Epic 1 · Scoring foundations

[Project brief](../planning/epic-1.md) · [Baseline report](../poc/wavekernel-benchmark.md)

- [WK03 · CPU reference and frozen inputs](epic-1/WK03.md)
- [WK04 · Ordered Metal batches](epic-1/WK04.md)
- [WK05 · Bounded Metal scoring](epic-1/WK05.md)
- [WK06 · Exact CPU recovery](epic-1/WK06.md)
- [WK07 · Benchmark runner and comparison rule](epic-1/WK07.md)
- [WK08 · Candidate ranking and crossover](epic-1/WK08.md)

## Epic 2 · Metal performance and backend selection

[Project brief](../planning/epic-2.md) · [Phase 2 decisions](../poc/wavekernel-phase-2.md)

- [WK09 · Profiling](epic-2/WK09.md)
- [WK10 · Workgroup size](epic-2/WK10.md)
- [WK11 · Score limits and storage](epic-2/WK11.md)
- [WK12 · Packed DNA and match extension](epic-2/WK12.md)
- [WK13 · Multiple pairs per workgroup](epic-2/WK13.md)
- [WK14 · Overlapping batches](epic-2/WK14.md)
- [WK15 · Two-bit Metal versus WFA2](epic-2/WK15.md)
- [WK16 · Founder ties at matched maize loci](epic-2/WK16.md)
- [WK19 · Backend selection](epic-2/WK19.md)

## Epic 3 · Long windows and exact ranking

[Phase 3 decisions](../poc/wavekernel-phase-3.md) ·
[WK29 frozen protocol](epic-3/WK29-freeze.md) ·
[WK29 rested results and replay](epic-3/WK29.md)

### Controls and candidate groups

- [WK20 · Packing and score limits](epic-3/WK20.md)
- [WK21 · Repeated Metal sessions and stability checks](epic-3/WK21.md)
- [WK22 · Bounded restart and recovery](epic-3/WK22.md)
- [WK23 · Sampled-match batching](epic-3/WK23.md)
- [WK24 · Four-founder candidate groups](epic-3/WK24.md)
- [WK25–26 · Frozen pilot protocol](epic-3/WK25-26-protocol.md)
- [WK25 · Short-window refinement](epic-3/WK25.md)
- [WK26 · Exact minimum with ordered ties](epic-3/WK26.md)
- [WK28 · Concurrent CPU and Metal scoring](epic-3/WK28.md)

### Long-window prescreening

[Brief](epic-3/01-prescreen/00-brief.md) · [Maize baseline](epic-3/01-prescreen/01-baseline.md) · [Frozen measurements](prescreen/metrics.tsv)

- [P1 · Worker-matched length bypass](epic-3/01-prescreen/P1-length-bypass.md) · [Timings](evidence/length-matched-dev.tsv)
- [P2 · Reference-side index reuse](epic-3/01-prescreen/P2-index-reuse.md) · [Timings](evidence/index-reuse-dev.tsv)
- [P3 · Sparse chains and containment](epic-3/01-prescreen/P3-sparse-screen.md) · [Timings](evidence/sparse-screen-dev.tsv)
- [P4–P5 · Dispatch decision and CPU routing](epic-3/01-prescreen/P4-P5-selective-screen.md) · [Timings](evidence/selective-screen-dev.tsv)

### Exact alignment and ranking

[Brief](epic-3/02-exact-alignment/00-brief.md)

- [P1 · CPU work order](epic-3/02-exact-alignment/P1-work-order.md)
- [P1C · Excess-cost wavefront and correctness proof](epic-3/02-exact-alignment/P1C-excess-wavefront.md)
- [P2 · CPU/Metal overlap](epic-3/02-exact-alignment/P2-cpu-metal-overlap.md)
- [P3A · Independent CPU ranking groups](epic-3/02-exact-alignment/P3A-rank-groups.md)
- [P3B · Batched Metal ranking](epic-3/02-exact-alignment/P3B-rank-metal.md)
- [P4 · Independent validation plan (WK29)](epic-3/WK29-freeze.md)

### M5 confirmation and follow-up pilots

[Brief](epic-3/03-m5/00-brief.md)

- [P1 · WK29 confirmation of the 6,001 bp cutoff](epic-3/WK29.md#rested-results)
- [P2A · Extending the CPU range](epic-3/03-m5/P2A-gap-range.md)
- [P2B · CPU crossover and capped restarts](epic-3/03-m5/P2B-gap-crossover.md)
- [P3 · Excess-cost CPU scoring with concurrent Metal](epic-3/03-m5/P3-excess-overlap.md)
- [P4 · Tiled Metal pilot](epic-3/03-m5/P4-tiled-metal.md)

## Epic 4 · CPU policy, Metal scaling and method

[Brief](epic-4/00-brief.md) · [Verification commands](epic-4/00-brief.md#appendix--commands-available-at-the-reviewed-revision)

- [P1 · Independent confirmation of the 2,000 bp cutoff](epic-4/P1-cpu-cutoff.md)
- [P2 · Matched tiled Metal scaling](epic-4/P2-metal-scaling.md)
- [P3 · CPU profiling, scratch reuse and tighter bands](epic-4/P3-cpu-profile.md)
- [P4 · Rust CPU policies and minimum-only ranking](epic-4/P4-rust-api.md)
- [P5 · Method, prior work and limits](epic-4/P5-method.md)

## Epic 5 · Long sequences

[Brief](epic-5/wavekernel-100kb-handoff.md) · [CPU baseline](epic-5/P1-cpu-baseline.md) ·
[Checked paths](epic-5/P2-checked-paths.md) · [Maize panel](epic-5/P6-maize.md) ·
[Scale](epic-5/P7-scale.md)

## Epic 6 · Maize and FASTA

[Brief](epic-6/wavekernel-epic-6-handoff.md) · [P1 · Loci](epic-6/P1-maize.md) ·
[P2 · Anchors](epic-6/P2-anchors.md) · [P3 · FASTA command](epic-6/P3-cli.md)

## Evidence and maintenance

Keep [trial logs and tables](evidence/) and [original prescreen data](prescreen/)
at their existing paths for replay. [WK03](WK03.md), [overlap](epic-3/overlap.md)
and [selective screening](epic-3/selective-screen.md) retain links from
checksummed documents. Add new studies under their epic and link them here.
