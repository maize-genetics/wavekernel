# P3B · Bounded Metal ranking across queries

**Keep fixed-bound CPU ranking as the control.** Batching removed most of
the wait for repeated Metal calls. It did not beat the best CPU schedule
at any query batch size. Keep the GPU path opt-in. This is a development
result for minimum-only ranking, not all-score alignment.

## M5 pilot · 17 December 2026

The standalone dispatch probe took 14.549 ms split vs 0.310 ms flat.
The probe in the ranking launch took 13.319 vs 0.300 ms; median host wait
was 12.571 vs 0.266 ms. Both passed 10/10. These probes omit seeding
and result assembly; they are not ranking times.

Median **end-to-end pass over all 48 queries**, per-query Metal →
batched Metal; ratios are medians of paired ratios. The fastest same-run
CPU schedule beat batched Metal by >5% in all ten trials at every size.

- **1**: 17.996 → 20.810 ms. The arms do the same work here; variation
  is not a batching effect. Inline CPU took 6.751 ms.
- **4**: 17.786 → 8.796 ms (1.95×), 12 GPU calls. Four-worker CPU
  took 3.908 ms.
- **16**: 23.623 → 8.207 ms (2.76×), three GPU calls. Ten-worker CPU
  took 2.032 ms.
- **48**: 21.440 → 7.506 ms (2.60×), one GPU call. Batched Metal reached
  6,395 groups/s, p95 9.843 ms; ten-worker CPU reached 30,402 groups/s,
  median 1.581 ms, p95 1.714 ms. Against inline CPU (7.540 ms), batched
  Metal had zero wins and two losses outside the noise band.

At 4, 16 and 48, batched Metal won 10/10 against per-query Metal.
There were zero minimum or ordered tie errors in 9,600 timed answers
and 1,920 warmup answers. Every pass had 36 tied queries, eight length
skips, 220 attempts, 158 completions, 62 misses and no recoveries. All
raw statuses matched. Synthetic tests independently exercise recovery,
including an all-miss group with a late tie at 65 sharing a submission
with groups that dismiss their misses.

Apple M5, 24 GiB, macOS 26.6.2, Rust 1.96.1, WFA2 2.3.5, wgpu 31.0.1.
Battery power, low power mode off, unrested. Shared peak RSS 29,655,040
bytes. Cold GPU plus inline ranker 26.870 ms. Local standalone probe:
`runs/p3b-dispatch-b51fc3a-20261217/`. Ranking launch including its own
probe: `runs/p3b-b51fc3a-dev-20261217/` contains `report/`, `host.json`,
`source.patch`, `time.log`, `raw.jsonl` and `SHA256SUMS`. Release binary
SHA-256 `32e375de8a715bd55e237fafc9e2eeddb078b1466273ab27cd59b148b187e1d3`;
raw `be78efd5ed267404d543443090166038ec157afe99f5052a1d1edfae343a66aa`.

**Next:** time just the 48 exact first-candidate seeds inline and on the
P3A pool before considering parallel seeding. The dispatch probe cannot
attribute the remaining time to seeding. No independent confirmation
or WK21 stability claim.

## Protocol

Development only, `b51fc3a` plus local [P3A](P3A-rank-groups.md) and P3B
changes. One unrested Apple M5 pilot, no automatic routing. Same locked
48 full-window WK24 queries, 276 candidates, one vote per query, no
exclusions. Preserve group, seed and candidate order. No evaluation or
confirmation access. Two warmups, ten paired trials, rotate every two
trials and reverse odd trials, retain all outliers. Peak process RSS
budget 1 GiB. Use two-bit 64-lane Metal, one pair per workgroup, S=64.

1. **Dispatch probe.** Prepare identical ordered attempts once using
   exhaustive WFA2's first cost per group and strict length exclusions.
   Compare 48 synchronous calls with one call. Profile only the host from
   packing through validated readback. Waiting includes device work; this
   measures the effect of submission granularity, not pure launch overhead
   or device occupancy. Proceed only if split / flat >1.05 in ≥8/10 pairs.
   `--metal-dispatch` stops here; `--metal-groups` repeats the gate in
   the same process as the end-to-end comparison.
2. **Ranking.** For query batches 1/4/16/48 compare fixed-bound WFA2
   inline and at four and ten workers with two matched Metal arms, one
   query per submission versus one submission per batch. Both use the
   same `Ranker::metal_groups` code with one inline WFA2 worker. Include
   validation, exact seeding, length checks, grouping, packing, transfers,
   synchronization, recovery and restoring original tied string IDs. No
   phase instrumentation, oracle access or serialization inside these
   timers. Report cold setup separately.
3. **Verification.** Recompute the full oracle inline, then check every
   minimum and ordered tie list, including warmups. Raw Metal results
   must match the expected bounded costs (`null` means over limit).
   Replay checks the WK24 oracle and reconstructs each attempt, submission
   boundary, work count and outcome. Device errors abort. No CPU rescue
   of invalid results. The raw diagnostic vector is **not** all scores.

`dispatch.tsv` reports host phases. `timing.tsv` reports per-pass work
and medians over 48 queries, nearest-rank p95, groups/s, individual call
walls, shared launch RSS and paired comparisons. `fanout.tsv` uses
synchronous return latency: every query in a batch waits for that call.
Compare within batch size, with both per-query Metal and every CPU control.
Wins require control / candidate >1.05; losses use the reciprocal.
Require two independent rested rounds with ≥8/10 wins each and eligible
[WK21](../WK21.md) stability controls before a performance recommendation.

## Reproduce

On a Metal M5 with [WK03 prerequisites](../../epic-1/WK03.md), from the root. Use
a fresh run directory. The final two commands replay without hardware.

```sh
set -e
python3 -B tools/test_wk_rank_metal.py
cargo test --locked --release --all-features --lib --test reference --example wk_rank
cargo test --locked --release --all-features --test parity -- --test-threads=1
cargo build --locked --release --all-features --example wk_rank
exe="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/examples/wk_rank"
run=runs/new-p3b-dev
python3 -B tools/wk_rank_metal.py "$run" --launch "$exe"
(cd "$run" && shasum -a 256 -c SHA256SUMS)
python3 -B tools/wk_rank_metal.py "$run" --out "$run/report"
```
