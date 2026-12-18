# Epic 4 P2 · Matched tiled Metal scaling

Development only, 18 December 2026. The [P1 CPU recommendation](P1-cpu-cutoff.md)
and all public defaults stand. No new loci, confirmation panels, automatic
dispatch, public backend or whole-batch timing in this experiment.

**Metal won on 99 distinct targets, but 64 jobs is not a general
crossover.** At 64, the original enriched panel won and a subset drawn
from both panels was inconclusive. On the representative 35 targets
from mixed maize, Metal lost again. Keep tiled Metal test-only.

## M5 observations · unrested A / B

[All 58 round rows](../evidence/epic4-p2-dev.tsv) include counts, p95,
throughput, paired savings, wins/losses, dispatches, modeled work,
allocation and RSS. Speedups below are medians of paired wall ratios.

- **Original 35:** CPU 25.53 / 26.83 ms, Metal 29.03 / 29.06 ms.
  Ratios 0.860× / 0.918×, eight losses each. The 1 and 8 prefixes
  also lost. **Original enriched 64:** CPU 31.29 / 31.85 ms, Metal
  23.68 / 23.69 ms, 1.322× / 1.329×, ten wins each.
- **Distinct pooled targets:** losses through 35, then 1.021× / 1.162×
  at 64 (3 / 9 wins), then 1.374× / 1.378× at 99 (10 / 10 wins,
  paired savings 12.04 / 12.48 ms). These 35 / 64 / 99 subsets had
  10 / 19 / 29 longer queries, median `d` 8,893 / 8,888.5 / 8,711,
  median excess 34 / 35 / 36 and the same maximum 616. The pooled 64
  had 17,375 tiles in the longest job vs 13,962 for the enriched 64.
  The 99-job result does not depend on repeats, but includes all 64
  enriched jobs. No adjacent pooled sizes both passed.
- **Fixed composition:** both repeated blocks lost at 16, were
  inconclusive at 32 and won at every doubling from 64 through 1,024.
  At 1,024 the mixed block reached 2.202× / 2.202× and enriched
  1.943× / 1.923×. These are constructed inputs, not 1,024 loci.
- **One difficult replacement:** longest job rose from 10,596 to 17,375
  tiles. At 32 Metal rose from 18.35 / 18.38 to 27.66 / 27.52 ms.
  At 64 it rose from 25.00 / 22.90 to 30.22 / 30.24 ms, yet still won
  1.303× / 1.339×. At 128 the change was smaller and opposite in sign
  across rounds; both versions won. A slow group can matter more at low
  counts, but this swap also increased total work and CPU time. It does
  not isolate GPU scheduling or explain the original gap by itself.

All 1,392 calls (232 warmups) matched WFA2, 235,680 ordered results.
No real pair missed. The cap check recovered all four expected positions
per Metal call, including across dispatches (96 retries total); median
recovery alone was 7.94 / 7.87 ms. Cold Metal setup 40.97 / 13.48 ms,
CPU pool 0.339 / 0.081 ms. Peak process RSS 76,709,888 / 76,857,344
bytes; macOS separately reported peak memory footprint 204,669,576 /
183,009,904 bytes. AC, low power off; memory free 73→72% / 72→73%.

