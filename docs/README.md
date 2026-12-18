# WaveKernel documentation

[Build and test](../README.md#build-and-test) · [Benchmark reports](poc/README.md) · [Engineering handoffs](handoffs/README.md)

## Choosing a backend

For Rust callers, start with the [CPU policy and ranking examples](handoffs/epic-4/P4-rust-api.md).
For the M5, see the [Phase 3 decisions](poc/wavekernel-phase-3.md) and
[Phase 2 guidance](poc/wavekernel-phase-2.md) for other workloads. The
[controlled experiments](poc/README.md) isolate batch size, edit rate,
gap size and preprocessing.

For long mixed maize windows, [WK29](handoffs/epic-3/WK29.md) confirmed the
6,001 bp CPU cutoff. [Epic 4 P1](handoffs/epic-4/P1-cpu-cutoff.md) extended it to
2,000 bp on independent regions at four and ten workers. The
[original prescreen](handoffs/epic-3/01-prescreen/01-baseline.md) and [worker-matched
length bypass pilot](handoffs/epic-3/01-prescreen/P1-length-bypass.md) cover earlier GPU experiments.
The [excess-cost method note](handoffs/epic-4/P5-method.md) compares prior work
and explains why few excess layers do not guarantee a fast alignment.

## Checking correctness and reproducing results

- [CPU reference and setup](handoffs/epic-1/WK03.md), [exact recovery](handoffs/epic-1/WK06.md)
  and [Metal parity ledger](parity-ledger.md)
- [Timing and comparison rules](handoffs/epic-1/WK07.md) and [rest, power and stability controls](handoffs/epic-3/WK21.md)
- Maize protocols: [original controls](maize-controls.md), [matched loci](../testdata/golden/maize-v2/protocol.md),
  [candidate groups](../testdata/golden/maize-v3/protocol.md) and
  [long gaps](../testdata/golden/maize-gaps/protocol.md)

Run commands from the repository root. Reports link to retained measurements.
Use `runs/` for new outputs and `data/` for large local inputs.

## Planning archive

The [initial project brief](planning/epic-1.md) and
[GPU optimization brief](planning/epic-2.md) record the original proposals.
Use the [handoffs](handoffs/README.md) for what was implemented and tested.
