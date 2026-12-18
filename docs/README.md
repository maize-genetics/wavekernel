# WaveKernel documentation

[Build and test](../README.md#build-and-test) · [Benchmark reports](poc/README.md) · [Engineering handoffs](handoffs/README.md)

## Choosing a backend

Start with the [Apple M5 recommendation](poc/wavekernel-phase-2.md).
The results depend on the workload and CPU worker count. The
[controlled experiments](poc/README.md) isolate batch size, edit rate,
gap size and preprocessing.

For long maize windows, read the [original prescreen](handoffs/maize-prescreen.md)
alongside the [worker-matched length bypass pilot](handoffs/length-bypass.md).
The pilot used development data; a rested regression comparison is pending.
The [prescreen assignment](handoffs/wavekernel-prescreen-handoff.md) describes
the remaining experiments.

## Checking correctness and reproducing results

- [CPU reference and setup](handoffs/WK03.md), [exact recovery](handoffs/WK06.md)
  and [Metal parity ledger](parity-ledger.md)
- [Timing and comparison rules](handoffs/WK07.md) and [rest, power and stability controls](handoffs/WK21.md)
- Maize protocols: [original controls](maize-controls.md), [matched loci](../testdata/golden/maize-v2/protocol.md),
  [candidate groups](../testdata/golden/maize-v3/protocol.md) and
  [long gaps](../testdata/golden/maize-gaps/protocol.md)

Run commands from the repository root. Reports link to retained measurements.
Use `runs/` for new outputs and `data/` for large local inputs.

## Planning archive

The [initial project brief](planning/epic-1.md) and
[GPU optimization brief](planning/epic-2.md) record the original proposals.
Use the [handoffs](handoffs/README.md) for what was implemented and tested.