**One candidate for independent confirmation:** distinct enriched
6,001–10,000 bp targets at 64 and 128. The latter has only constructed
evidence. First locate 128 new eligible disjoint loci, freeze nested
length/orientation-matched subsets without oracle filtering, and lock
their checksums, binary and comparison order. If unavailable, leave
untested. Require [three rested WK21 controls](../epic-3/WK21.md#protocol-for-decision-runs)
stable both initially and after ≥60 seconds of checked load, then fresh
rested A and B with parity and ≥8/10 wins at **both sizes** in each.
Each process needs five awake idle minutes and operator attestation.
No such confirmation was attempted. Even a pass would support enriched
targets only. Do not advance to whole-batch maize without a representative
target win; its comparator is the confirmed 2,000 bp CPU policy.

## What changed from the pilot

Replaying [the old pilot](../epic-3/03-m5/P4-tiled-metal.md) from `runs/p4-m5-20261217-230855`
recovered 26.69 / 25.76 ms CPU vs 29.77 / 29.73 Metal for the 35 mixed
targets, and 32.75 / 31.80 vs 25.19 / 25.20 for 64 enriched. Both had
median excess 36. Maximum excess was 616 vs 358; total modeled tiles
99,871 vs 141,598, longest job 17,375 vs 13,962. A larger set with
less work in its longest group is not a controlled test of batch size.

The old 64-job entry point, WGSL and replay remain separate. The new
[test-only planner](../../../src/gpu/excess/chunks.rs) uses the **granted**
device limits. The M5 granted 256 lanes, 16,384 workgroup bytes, 65,535
groups per dimension, 128 MiB storage binding and 256 MiB buffer. The
pipeline needs 2,112 workgroup bytes and four storage bindings. At the
inclusive **excess** cap 640, seven guarded i32 rows of pitch 10,643
cost 298,004 bytes/job. Only 450 fit the binding, regardless of buffer
size. Cap at 256 or fewer by dividing each bound by its worst-case
stride before multiplication. Even independently padded two-bit inputs
at two 14,000-base lengths fit, as do signed base offsets, u32 scratch
indices, 20-byte descriptors and 12-byte results and readbacks.

Validate the whole batch before submission: `6001 ≤ |n−m| ≤ 10000`,
longer length ≤14,000. One slot with sequential readbacks retains the
largest count and packed payload independently. Scratch peaks at
76,289,024 bytes (72.76 MiB) for 256, 512 and 1,024 jobs in one, two
and four dispatches. Replay checks actual retained buffer sizes. Logical
scratch traffic per call is initialization plus 24 bytes per active cell,
not a measurement of physical memory traffic. Tiles count attempted
layers through `min(excess, 640)` with the shader's short-input bound;
they are not GPU timings. Prefix shortcuts are excluded by assertion.

Each chunk must return one dispatch and one checked record per position.
Only status 3, cost zero, matching ID and `min(n,m)+1 > 640` allow a
retry. After validating all chunks, rescore intact misses on the same
uncapped CPU pool, verify IDs and cost bounds including actual exhaustion,
and fill original slots. No partial results on failure.

## Matched design

The [protocol generator and replay](../../../tools/p2_replay.py) use only
locked development inputs and archived WFA2 costs. `plan.json` maps every
runtime ID to a source index: mixed 0–34, enriched 35–98, synthetic 99–104.
No RNG. The [runner](../../../src/gpu/excess/scaling.rs) verifies both TSV
checksums and scores each source once per launch with inline WFA2. Every
ordered ID and cost, warmups included, is checked against that vector
after remapping IDs. Excess is for constructing diagnostics and verifying
misses only; neither scorer receives it.

- Original IDs/order: mixed prefixes 1, 8 and 35, then enriched 64.
- Distinct: 99 real targets, checked unique even under swapping. Nested
  prefixes at 1, 8, 16, 32, 35, 64 and 99 greedily minimize squared count
  deviations from pool proportions for orientation, 1 kb difference bins,
  100 bp shorter-length bins and excess bins cut at 10, 40, 100, 200, 350.
  Source order breaks ties. Overlapping subsets are not independent.
- Constructed mixed and enriched: repeat separate 16-job blocks, doubling
  from 16 to 1,024, with new positional IDs. Take excess quantile midpoints
  in source order, replacing mixed ID 1712 by 1341 for the tail probe.
  At 32, 64 and 128 change just the first copy of 1341 to 1449. Both
  queries are 3,906 bases; `d` changes 6,567 → 6,603 and excess 61 → 616.
- Constructed cap check: insert AC vs GT repeats in both orientations
  among copies of mixed ID 348. At `d` 6,142–6,144, inline WFA2 must
  verify excess 639, 640 and 641. Only positions 1, 255, 256 and 258
  (zero based) should miss in 259 jobs. Recovery is included in wall
  time and also reported separately. This case cannot justify dispatch.

Two unrested release processes, ten reusable CPU workers, two checked
warmups and ten paired trials per arm. Rotate every two repeats and
reverse odd repeats. Time CPU or the entire Metal call through ordered
results, including all packing, waiting, readback and retries. No outlier
removal. Report median, nearest-rank p95 (maximum), pairs/s, median
paired CPU/Metal ratio and paired savings. A development win needs
ratio >1.05 on ≥8/10 trials in **both** processes; loss uses <1/1.05.
Everything else is inconclusive. Cold initialization and process peak
RSS are separate. Check live RSS between cases and peak at launch exit
against 1 GiB. The development command never qualifies as confirmation.

## Reproduction

Run from the checkout root. Use a **new** ignored directory for each
M5 development run; AC, low power off, both locked development TSVs and
[WK03 build prerequisites](../epic-1/WK03.md) required. Raw logs, timing records,
telemetry, binary, patch, ordered source map and plan stay in `runs/`.

```sh
python3 -B tools/test_p2.py
cargo test --locked --release --all-features --lib gpu::excess::chunks
python3 -B tools/p2.py dev "runs/epic4-p2-dev-$(date +%Y%m%d-%H%M%S)"
```

Offline replay of this archive (Python 3, no device, builds or raw bases):

```sh
python3 -B tools/p2.py replay runs/epic4-p2-dev-20261218
python3 -B tools/p2.py tsv runs/epic4-p2-dev-20261218
```

Base `d48e59b95321125fd84390c3af5fae4634e85f31`, Apple M5 24 GiB
Mac17,3 build 25G83, Rust 1.96.1, wgpu 31.0.1, WFA2 2.3.5. SHA-256:

- Plan `43cccf4160cca3edefa5cc3e00709d06954a8ee7c4b8841a5e5698a0968bd534`
- Source patch `bb387858393ebd74d48cc340ea45e69364a1453ef0afe7900719001c1c0c12da`
- Binary `057885a54ad4c5d54514cf557829184983cfc2ce12571c4bad9906923664d1b2`

Checks: [handoff appendix](00-brief.md#appendix--commands-available-at-the-reviewed-revision)
1–4 passed, including both local base checks, scalar tile parity and real
Metal edges. The serialized all-feature release suite passed 108 tests.
Also ran `python3 -B tools/test_p1.py`, `python3 -B tools/test_p2.py`,
`cargo fmt --all -- --check`, `cargo check --locked --all-features --all-targets`
and `cargo clippy --locked --release --all-features --lib --tests -- -D warnings`.
The original pilot also passed `cargo test --locked --release --all-features
--lib gpu::excess::pilot::tiled_pilot -- --exact --ignored`. No additional
appendix 5 archives were needed. Offline replay reproduced both the saved
report and all 58 TSV rows byte for byte.

Epic 4 status: P1 independently confirmed; P2 implemented and tested on
development data, independent confirmation untested; P3–P5 untouched.
