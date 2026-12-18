# Engineering handoffs

[Documentation](../README.md) · [Benchmark reports](../poc/README.md)

## Long-window prescreening

- [Assignment and priorities](wavekernel-prescreen-handoff.md)
- [Original maize prescreen](maize-prescreen.md) and [frozen measurements](prescreen/metrics.tsv)
- [P1: worker-matched length bypass](length-bypass.md) and [development timings](evidence/length-matched-dev.tsv)
- [P2: reference-side index reuse](index-reuse.md) and [development timings](evidence/index-reuse-dev.tsv)
- [P3: sparse chains and containment](sparse-screen.md) and [development timings](evidence/sparse-screen-dev.tsv)
- [P4 dispatch decision and P5 CPU routing](selective-screen.md) and [development timings](evidence/selective-screen-dev.tsv)

## Scoring and verification

- [Epic 4 P5 · Excess-cost alignment, prior work and limits](epic4-p5.md)
- [Epic 4 P4 · Explicit Rust CPU policies and minimum-only ranking](epic4-p4.md)
- [WK03 · WFA2 and frozen inputs](WK03.md)
- [WK04 · Ordered Metal batches](WK04.md)
- [WK05 · Bounded Metal scoring](WK05.md)
- [WK06 · Exact CPU recovery](WK06.md)
- [WK07 · Benchmark runner and comparison rule](WK07.md)
- [WK08 · Candidate ranking and crossover](WK08.md)

## Metal performance

- [WK09 · Profiling](WK09.md)
- [WK10 · Workgroup size](WK10.md)
- [WK11 · Score limits and storage](WK11.md)
- [WK12 · Packed DNA and match extension](WK12.md)
- [WK13 · Multiple pairs per workgroup](WK13.md)
- [WK14 · Overlapping batches](WK14.md)
- [WK15 · Two-bit Metal versus WFA2](WK15.md)
- [WK19 · Backend selection](WK19.md)

## Scheduling and repeatability

- [Epic 4 P1 · Rested confirmation of the 2,000 bp CPU cutoff](epic4-p1.md)
- [Epic 4 P2 · Matched tiled Metal scaling on development targets](epic4-p2.md)
- [Epic 4 P3 · CPU profiling, scratch reuse and tighter bands](epic4-p3.md)
- [M5 P2A · CPU excess-cost range development comparison](gap-range.md)
- [M5 P2B · CPU crossover and capped restarts](gap-crossover.md)
- [M5 P3 · Excess-cost CPU scoring with concurrent Metal](excess-overlap.md)
- [M5 P4 · Tiled excess-cost scoring on Metal](excess-metal.md)
- [WK20 · Packing and score limits](WK20.md)
- [WK21 · Repeated Metal sessions](WK21.md)
- [WK22 · Bounded restart and recovery](WK22.md)
- [WK23 · Sampled-match batching](WK23.md)
- [WK28 · Concurrent CPU and Metal scoring](WK28.md)

## Maize panels and ranking

- [WK16 · Founder ties at matched loci](WK16.md)
- [WK24 · Four-founder candidate groups](WK24.md)
- [WK25 and WK26 · Frozen pilot protocol](WK25-26-protocol.md)
- [WK25 · Short-window refinement](WK25.md)
- [WK26 · Exact minimum with ordered ties](WK26.md)

## Retained evidence

Each handoff links to its own results and replay commands. Shared trial logs
and tables live in [evidence/](evidence/). The original prescreen stays in
[prescreen/](prescreen/) with its [checksum manifest](prescreen/SHA256SUMS).
