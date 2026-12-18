# WaveKernel | Faster exact alignment and candidate ranking

**Desktop handoff · December 17, 2026 · [WaveKernel at 4883f8b](https://github.com/maize-genetics/wavekernel/tree/4883f8beef0c076c12c871e8ef422ee28eae37d3) · [Epic 3](https://github.com/maize-genetics/wavekernel/issues/29)**

## Assignment

Start with the **118 long-window pairs routed directly to WFA2**. Measure how much time individual alignments take and whether a few slow jobs leave workers idle. Then test one scheduling change against the current Rayon pool. Keep exact candidate ranking as a separate experiment for callers who need only the winning cost and every tie.

Work in the current checkout of [maize-genetics/wavekernel](https://github.com/maize-genetics/wavekernel). Read repository instructions, inspect the current branch and local edits, and compare subsequent changes with this snapshot. Reuse existing work and preserve unrelated edits. The four priorities below are local planning labels for this round. They follow the [previous pre-screening P1–P5 experiments](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/wavekernel-prescreen-handoff.md).

**First deliverable.** Implement and test Priority 1 locally. Return the per-pair timing distribution, worker utilization, a paired comparison against the existing scheduler, and a recommendation. Keep later experiments separately reviewable. Leave issue creation, pushes and publication to the maintainer.

| Priority | Decision to make | First comparison |
|---|---|---|
| 1. Expensive alignments | Is the CPU time dominated by uneven scheduling or the cost of alignment itself? | Existing Rayon order vs. largest length difference first |
| 2. CPU/GPU overlap | Which batches have enough work on both processors to justify concurrency? | Sequential vs. concurrent execution of the same partition |
| 3. Exact ranking | Can we process more candidate groups per second while retaining every tie? | Existing fixed-bound CPU ranker vs. parallel independent groups |
| 4. Independent validation | Which results reproduce on reserved inputs and specific devices? | Two fresh rounds against the strongest eligible same-host controls |

Set up the controls in Priority 4 before tuning. If every pair needs a score, follow Priorities 1 and 2. For a caller that needs only the minimum and tied IDs, Priority 3 can proceed independently.

## What the measurements establish

The four Apple M5 development pilots used the same 2,048 mixed chromosome 1–4 pairs. At the inclusive Metal score limit of 288, length alone sent 118 directly to CPU, submitted 1,930 to Metal, completed 1,908 there and recovered 22 on CPU. All four reported exact agreement with WFA2.

**The 118 pairs represent 5.76% of the batch. Their initial CPU phase took about 96% of wall time.** This describes the ten-worker sequential length-bypass configuration. It does not identify the slowest pair, prove worker imbalance or establish a speed advantage over CPU alone.

| Development pilot | Initial CPU share | Metal dispatch share | Recovery share | Modeled speedup from full overlap |
|---|---:|---:|---:|---:|
| [Matched workers](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/length-bypass.md) | 96.17% | 3.55% | 0.29% | 1.037× |
| [Index reuse](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/index-reuse.md) | 95.94% | 3.76% | 0.31% | 1.039× |
| [Sparse screening](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/sparse-screen.md) | 95.75% | 3.97% | 0.31% | 1.041× |
| [Selective screening](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/selective-screen.md) | 96.33% | 3.30% | 0.32% | 1.034× |

Each entry is the median of ten per-trial values for the length-only control. Dispatch includes packing through readback. Stage shares can differ from 100% in total. The last column models unchanged stage durations and zero new overhead. The appendix reproduces it from archived trials.

Three results guide the next experiments.

- **Match CPU resources.** On the mixed development batch with ten workers, CPU alone took 327.0 ms, Metal-first 324.6 ms and length bypass 328.3 ms. An earlier roughly 1.7× result used different loci and changed CPU parallelism. Use worker-matched controls for any new claim.
- **Count the work that remains.** In the selective pilot, recovery took 1.33 ms out of 406.34 ms. With advance knowledge of all 22 misses, the complete batch still took 435.19 ms. Every pair still needed an exact score.
- **Keep pre-screening optional.** The long-gap panel had no query reuse. Indexing helped repeated queries relative to rebuilding the same screen, but failed to beat length alone consistently. Revisit it when a new workload demonstrates real reuse and sufficient time savings. Defer additional masking and GPU screening work on the present panel.

## Shared correctness requirements

- Use the existing end-to-end global affine scoring rules. A match costs 0, a substitution costs 1 and a gap of length `k` costs `1 + k`, including terminal gaps. Preserve uppercase A/C/G/T validation, empty-sequence behavior, unique IDs within a batch and input order.
- For absolute length difference `d`, the lower bound is 0 when `d = 0` and `d + 1` otherwise. Reuse the overflow-safe helper in [src/lib.rs](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/src/lib.rs). At limit 288, a difference of 287 remains eligible and 288 bypasses. Equal-length divergent pairs may still miss.
- In all-score mode, return one exact result per input. Keep raw GPU APIs intact. Recover only genuine `OverLimit` results and propagate device, validation and backend failures. Verify raw statuses for submitted pairs and ordered final costs against inline WFA2 outside timing.
- In ranking mode, return the full-window minimum and every tied candidate ID in original order. Never substitute a partial score vector for all scores. Keep all new paths opt-in and preserve the GPU-free default build.

## Priority 1 | Reduce the cost of difficult alignments

**Question.** Does a different work order shorten the batch, or do the workers already stay busy until the final few alignments?

Start in [src/cpu.rs](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/src/cpu.rs), [src/fallback.rs](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/src/fallback.rs) and the [adaptive scheduler](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/src/bench/adaptive/schedule.rs). The current pool already uses Rayon with a thread-local WFA2 aligner. Each native aligner runs single-threaded. Preserve that baseline.

### 1A. Profile the expensive subset

Use the [locked maize-gaps panel](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/testdata/golden/maize-gaps/protocol.md). Reconstruct the subset from the mixed manifest in original order. Keep the deliberately enriched gap, complex, repeat-rich and ordinary panels separate.

| Absolute length difference | Direct CPU pairs | Median exact cost above the length lower bound |
|---|---:|---:|
| 288–999 bp | 49 | 83 |
| 1,000–3,999 bp | 27 | 46 |
| 4,000–6,000 bp | 7 | 229 |
| 6,001–10,000 bp | 35 | 35 |

None of the 118 attained the single-gap lower bound. A 5 kb length difference alone does not establish a pure 5 kb gap. These counts and excess costs come from the development manifest and saved WFA2 scores. They provide no per-pair timing information.

1. Add an opt-in diagnostic that records trial, input index, ID, both lengths, absolute difference, worker, start and finish relative to batch start, exact cost and outcome. Buffer records per worker and write them after timing. Measure instrumentation overhead separately.
2. Report median, p95 and maximum pair durations by bin, the ten slowest pairs and the fraction of summed worker time they consume. Record each worker’s busy time and finish time. Distinguish summed worker time from elapsed batch time.
3. For a scheduling diagnostic, let `W` be the sum of task durations, `L` the longest task and `p` the worker count. Compare CPU phase time with `max(W / p, L)`. This is an optimistic reference under fixed task durations. Use the observed worker timelines to check for idle time near the end.
4. Compare the 118-pair subset with its behavior inside the complete 2,048-pair batch. Preserve the original input order in the reference. Use exact costs and previous timings only for offline analysis.

### 1B. Test scheduling before changing the aligner

- Compare the current order with descending absolute length difference, breaking ties by original position. Order lightweight indices, keep sequence data borrowed and restore by position. Include sorting, gathering and restoration in the outer timer.
- Compare four workers with four and ten with ten. Run both the isolated subset and complete mixed workload. Include the unmodified CPU-only pool and the existing sequential length-bypass scorer. If a scheduling change helps CPU work, give CPU-only controls the equivalent opportunity.
- If the timeline shows a long idle tail, test smaller work chunks or a shared queue as a separate change. Check whether a new queue adds contention. If workers stay busy and the batch is close to the scheduling reference, shift effort to exact scoring per pair.
- Exercise empty, singleton, all-bypass, no-bypass and interleaved batches, reversed inputs, tied sorting keys, IDs unrelated to positions, a second limit, the 287/288/289 boundaries and injected failures. Verify that reordering preserves error semantics.

### 1C. Investigate a faster exact scorer only if justified

Use a small independent affine dynamic-programming reference for exhaustive short cases, then compare against WFA2 on the real difficult subset. Start with one alternative exact implementation or one proven pruning rule. Match scoring, terminal gaps, memory limits and output semantics. Charge setup that recurs per pair.

For an anchor-assisted approach, a valid complete alignment through proposed anchors gives an **upper bound**. It cannot prove the optimum passes through those anchors. Prune only with a documented lower bound on remaining cost that accounts for an already-open gap. If proof is unavailable, score the intact pair exactly. The [earlier forced-gap diagnostic](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/maize-prescreen.md) overestimated 224 of 495 held-out proposals. Retain those counterexamples as tests.

**Deliverable and decision.** Provide a worker timeline, per-bin table, memory and tail results, and paired end-to-end timings. Keep a scheduling change only where the complete workload clears Priority 4. A faster isolated subset is useful diagnostic evidence. If scheduling contributes little, identify the specific cost regime for a scorer experiment.

## Priority 2 | Overlap CPU and GPU work where the split is balanced

**Question.** How much elapsed time can concurrency save when the CPU and GPU own exactly the same pairs as in the sequential control?

[WK28](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/WK28.md) used a static half-batch split. On 8,192 synthetic 2 kb pairs at 5% edits, concurrent execution took 15.695 ms versus 23.399 ms sequentially and 25.791 ms on the pool. The same strategy lost to the pool on both WK24 development lengths. The new length partition is a different experiment.

1. **Estimate the opportunity first.** For each sequential trial, let `T` be elapsed time, `C` initial CPU time and `G` Metal dispatch time. Model full overlap as `T − min(C, G)`, leaving recovery and restoration unchanged. This is a planning estimate. Concurrency may change the phase times through contention. In the four mixed pilots, the idealized comparison cleared 1.05× in 1/10, 0/10, 0/10 and 0/10 trials respectively. Use mixed maize as a regression check. Prioritize balanced cases and recompute after Priority 1.
2. **Separate placement from timing.** Keep WK28’s sequential and concurrent static split as controls. Add a matched pair of length-partitioned runs using the same CPU order, worker count, two-bit Metal limit of 288, input order and batch boundaries. Compare against inline and pooled WFA2 and matched Metal-first recovery. Report a static split and a length split separately.
3. **Reuse the existing scheduler.** Launch one scoped Metal submission alongside scheduled CPU work. Join both paths before reusing buffers or propagating failure. Recover only submitted misses on the same CPU pool after the join. Respect the existing admission limits and skip empty submissions. Restore exact results by original index.
4. **Measure what overlaps.** Record CPU and dispatch intervals, their intersection, the time from the first finish to the second, thread overhead, recovery, restoration, wall time and peak memory. Host interval overlap does not measure GPU kernel occupancy. Check `direct CPU + submitted = total` and `completed + recovered = submitted`.
5. **Stress the boundaries.** Include all-CPU, all-GPU, all-miss, partial batches, skewed splits and a failure on either side. Repeat the WK28 1%, 5% and 13% synthetic controls and WK24 groups. If changing the workload to create balance, label it synthetic.

**Deliverable and decision.** Report predicted vs. measured savings for each partition, including regressions and real GPU completions. Require the matched sequential comparison to isolate concurrency. Require wins over the strongest CPU controls before recommending a GPU route. Keep the simpler route for batches with little overlap potential.

## Priority 3 | Increase throughput for exact candidate ranking

**Question.** When the caller needs only the full-window minimum and all tied IDs, can we scale across independent query groups without changing those answers?

[WK26](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/WK26.md) already implements running and fixed bounds in [src/rank.rs](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/src/rank.rs). On 48 development groups, total median time was 28.096 ms for exhaustive inline WFA2, 14.892 ms for the exhaustive pool, 9.474 ms for a running bound, 7.330 ms for fixed-bound CPU and 29.927 ms for per-group Metal. These are pilot results for one group per call. The strongest existing CPU ranking baseline is the fixed-bound implementation.

### 3A. Parallelize independent queries first

- Reproduce [the frozen protocol](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/WK25-26-protocol.md). Start with the 48 [WK24](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/WK24.md) development queries, 276 candidate IDs and full 1 kb windows. Report groups of 4, 5, 6 and 8 separately, with one vote per query. These constructed groups do not estimate production frequencies.
- Compare serial groups with a fixed pool of independent groups. Keep a thread-confined ranker per worker, run the candidates of each group inline and restore original group order. Avoid nested pools. Give exhaustive, running and fixed-bound CPU approaches the same scheduling options.
- Test group batch sizes 1, 4, 16 and 48 on development. Hold candidate order and the initial seed fixed. Measure groups/s, batch wall time, per-group latency including queueing, p95, peak memory, skips, bounded attempts, misses and recoveries. Include validation and assembly of tied IDs.

### 3B. Test batched Metal only if per-group overhead is material

Seed each group with its first exact cost. Apply the same safe length exclusions as the fixed CPU route. Flatten the remaining attempts from several groups into a single bounded batch at inclusive `S = 64`. Use a unique temporary batch ID and retain the original group, candidate position and ID. Reconstruct and validate each group independently. Charge packing, submission, synchronization, recovery and restoration.

| Situation | Required action |
|---|---|
| Lower bound exceeds the incumbent | Skip that candidate. Equality stays eligible for a tie. |
| A seed or completion costs at most 64 | Every miss in that group costs more than 64 and can be dismissed. |
| Best remains above 64 and attempts missed | Recover every unresolved miss in that group. Any could win or tie. |
| Several candidates share the minimum | Return all their IDs in input order, including identical sequences under distinct IDs. |

Compare every group with exhaustive full-window WFA2. Cover singleton, all-tied, late winner, late tie at 65, scores 63/64/65, all-miss, repeated IDs across groups, mixed query rejection and a failed backend. Preserve [WK25’s short-window reversal](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/WK25.md) as a regression test. Short scores may suggest processing order only if their cost is included and no candidate is eliminated on that basis.

**Deliverable and decision.** Provide an exact ranking comparison by group size and worker count. Require zero minimum or ordered tie discrepancies. Compare batched Metal against optimized CPU ranking with equivalent shortcuts. A CPU-only win is actionable. Keep ranking and all-score claims separate.

## Priority 4 | Validate independently and close the evidence gaps

**Status:** The [WK29 procedure and preflight evidence](../WK29.md) are ready.
The [Phase 3 draft](../../../poc/wavekernel-phase-3.md) awaits three rested M5
controls and two evaluations. NVIDIA and AMD hardware is unavailable.

### Apple M5 and the Epic 3 decision

1. **Freeze the experiment.** Record the revision and local diff, release binary hash, host and memory, OS, Rust, WFA2, wgpu, adapter, power settings, worker budgets, input hashes, selected methods, workload weights, exclusions and memory budget. Keep instrumented diagnostics separate from uninstrumented decision runs.
2. **Protect the data split.** Tune on chromosomes 1–4. Use published chromosome 5–6 results for regression. Reserve WK24 chromosome 7–8 confirmation groups for the frozen [WK29 plan](https://github.com/maize-genetics/wavekernel/issues/39). Those groups answer a ranking question. A new long-gap policy needs fresh independent long-gap loci for confirmation. Keep synthetic distribution shifts separate.
3. **Check stability.** Follow [WK21](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/WK21.md) for Metal. Run three distinct controls and two independent evaluations with the same host, unchanged power configuration and one release binary for the series. Before each launch, leave the M5 awake and idle for at least five minutes. Set `WK_RESTED=1` only when that condition was met. Keep failed controls and explain any rerun.
4. **Time the whole operation.** Use two warmups and ten paired trials per method per round. Rotate order every two trials and reverse odd trials. Include feature extraction, ordering, copies, transfers, synchronization, retries, recovery and result assembly. Report cold setup separately. Keep outliers. With ten batch observations, nearest-rank p95 is the maximum.
5. **Decide per workload.** Require `control time / candidate time > 1.05` in at least eight of ten paired trials **in each round** for each required control. The reciprocal rule identifies a loss. Otherwise report inconclusive. Never pool rounds. Ineligible stability or missing hardware leaves the comparison untested. Any correctness error invalidates it.
6. **Preserve evidence.** Save raw trials, manifests, hashes and a headless replay that rejects missing trials, different inputs, unverified parity and unsupported GPU claims. Extend the [selective replay](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/tools/wk_selective.py) pattern with method-specific checks. Its existing command accepts selective-screen data only. The rested P5 regression remains pending.

### NVIDIA and AMD

Track [WK27](https://github.com/maize-genetics/wavekernel/issues/37) separately. On each physical Vulkan device, record vendor, driver, limits and supported bounds. Verify transport, inclusive score boundaries and exact recovery before timing. Calibrate CPU workers on that host. On NVIDIA, compare WFA-GPU or Accelign only after confirming equivalent affine penalties, terminal-gap behavior, exactness and result semantics. Record incompatible or unavailable configurations explicitly. Keep the M5 decision independent.

**Deliverable and decision.** Draft the per-workload decision in `docs/poc/wavekernel-phase-3.md` and reproduction notes in `docs/handoffs/epic-3/WK29.md` when the evidence is ready. Report supported devices, worst regressions, missing measurements and the smallest repeatable win. Preserve explicit backend choices.

## Commands for the desktop checkout

Run from the repository root. These commands use the existing checkout and saved evidence. They do not launch new hardware benchmarks.

```sh
set -e
for suite in adaptive reuse sparse selective rank
do
    python3 -B "tools/test_wk_$suite.py"
done
python3 -B tools/wk_rank.py
python3 -B tools/wk_adaptive.py --diagnostic docs/handoffs/evidence/WK28-pilot.jsonl.gz
```

With the [WK03 build prerequisites](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/WK03.md), use the following checks before and after a CPU change. Add focused tests for the new method.

```sh
cargo test --locked
cargo test --locked --test bench_report
cargo test --locked --release --features wfa2 --lib --test reference --example wk_rank
```

On a Metal Mac with the [locked external inputs](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/testdata/golden/maize-gaps/protocol.md), verify the data and release build before new timing runs.

```sh
python3 -B tools/check_maize_gaps.py --with-data
cargo build --locked --release --all-features
cargo test --locked --release --all-features --test parity -- --test-threads=1
```

For baseline runs use the existing [length-matched](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/length-bypass.md), [hybrid](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/WK28.md), [ranking](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/WK25.md) and [paired selective](https://github.com/maize-genetics/wavekernel/blob/4883f8beef0c076c12c871e8ef422ee28eae37d3/docs/handoffs/selective-screen.md) commands. Document the actual new CLI options as they are implemented. Keep large inputs under `data/` and fresh outputs under unique paths in `runs/`. If hardware or assemblies are unavailable, finish the CPU work and archive replays that can run, then list the exact remaining commands and prerequisites.

## What to return after each experiment

- Changed files, tests and commands, including anything still untested.
- A table with workload, method, worker count, median, p95, throughput, peak memory, parity errors and paired wins per round. Add bypass, GPU completion and recovery counts for scoring, or skip, recovery and tie counts for ranking.
- Raw evidence paths, reproduction steps and a decision for each workload. Label estimates, development pilots, regressions and independent confirmation separately.
- One specific next action based on the result. For the first experiment, state whether to pursue scheduling, exact per-pair scoring or neither.

## Appendix | Reproduce the CPU shares and overlap estimate

Run this Python snippet from the repository root after the archive checks above. It reads the original mixed development trials and ordered lengths. The modeled speedup assumes the entire shorter initial phase overlaps the longer one. It leaves all remaining work unchanged.

```sh
python3 -B - <<'PY'
import sys
from statistics import median

sys.path.insert(0, "tools")
from wk_controls import EVIDENCE, load
from wk_prescreen import metadata

_, sizes = metadata("development")
delta = [abs(q - c) for q, c in sizes["mixed"]]
assert len(delta) == 2048 and sum(d >= 288 for d in delta) == 118
reference = None
print("pilot  CPU%  dispatch%  recovery%  modeled_ratio  trials_above_1.05")
for name in ("length-matched", "index-reuse", "sparse-screen", "selective-screen"):
    records = load(EVIDENCE / f"{name}-dev.jsonl.gz")
    work, = [r for r in records if r["type"] == "workload"
             and r["work"].get("gaps") == {"cell": "mixed", "evaluation": False}]
    key = (work["checksum"], work["optimal_costs"])
    if reference is None:
        reference = key
    assert key == reference and len(key[1]) == len(delta)
    trials = [r for r in records if r["type"] == "trial"
              and r["checksum"] == key[0] and r["method"] == "length_bypass"]
    assert sorted(r["trial"] for r in trials) == list(range(10))
    shares, ratios = [], []
    for trial in trials:
        call, = trial["calls"]
        assert (call["cpu_assigned"], call["gpu_assigned"], call["recovered"]) == (118, 1930, 22)
        total = trial["elapsed_ns"]
        cpu = call["cpu_ns"]
        gpu = sum(s["dispatch_ns"] for s in call["stages"])
        shares.append([100 * t / total for t in (cpu, gpu, call["recovery_ns"])])
        ratios.append(total / (total - min(cpu, gpu)))
    print(name, *(f"{median(col):.2f}" for col in zip(*shares)),
          f"{median(ratios):.3f}", sum(x > 1.05 for x in ratios))

print("difference_bin  pairs  median_excess_cost  at_lower_bound")
for lo, hi in ((288, 999), (1000, 3999), (4000, 6000), (6001, 10000)):
    excess = [cost - d - 1 for cost, d in zip(reference[1], delta) if lo <= d <= hi]
    print(f"{lo}-{hi}", len(excess), median(excess), excess.count(0))
PY
```
