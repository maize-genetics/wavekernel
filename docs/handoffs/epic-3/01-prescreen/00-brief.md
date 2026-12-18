# WaveKernel | Pre-screening and k-mer masking

## Desktop assignment

Work in [maize-genetics/wavekernel](https://github.com/maize-genetics/wavekernel). Start by checking the current checkout, repository instructions and outstanding work. Map the five tasks below to existing code and issues before assigning new numbers. Preserve local edits. Prepare a local implementation plan, then implement and test P1 first. Keep subsequent experiments separately reviewable. Leave publishing and issue creation to the maintainer.

The goal is to reduce total elapsed time for exact long-window maize alignment. Keep CPU-only WFA2 available. Keep all heuristic routes opt-in. Never drop a pair, force an inferred gap, or substitute an estimated score. Preserve input order, duplicate IDs where supported, and existing error semantics. Keep ranking and pruning experiments separate.

Read these files in the checkout first.

- `docs/handoffs/epic-3/01-prescreen/01-baseline.md` covers results, device controls and replay.
- `testdata/golden/maize-gaps/protocol.md` defines the panel, rules and timing protocol.
- `docs/handoffs/prescreen/metrics.tsv` contains the historical measurements.
- Review WK21 stability controls, WK23 sketch routing and any WK28 scheduling changes before adding new code. Preserve the original `bench --prescreen` replay.

## Starting evidence

The two M5 launches used 2,048 mixed pairs. Times are median milliseconds per batch. A miss means the bounded scorer could not finish within its score limit.

| Route | Launch A | Launch B | Remaining misses | Completable pairs sent to CPU |
|---|---:|---:|---:|---:|
| Ten-worker CPU | 332.7 | 349.0 | n/a | n/a |
| Metal first with recovery | 606.8 | 630.5 | 156 | 0 |
| Length bypass | 350.6 | 367.9 | 28 | 0 |
| Length plus unmasked chains | 445.2 | 471.4 | 13 | 12 |
| Length plus masked chains | 498.0 | 523.1 | 13 | 18 |

After length bypass, just 28 of 1,920 eligible pairs missed the GPU bound (1.46%). Both chains caught 15. Masked screening and grouping took 155–161 ms per batch. On 49 nearly balanced complex windows, both chains caught 36 of 46 misses. Keep this enriched sample separate from the mixed workload.

**First decision experiment.** Replay the frozen routing decisions with the scan removed and time the actual scoring pipeline. Also try routing all known misses directly to CPU using offline WFA2 labels. Label both as diagnostics unavailable at runtime. Compare with length alone at equal worker counts. If even free decisions save little time, deprioritize faster implementations of that policy. A changed batch composition can affect GPU throughput, so avoid extrapolating from miss counts alone.

## P1 • Integrate the proven length check

**Question** How much of the historical gain survives equal CPU resources?

1. Locate the experimental bypass and the shared bounded dispatch path. Reuse one tested helper before packing or copying GPU inputs. Preserve the raw GPU benchmark and any API that promises raw capacity results.
2. For the current global affine scheme, a positive absolute length difference d costs at least d + 1. Bypass only when this lower bound strictly exceeds the inclusive score limit. At S = 288, d = 287 remains eligible and d = 288 bypasses. Derive the check from the active scoring configuration. Disable it for unsupported modes or unproven bounds. Use overflow-safe arithmetic.
3. Partition by original position. Schedule bypass pairs on the CPU pool, submit eligible pairs to the GPU, recover capacity misses and scatter exact scores into the original order. Avoid empty dispatches. Record bypass, submitted, completed and recovered counts separately.
4. Compare GPU-first and bypass with four workers each, then ten each, holding scheduling and total CPU resources constant within each comparison. Retain the historical asymmetric comparison for context.

**Tests** Cover d = 0, 287, 288, 289 and 5,000 in both directions, a second score limit, equal-length divergent inputs, empty batches, all-bypass batches and interleaved recovery. Respect existing input validation. Verify zero bypassed GPU-completable pairs against the unscreened control and exact ordered WFA2 parity.

**Deliverable** A focused change with unit tests, a worker-matched timing table and a recommendation for the bounded path. Keep the CPU default unchanged pending evidence.

## P2 • Reuse reference-side indexes

**Question** How many genuine comparisons per reference window pay for index construction?

- Count actual repeated windows first. Identify which side is reused and preserve the original query sampling orientation. Benchmark one-off pairs separately from genuine one-to-many groups.
- Start with an immutable index scoped to a group. Store sampled forward 21-mer positions at stride 16. For strict masking, count every valid start on each side, saturating counts at two. A duplicate outside the sample must still disqualify a seed. Recompute candidate uniqueness per distinct candidate.
- Preserve the original 4,096-hit cap, weak-evidence fallback and chaining rules. Compare cached and uncached anchor sets, decisions and scores. Test repeats, ambiguous bases, short windows, changed sequence content and overlapping windows.
- Measure 1, 2, 4, 8, 16 and 32 comparisons per window where available. Label synthetic reuse separately. Report build time, lookup time, candidate scan time, memory per window, cold and warm batch times. Include grouping and any hashing in the timer.
- Estimate break-even reuse as build time divided by per-comparison savings before build cost, rounded up. If savings are zero or negative, report no break-even. Verify the estimate against measured totals and length bypass.

**Deliverable** A reuse curve and measured break-even point. Add a bounded cross-batch cache only if reuse warrants it. Include sequence identity, orientation and parameters in cache identity. Treat upstream RopeBWT-PHG anchors as a later comparison requiring matching coordinates and uniqueness semantics.

## P3 • Compare cheaper sequence summaries

**Question** Can a sparse screen catch difficult, nearly balanced windows within the time saved by routing?

1. Reproduce WK23 sketch routing. Profile extraction, counting, matching, chaining and allocation separately. Check for existing packed or rolling representations before adding another.
2. Start with one sparse positional method such as minimizers and one inexpensive similarity measure such as sampled k-mer containment. Compare both with WK23 and length alone. Consider syncmers or MinHash only if the first results identify a specific weakness.
3. Keep k = 21 initially. Vary sampling density on development data. Compare at similar seed counts and report seeds per kilobase. Track how often repeats or sparse evidence trigger fallback. Separate the effect of sampling from masking by testing the same seeds with masking on and off.
4. Report additional misses caught among length-eligible misses, unnecessary diversions, scan time per eligible pair and end-to-end time. Preserve the original GPU eligibility decision when evidence is weak.

**Deliverable** A table of speed and routing accuracy. Advance only methods with plausible end-to-end savings. A higher detection rate alone is insufficient.

## P4 • Evaluate GPU pre-screening conditionally

**Question** Is a specific parallel operation still expensive enough to justify GPU dispatch?

Run P5 on the CPU first. Proceed here if profiling identifies a dominant operation and the free-decision experiment leaves enough time to recover dispatch costs.

- Port one operation at a time through the existing Rust, wgpu and WGSL stack. Start with extraction or fingerprint generation. Keep chaining on CPU initially. Represent exact 42-bit 21-mer keys with two u32 words where needed. Verify against the CPU implementation.
- Compare existing packed inputs with any additional packing path. Measure dispatch, transfers, synchronization, compaction and readback. Prefer a compact per-pair decision when feasible. Include contention with alignment on the same GPU.
- Test small and large batches, partial workgroups, buffer limits, repeated keys and unsupported devices. Retain a CPU fallback and report device-specific results.

**Deliverable** A CPU versus GPU timing breakdown and an explicit decision on further porting. Stop if only kernel time improves.

## P5 • Screen selectively

**Status:** The [development pilot and regression instructions](P4-P5-selective-screen.md)
cover `bench --selective-screen`. The pilot favors length alone on bounded
Metal. The rested two-launch regression is still pending.

**Question** Can we avoid chaining most of the 1,920 eligible pairs while retaining the benefit on complex windows?

1. Apply length bypass first. Use the cheapest promising P3 signal on remaining pairs. Route likely easy pairs to GPU and likely over-limit pairs to exact CPU scoring. Reserve chaining for uncertain pairs with sufficient anchor evidence. Fall back to the length decision on overflow or weak evidence.
2. Compare length alone, length plus sketch, sketch plus selective unmasked chaining, and the same with masking. Include full chaining as a cost control. Reuse P2 indexes only in separately labeled runs.
3. Tune thresholds on development data only. Try limiting chaining to 1%, 5%, 10% and 25% of eligible pairs. Include the cost of selecting those pairs. Freeze thresholds and deterministic tie handling before evaluation.
4. Log counts and time at each stage. Report how many extra misses each stage catches and how many completable pairs it diverts. Remove stages whose downstream savings fail to cover their cost.

**Deliverable** A recommended routing policy by workload, including the option to retain length alone.

## Evaluation and completion

Run the existing CPU-side checks from the repository root before changing behavior.

```sh
python3 -B tools/check_maize_gaps.py
python3 -B tools/test_wk_adaptive.py
p=docs/handoffs/prescreen
python3 -B tools/wk_prescreen.py --diagnostic "$p/dev.jsonl.gz"
python3 -B tools/wk_prescreen.py "$p"/eval-{a,b}.jsonl.gz --stability "$p"/ac-{a,b,c}.jsonl.gz
```

Replay verifies saved evidence. Run fresh release benchmarks for new performance claims. If assemblies or Metal are unavailable, finish CPU tests and provide exact pending commands and prerequisites. Do not mark device validation complete.

- Use chromosomes 1–4 for development. Treat the published chromosome 5–6 results as a regression comparison. Reserve fresh independent loci for confirmation of a newly selected policy. Protect WK29 confirmation data.
- Follow the frozen power, rest, stability, warmup and paired-trial protocol. Record commit, hardware, versions, worker counts and input hashes. Keep mixed, repeat-rich, ordinary, large-gap and balanced complex results separate.
- Time the full batch from screening through ordered score restoration, including index construction where applicable. Report median, p95, pairs/s, peak memory and stage timings. With ten observations, flag that nearest-rank p95 is the maximum.
- Require zero ordered score discrepancies against WFA2. For a performance win, use paired baseline time divided by candidate time greater than 1.05 in at least 8 of 10 trials in each of two stable launches. Compare P1 with GPU-first, later screens with length alone, and masking with its unmasked counterpart as well. Claim a GPU advantage only with real GPU completions and wins against all relevant CPU controls.
- Return changed files, tests run, reproducible commands, raw result locations, a comparison table and a keep, revise or stop decision for each experiment. Separate measured outcomes from proposals. Keep large generated inputs outside Git.
