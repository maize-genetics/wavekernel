# WaveKernel | M5 validation and the next alignment experiments

**Desktop handoff · December 17, 2026 · [WaveKernel main at e48dd2d](https://github.com/maize-genetics/wavekernel/tree/e48dd2d6119ae535e2006e1ab636e7575342180f) · [Epic 3](https://github.com/maize-genetics/wavekernel/issues/29)**

## Assignment

Work in the current checkout of [maize-genetics/wavekernel](https://github.com/maize-genetics/wavekernel) on the **M5 MacBook Air**. Use the local CPU, WFA2, Rust, Rayon and the existing wgpu/Metal backend. Keep [WK27](https://github.com/maize-genetics/wavekernel/issues/37) open as untested. NVIDIA, AMD, Vulkan and CUDA work can wait until hardware is available. This round requires no other machine.

Read the repository instructions, inspect the current branch, local changes and existing run directories, then reconcile this plan with any work since the snapshot. Preserve local changes and archived trials. Use the priority numbers below for this handoff only. Leave issue creation, pushes and external publication to the maintainer.

**First deliverable.** Establish whether [WK29](https://github.com/maize-genetics/wavekernel/issues/39) has already been run locally. If it has, replay the complete series and draft the decision. Otherwise prepare or resume one valid series. Once the frozen work is secured, make the first code experiment a comparison of the existing CPU scorer with one additional length range, 4,000–6,000 bp.

| Order | Question | Decision this work should support |
|---|---|---|
| P1. Confirm the existing results | Do the CPU and Metal results repeat on the M5? | Finish the Phase 3 report or document precisely what remains untested. |
| P2. Extend CPU scoring | Does the new algorithm help on smaller length differences? | Keep the current range or advance one simple expansion. |
| P3. Combine CPU and Metal | Can the current shader help once the CPU is faster? | Identify any workload where concurrency beats the strongest CPU route. |
| P4. Test excess-cost scoring on Metal | Can a tiled implementation handle long gaps efficiently? | Stop at a feasibility result or advance one exact, bounded prototype. |

P3 uses existing GPU code and can answer a performance question before investing in a new shader. P4 is a separate research experiment. Keep each change independently reviewable.

## What we know so far

The [CPU development pilot](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/docs/handoffs/excess-wavefront.md) changed the scorer for just 35 of 2,048 mixed maize pairs. Ten-worker CPU time fell from 321.21 to 77.90 ms, with a 4.15× median paired speedup. The [published chromosome 5–6 regression](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/docs/handoffs/WK29.md) went from 377.53 to 118.20 ms, a 3.15× median paired speedup. Adding sequential Metal bypass took 132.96 ms in that regression. These were unrested pilots. The new independent maize panel passed untimed correctness checks.

The current policy uses the excess-cost scorer when the absolute length difference `d` is 6,001–10,000 bp and neither sequence exceeds 14,000 bp. Other pairs use WFA2. The next baseline to beat is **that whole CPU policy**, including the ordinary pairs.

## P1 | Complete the frozen M5 confirmation

Use the [five-block protocol](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/docs/handoffs/WK29-freeze.md), [run instructions](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/docs/handoffs/WK29.md#run-the-frozen-series) and [launcher](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/tools/wk29_series.py). The five blocks run inside each evaluation. The complete series consists of three controls and two evaluations.

### Establish the state before editing

| Local evidence | Action |
|---|---|
| Five completed launches with a plan, receipts, logs and raw trials | Replay first. Retain any existing report. Verify stability, errors and decisions before scheduling more runs. |
| Prepared or partly completed series | Inspect the plan and receipt order. Resume only if the checkout revision, source patch, protocol, executable, host and power settings still match. Use the next missing launch. |
| A stale plan or failed launch | Preserve the original directory. Record the reason and whether final groups were opened. Use a fresh directory for a valid replacement. A previously inspected holdout cannot serve as fresh evidence for a retuned policy. |
| No prepared series | Follow the preflight below. Keep WK24 final ranking groups closed until the launcher admits the first evaluation. |

The repository mentions a battery-powered plan prepared at `37f468b`. The reviewed commit is `e48dd2d`. The launcher checks Git HEAD and the patch as well as the executable. A plan from the earlier revision cannot be resumed at the newer checkout by reusing its binary.

### Run conditions on the MacBook Air

- For a **new** series, use AC power for consistency if practical. Keep the power source and settings fixed throughout. A valid existing battery series can continue on battery. Record the host configuration instead of assuming it matches the original 24 GiB pilot.
- Use a clear, hard surface and comparable room conditions. Avoid competing builds, indexing, backups and other GPU work. Keep the machine awake and idle for at least five minutes before **each** launch, including the first. Budget a minimum of 25 idle minutes plus runtime. The three controls also include sustained GPU work.
- Let [WK21](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/docs/handoffs/WK21.md) record power, thermal and memory-pressure observations. A missing warning does not establish a temperature. Retain timing outliers. A change in speed after sustained work alone cannot identify its cause.
- Do not edit, commit, rebuild or run other experiments in the measured checkout during the series. Never set a blanket `WK_RESTED=1`. Run each launch separately after its idle interval. If the desktop agent cannot verify that condition, leave the precise next command ready for the operator.

### Report each result separately

| Evaluation block | Primary comparison and interpretation |
|---|---|
| Exact ranking | 24 reserved chromosome 7–8 groups, 138 candidates, full 1 kb windows. Compare fixed-bound CPU with inline and exhaustive controls, and batched Metal with per-query Metal and every CPU schedule. Verify the minimum and all tied IDs in order. |
| Synthetic overlap | 8,192 pairs × 2 kb at 1%, 5% and 13% edits, plus the insertion shift. Static 5% is primary. Require both processors to do work and actual GPU completions. |
| Independent long gaps | 2,048 fresh mixed loci and 64 enriched loci on chromosomes 5–6. Score all pairs. Ten-worker excess CPU is primary. Keep the enriched panel separate. |
| Published long gaps | Reproduce the existing mixed regression. Keep its timing separate from independent evidence. |
| Selective screening | Evaluate the nine published cells with the original screening criteria. Offline labels and precomputed decisions remain ineligible. |

Use the launcher’s required comparisons. Each method gets two warmups and ten paired trials per round. Require **control time / candidate time > 1.05 in at least 8 of 10 trials in each round**, separately for each required comparator. The reciprocal defines a loss. Require zero discrepancies, valid stability controls and peak process RSS at or below 1 GiB. Preserve the distinction between a loss, an inconclusive comparison and an untested one.

**Deliverable.** Update the local [Phase 3 draft](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/docs/poc/wavekernel-phase-3.md) and WK29 notes with both rounds, setup costs, p95, throughput, memory, real GPU completions, worst repeatable regression and smallest repeatable win. If the controls fail, leave confirmation closed and document the failure. Keep the frozen policy intact even if a development experiment looks faster.

## P2 | Find the CPU crossover for smaller gaps

**Start with the seven 4–6 kb pairs.** They accounted for 36.3% of summed initial CPU task time in the development trace after the largest-gap optimization. The 35 optimized pairs accounted for 30.1%. These percentages measure worker time within one phase. They do not predict a proportional saving in batch wall time.

For the shorter sequence of length `m` and longer of length `n`, define `d = n − m`. The scorer uses excess `e = optimal cost − d`. A single pure gap has excess 1. Use the following [development data](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/docs/handoffs/evidence/length-matched-dev.jsonl.gz) to choose tests. These are reference scores and counts, not timing measurements.

| Absolute difference | Mixed pairs | Median excess | Maximum excess | Excess ≥ 200 |
|---|---:|---:|---:|---:|
| 6,001–10,000 bp | 35 | 36 | 616 | 4 |
| 4,000–6,000 bp | 7 | 230 | 806 | 4 |
| 2,000–3,999 bp | 11 | 41 | 480 | 2 |
| 1,000–1,999 bp | 16 | 59 | 682 | 2 |
| 288–999 bp | 49 | 84 | 1,055 | 13 |

The separate 64-pair 4–6 kb development panel has median excess 78.5 and eight cases at or above 200. Testing only that panel could make the extension look more favorable than it is on the seven mixed jobs. Report both.

### P2A. Test one additional interval

1. Read [the scorer](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/src/cpu/excess.rs), [work-order benchmark](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/src/bench/adaptive/schedule/work_order.rs) and [replay](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/tools/wk_work_order.py). The frozen runner expects 35 targets. Preserve its entry point, count checks and output schema. Add a separate experimental policy and comparison.
2. Compare ordinary WFA2, the existing 6,001–10,000 rule and a proposed 4,000–10,000 rule. Keep the 14,000 bp length ceiling, input order, WFA2 recovery and one reusable pool. The proposed rule should change exactly seven assignments on mixed development, from 35 to 42. Derive eligibility from lengths every time.
3. At four and ten workers, time the complete 2,048-pair call, the seven changed pairs, and the separate 64-pair development stratum. Treat the latter two as diagnostics. Include routing, scratch allocation, teardown and ordered restoration. Use separate traces to attribute slow jobs and worker idle time.
4. Report the run-to-run distribution for each changed job, absolute milliseconds saved, batch p95 and the slowest regression. Use the current excess policy as the primary control. Report WFA2 comparisons separately so the existing improvement cannot conceal a slower extension.

### P2B. Map the crossover and protect the slow tail

- If P2A helps, lower the cutoff one step at a time to 2,000 and then 1,000 bp. Compare each step with the preceding policy. If P2A regresses, benchmark the smaller bins in isolation before assuming a single cutoff will work. Leave 288–999 bp as a control initially.
- Use chromosome 1–4 development data, both orientations and deterministic synthetic cases that vary length, gap location, substitutions, repeats and additional gaps. Group results by measured excess only after scoring. Never route using a saved optimal score, a locus ID or the previous trial’s timing.
- If large excess causes outliers, compare an **inclusive excess cap** with the uncapped scorer. For example, try 64, 128 and 256 on development. If an attempt exhausts the cap, restart exact WFA2 on the intact pair. Count both attempts and include the wasted work. A cap of 128 on excess means a total-cost threshold of `d + 128`.
- Test both sides of every proposed cutoff, lengths 14,000 and 14,001, empty strings, pure and terminal gaps, divergent flanks, repeated bases, swapped orientation and cap − 1, cap, cap + 1. Compare exhaustive short cases with the independent affine reference and real windows with WFA2.

**Decision.** Advance the simplest policy that improves complete mixed batches against the current excess CPU control without correctness failures. A development win justifies a new independent test. Keep WK29’s original holdouts out of tuning. If no extension qualifies, retain the existing range and report why.

## P3 | Combine the fast CPU scorer with existing Metal alignment

**Question.** Does a faster CPU phase leave enough time for the GPU to do useful work in parallel? The [previous overlap pilot](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/docs/handoffs/overlap.md) used ordinary WFA2. The excess-cost hybrid pilot ran CPU and Metal sequentially. This comparison changes one factor at a time.

| Configuration | Initial CPU work | Metal work | Purpose |
|---|---|---|---|
| Optimized CPU only | Entire batch, using the selected CPU policy | None | Primary baseline |
| Sequential hybrid | Direct CPU pairs | Remaining eligible pairs after the CPU finishes | Cost of partitioning work |
| Concurrent hybrid | Identical direct CPU pairs | Identical eligible pairs in parallel | Incremental value of overlap |

Reuse [the adaptive scheduler](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/src/bench/adaptive/schedule.rs). Start with the frozen CPU rule, then repeat separately for a promising P2 policy. Use the same worker budget and ordering for every matched comparison. Retain ordinary WFA2, Metal-first and the existing static split as context.

1. Partition by the proven length rule at inclusive total score 288. Run the specialized CPU scorer only on eligible direct jobs. Use one existing two-bit Metal submission for the remaining pairs. Join both paths before recovery, even on failure. Recover genuine misses with the same WFA2 pool.
2. On the original mixed development batch, expect 118 direct jobs, 1,930 submitted, 1,908 Metal completions and 22 recoveries. These counts should remain unchanged by CPU scorer choice. Validate original positions, raw statuses and every ordered score.
3. Estimate idealized time from each sequential trial as `wall − min(initial CPU, dispatch)`. Then measure actual overlap, time between finishes, exposed thread overhead, recovery, memory and wall time. CPU and GPU phase times can change while both are busy. Use observed paired times for decisions.
4. Include no-CPU, no-GPU, partial and all-miss batches. Retest the static 8,192 × 2 kb development control at 1%, 5% and 13% edits. Keep synthetic gains separate from mixed maize results.

**Decision.** Require the concurrent method to beat both its matched sequential version and the strongest CPU-only route, with actual GPU completions. If it only beats the sequential hybrid, keep CPU-only guidance for that workload. Retain the static 5% result as a separate hypothesis.

## P4 | Determine whether excess-cost alignment is practical on Metal

**Question.** Can a small number of very wide alignments use the M5 GPU efficiently? The original 35 targets are the realistic first batch. A kernel that works only on thousands of long-gap pairs addresses a different workload.

### P4A. Prove the parallel formulation and size the buffers

Read the [CPU recurrence and proof](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/docs/handoffs/excess-wavefront.md#why-this-is-exact), [existing shader](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/src/gpu/score.wgsl) and [pipeline setup](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/src/gpu/score.rs). The CPU algorithm uses the diagonal `k = j − i` after orientation. The current shader uses a different coordinate convention. Write down the conversion and test both input directions.

- Insertion extension stays on the same excess layer. For the CPU convention, `I[e,k] = max(I[e,k−1], M[e−1,k−1])`. Test a tiled prefix maximum over the previous match row, carrying the maximum into the next tile. Verify a host implementation against the scalar layer states before writing WGSL. Keep unreachable states distinct from offset zero.
- Deletion reads older layers at the next diagonal. The CPU’s increasing sweep makes in-place overwrite safe there. A parallel implementation needs separate source and destination storage or a proven synchronization scheme. Keep gap states separate and preserve the CPU endpoint proof.
- The [archived M5 check](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/docs/handoffs/evidence/WK29-check.jsonl.gz) granted 16,384 bytes of workgroup storage, a 128 MiB storage binding and a 256 MiB buffer. Query current granted limits. At a 14,000 bp longer sequence, six full CPU-style rows can need up to 336,096 bytes per job. A direct copy of the rows will not fit in workgroup storage. Budget tile storage, global scratch, guards, staging and readback separately.
- Test one workgroup per pair first, with the group looping over diagonal tiles. Keep barriers uniform for partial tiles and finished lanes. Model the number of sequential tile steps, scratch traffic and synchronization before adding more complexity.

### P4B. Build the smallest informative prototype

Start with an opt-in, score-only kernel for the existing 6,001–10,000 bp range. Use a separate excess limit and a distinct internal result for cap exhaustion. Run an exact CPU recovery for every unresolved pair. Never report an estimated score, conflate excess with the existing total-cost bound or convert a device error into a capacity miss.

Use batch sizes 1, 8, 35 and 64 where input sets permit. Report real groups and constructed scaling tests separately. Check tile boundaries, terminal gaps, exact-cap completions, over-cap jobs, inactive lanes, invalid limits and empty submissions. Compare all results with WFA2 and the CPU excess scorer.

**Decision.** First compare total time for the targeted jobs against the best CPU scorer, including packing, dispatch, synchronization, readback and recovery. Only then test the full mixed batch. If the GPU cannot cover its overhead, archive the result and stop. If it wins only on larger constructed batches, document the smallest useful batch and its memory cost.

## Common requirements for new experiments

- Preserve the GPU-free default, explicit backend choice, input validation, IDs, order, and error behavior. Preserve global affine costs including terminal gaps. A match costs 0, a substitution 1 and a gap of length `k` costs `1 + k`. Exact ranking must return the minimum and every tied ID in order.
- Keep development and confirmation distinct. Use development data to choose a policy, then freeze thresholds, comparison methods, input hashes and workload weights before fresh evaluation. Do not reuse WK29 outcomes to tune and confirm the same change.
- Compare matched resources on the same M5. Use two warmups, ten paired trials with rotating and reversed order, and two independent rounds for decisions. Apply the P1 win rule and WK21 controls for Metal claims. Include every outlier. With ten batch times, nearest-rank p95 is the maximum. Separate traced runs and cold setup from primary wall times.
- Report revision, patch, binary and input hashes, host, power, worker count, limits, peak process RSS, median, p95, throughput, per-round wins and losses, work counts and parity. Keep large inputs under `data/` and new raw runs under unique paths in `runs/`. Preserve a replay test that rejects incomplete data and changed inputs.
- Return changed files, exact commands, evidence locations and a keep, revise, stop or untested recommendation per workload. Document any proposed new CLI mode only after implementing it. Keep ranking separate from every-score performance.

**Optional follow-up.** If the independent CPU gain holds, prepare a short prior-art review of affine alignment with unequal sequence lengths, diagonal cost reweighting and exact wavefront methods. Compare the recurrence, scoring assumptions, correctness argument and observed performance with prior work before making a novelty claim.

## Appendix A | M5 operator commands

Run from the repository root. The following commands use existing interfaces at the linked revision. Check for newer local instructions first. Do not launch competing work during the rested series.

### Replay existing evidence without a GPU

```sh
python3 -B tools/test_wk29.py
python3 -B tools/test_wk_excess.py
python3 -B tools/wk_excess.py --diagnostic docs/handoffs/evidence/WK29-excess-pilot.jsonl.gz
python3 -B tools/wk29.py --check docs/handoffs/evidence/WK29-check.jsonl.gz
```

### Prepare only when a new series is needed

Check the [build prerequisites](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/docs/handoffs/WK03.md), [published panel](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/testdata/golden/maize-gaps/protocol.md) and [independent panel](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/testdata/golden/wk29-gaps/PROTOCOL.md). Use the existing local sequence files if verified. The preflight uses development ranking and synthetic controls. It does not establish a performance decision.

```sh
out="runs/wk29-m5-$(date +%Y%m%d-%H%M%S)"
(
  set -eC
  mkdir -p runs
  export WK_BENCH_HOST=m5-local
  python3 -B tools/check_maize_gaps.py --with-data
  python3 -B tools/wk29_panel.py check --with-data
  python3 -B -m unittest discover -s tools -p 'test_wk*.py'
  WK29_REGENERATE=1 python3 -B tools/test_wk29_overlap.py
  cargo test --locked
  cargo test --locked --release --features wfa2 --lib --test reference --example wk_rank
  cargo test --locked --release --features wfa2 --lib wk29_gap_oracles -- --ignored --nocapture
  cargo build --locked --release --all-features
  cargo test --locked --release --all-features --lib --bin wavekernel --test parity -- --test-threads=1
  target_dir="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')"
  exe="$target_dir/release/wavekernel"
  WK_RESTED=0 /usr/bin/time -l "$exe" bench --wk29-check --parity-verified \
    > "$out-check.jsonl" 2> "$out-check.log"
  python3 -B tools/wk29_series.py prepare "$out" --host "$WK_BENCH_HOST" \
    --exe "$exe" --check "$out-check.jsonl"
)
printf 'Series path %s\n' "$out"
```

### Launch one process after each rest

Keep `out` set to the prepared directory. On resuming a terminal, set it to the existing path. Verify the plan before launching. Run the following line once with the next name in order, starting with `control-a`, then `control-b`, `control-c`, `eval-a`, and `eval-b`. Never loop the command. The launcher checks elapsed time. The operator attests that the Mac was awake and idle.

```sh
WK_RESTED=1 python3 -B tools/wk29_series.py launch "$out" control-a
```

### Replay the completed series

This writes a fresh report alongside the run directory. Keep the plan, source patch, five receipts, trials and logs. Inspect `stable_power`, `stable_controls`, `decisions`, `screening` and `extrema`. Follow the [archiving instructions](https://github.com/maize-genetics/wavekernel/blob/e48dd2d6119ae535e2006e1ab636e7575342180f/docs/handoffs/WK29.md#individual-launches) to preserve checksums.

```sh
(
  set -eC
  report="$out-replay-$(date +%Y%m%d-%H%M%S).json"
  python3 -B tools/wk29_series.py replay "$out" > "$report"
  shasum -a 256 "$report"
)
```

## Appendix B | Reproduce the development table

The snippet reads existing labels for analysis only. It also counts the subset that would complete under each proposed excess cap. Only a timed, exact implementation can establish whether a cap helps.

```sh
python3 -B - <<'PY'
import sys
from statistics import median
sys.path.insert(0, "tools")
from wk_controls import EVIDENCE, load
from wk_prescreen import metadata

_, sizes = metadata("development")
rows = load(EVIDENCE / "length-matched-dev.jsonl.gz")
print("cell low high count median_e max_e ge200 le64 le128 le256")
for cell in ("mixed", "gap_4000_6000"):
    record, = [r for r in rows if r["type"] == "workload"
               and r["work"]["gaps"] == {"cell": cell, "evaluation": False}]
    costs = record["optimal_costs"]
    assert len(costs) == len(sizes[cell])
    for lo, hi in ((6001, 10000), (4000, 6000), (2000, 3999), (1000, 1999), (288, 999)):
        e = [score - abs(a-b) for (a,b), score in zip(sizes[cell], costs)
             if lo <= abs(a-b) <= hi and max(a,b) <= 14000]
        if e:
            print(cell, lo, hi, len(e), median(e), max(e), sum(x >= 200 for x in e),
                  *(sum(x <= cap for x in e) for cap in (64, 128, 256)))
PY
```
