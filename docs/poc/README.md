# Benchmark reports

[Documentation](../README.md) · [Engineering handoffs](../handoffs/README.md)

## Apple M5 baseline

- [Original CPU and Metal comparison](wavekernel-benchmark.md): synthetic
  and maize workloads, four-worker WFA2, throughput and held-out scores.
- [Phase 2 backend recommendation](wavekernel-phase-2.md): ten-worker
  comparisons, automatic selection and when to retest Metal.

## Controlled experiments

1. [CPU/GPU crossover](experiment-1/README.md) — vary batch size, sequence
   length, edit rate and GPU score limit.
2. [Structural variation](experiment-2/README.md) — vary insertion size and
   measure how often Metal needs CPU recovery.
3. [Exact preprocessing](experiment-3/README.md) — test whether the host can
   prove scores before dispatching the remaining work.

Each experiment directory contains the report, summary data and raw rounds.
The original baseline files sit beside this index and are inputs to replay
tools. For real long-window routing, see the [maize prescreen handoffs](../handoffs/README.md#long-window-prescreening).
