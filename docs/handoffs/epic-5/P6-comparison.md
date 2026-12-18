# Epic 5 P6 · Matched CPU comparison on development maize

**18 December 2026 · Keep intact WFA2.** Neither P3 nor P4 beat WFA2 by
more than 5% in any of the ten paired trials on either development panel.
P4 avoided one costly restart on the 100 kb panel but missed both on the
shorter panel. Do not advance either optimization as a general maize
speedup or spend the independent panel on this comparison yet.

Score only, one development round. **All 1,248 ordered scores matched**:
24 distinct loci × four arms × (two warmups + ten trials + one trace).
The two fresh oracle vectors also matched the pilot. Zero errors, timeouts
or RSS violations. No new loci.
The [development pilot](P6-maize.md) remains the source for checked paths
and cold single-pair latency. No evaluation inputs were drawn, frozen
or scored. No change to the scoring library's public policies.

Offline replay of [compact evidence](P6-comparison.jsonl), no bases or GPU:

```sh
python3 -B tools/wk_long_maize_compare.py replay docs/handoffs/epic-5/P6-comparison.jsonl
```

## Primary 100 kb development panel

3,135,963 input bases, 243.528 s process wall, 19.86 MiB peak RSS,
2,583 ns aligner setup. All four methods were within 1% of WFA2 by
median paired ratio. P4 was faster than WFA2 in all ten trials but
its best ratio was only 1.0205. This is inconclusive under the shared rule.

| Arm | Batch median / p95 ms | Pairs/s | Bases/s |
|---|---:|---:|---:|
| Plain WFA2 | 4,585.504 / 4,650.272 | 3.489 | 683,886 |
| P3 length | 4,584.748 / 4,624.706 | 3.490 | 683,999 |
| Exact reduction | 4,606.523 / 4,850.441 | 3.473 | 680,766 |
| P4 unmasked | 4,547.196 / 4,613.347 | 3.519 | 689,648 |

| Control / candidate | Median paired ratio | Median saved ms | Wins / losses |
|---|---:|---:|---:|
| Plain / length | 1.0036 | 16.318 | 0 / 0 |
| Plain / reduction | 0.9992 | −3.717 | 0 / 0 |
| Plain / unmasked | 1.0089 | 40.263 | 0 / 0 |
| Length / unmasked | 1.0053 | 24.378 | 0 / 0 |
| Reduction / unmasked | 1.0102 | 46.137 | 1 / 0 |

Fourteen of sixteen pairs bypassed both optimizations by length, including
Oh43 ID 6 and B97 IDs 9 and 10. Their WFA2 calls alone took 3.018 s in
the P4 diagnostic. Both eligible pairs were CML247. P4 spent 0.608 ms
building and scanning two indexes; neither decision was ambiguous:

- ID 11, difference 8,428 and excess 32,535: 1,013/2,799 sampled seeds
  chained (36.2%). P4 correctly skipped the cap and used intact WFA2
  (1,594.426 ms). P3 spent 22.889 ms on the failed sweep before restarting.
- ID 12, difference 7,794 and excess 204: 2,833/2,940 chained (96.4%).
  Both capped runs completed. Diagnostic sweep 6.599 ms for P3, 6.362 ms
  for P4, versus 41.698 ms in plain WFA2. The isolated saving is too small
  relative to the full batch to justify a routing change.

Reduction solved identical B97 ID 4 directly and used residual WFA2 on
the other 15. Neither panel produced a nontrivial certificate. Diagnostic
stage times are from separate instrumented passes, not additional trials.

## Matched work

Use the existing chr1–4 [manifest](P6-development/manifest.tsv) in ID order.
Run the eight 92,500 bp B73 pairs (IDs 16–23) first, then the primary 16
100,000 bp B73 pairs (IDs 0–15). Keep them separate. The four partners
above 100 kb (IDs 24–27) exceed the declared ceiling; their pilot results
stand separately. Do not select on score, length difference or event type
within either panel.

One release library-test binary, one fresh process per stratum, one inline
WFA2 worker. Reuse the [P4 worker](../../../src/cpu/excess/long/screen.rs)
and [P3 scoring arms](../../../src/cpu/excess/long.rs) without changing
routing, thresholds or the scoring objective:

- `plain`: intact WFA2, global affine cost, no heuristics.
- `length`: P3 `cap640` for 2,000–10,000 bp absolute length difference
  inclusive, both lengths ≤100,000. Restart on the original pair if the
  inclusive excess cap exhausts. Otherwise bypass to WFA2 outside the band.
- `reduction`: exact boundary trimming, direct or certified answer when
  possible, WFA2 on the residual otherwise.
- `unmasked`: P4 rebuilds an unmasked sparse 21-mer index for each eligible
  pair. Sampling rate 1/32, 4,096 seeds per side and 4,096 hits. With
  sufficient chain evidence, skip the capped search if chain length is
  below 87% of the smaller sampled count. Weak or over-budget evidence
  keeps the length route. A prediction never supplies a score.

One independent inline score vector per process, checked against the
[pilot scores](P6-maize.jsonl). Two checked warmups, ten paired trials,
one separate diagnostic pass per arm. Start with the order above, rotate
left every two measured trials, reverse odd trials. Timed calls include
screen construction, dispatch, exact scoring, restarts and ordered batch
return checks; exclude input preparation, setup, oracle, comparison to the
oracle, diagnostic clocks and serialization. Report medians and nearest-rank
p95 (maximum of ten) in ms per ordered batch. Paired ratios are control
time / candidate time; savings are control minus candidate. Count wins
strictly above 1.05 and losses strictly below 1/1.05. A qualifying claim
would require ≥8/10 wins against every required control **in each** of
two rested rounds. These development measurements do not qualify.

M5, 24 GiB, macOS 26.6.2 arm64, AC, low power mode off at launch, no
operator-confirmed rest. Rust 1.96.1, WFA2 2.3.5. Starting revision
`720dab364fbf09d5a6c39b9fcbb7895cd61f875b`. The pilot's 60 s budget was
for an isolated pair. Here each worker runs 53 full batch passes including
the oracle. The pilot's strict scores totaled about 4.8 s, so the
[driver](../../../tools/wk_long_maize_compare.py) declares a 600 s timeout
per comparison process before launch. Retain the 1 GiB peak RSS limit.
Other experiments keep their 60 s default.

## Shorter B73 diagnostic

1,488,877 input bases, 43.256 s process wall, 13.81 MiB peak RSS, 1,625 ns
aligner setup. Median / p95: plain 796.921 / 799.715 ms; length 816.112 /
821.385; reduction 790.876 / 947.796; unmasked 816.288 / 831.102.
Retain the slow reduction trial. The medians do not imply consistent wins.

| Control / candidate | Median paired ratio | Median saved ms | Wins / losses |
|---|---:|---:|---:|
| Plain / length | 0.9757 | −19.842 | 0 / 0 |
| Plain / reduction | 1.0067 | 5.327 | 0 / 1 |
| Plain / unmasked | 0.9749 | −20.539 | 0 / 0 |
| Length / unmasked | 0.9996 | −0.329 | 0 / 0 |
| Reduction / unmasked | 0.9696 | −24.817 | 1 / 1 |

Five bypasses, one capped completion and two exact restarts with either
length or unmasked. No ambiguous decisions. Reduction used residual WFA2
on all eight. In the separate trace, P4 spent 1.059 ms building and scanning
three indexes. The capped searches it failed to avoid cost 33.416 ms
before recovery. Trace clocks are diagnostic, not paired time savings.

- B97 ID 17: difference 4,173, excess 238. Chain 2,634/2,690, correct
  attempt. Returned the capped score.
- B97 ID 22: difference 5,628, excess 15,130. Chain 2,669/2,924 (91.3%)
  but a diagonal shift of 13,152. The pilot's longest gap also consumed
  13,152 founder bases. High retention coexisted with large internal gaps.
- Ki11 ID 23: difference 7,049, excess 811. Chain 2,804/2,923 (95.9%),
  shift 7,343. A second failed prediction even much closer to the cap.
  Both restarts used the intact pair; neither compromised correctness.

## Decision and replay

The narrower [P4 synthetic result](P4-confirmation.md) still stands.
Here the screen avoided only one of three failed capped searches, and
most strict-panel work was outside the band or still required WFA2.
Keep chr5–6 unused. If independent validation of the baseline is needed,
freeze a feasibility plan distinct from any optimization claim. At the
observed strict mix, simply scaling the four-arm 16-pair run to 64 pairs
would take about 974 s **per round** before challenges or rest. This is
a planning estimate, not a runtime bound; do not carry the 600 s worker
budget into a larger study without revisiting it.

The [driver](../../../tools/wk_long_maize_compare.py) checks the locked
development TSV and pins both worker payload hashes and the input shapes
(ID, two lengths, shorter trimmed length, original prefix match) before
launch. [P3](../../../tools/wk_long_excess.py) and
[P4](../../../tools/wk_long_screen.py) now also check recovery, residual
sizes, work and predictions from those dimensions without external bases.
The compact evidence retains all ordered result hashes, trials in ns,
diagnostics, patch, binary and dependency hashes and launch metadata.
After the checked run, a regression hash pins non-timing route vectors.
Replay also reports all six paired comparisons, throughput and separate
instrumented stage totals by founder. Those totals are not founder-specific
paired trials. Local replay additionally checks the launch files, raw
output and empty error logs. Raw and compact reports matched exactly.

```sh
# Existing raw run, then a new development launch with the pilot's local data
python3 -B tools/wk_long_maize_compare.py replay runs/p6-dev-compare-01
python3 -B tools/wk_long_panel.py check --with-data
out="runs/p6-dev-compare-$(date +%Y%m%d-%H%M%S)"
python3 -B tools/wk_long_maize_compare.py run --out "$out"
python3 -B tools/wk_long_maize_compare.py replay "$out"

# Verification, including resealed evidence corruption cases
python3 -B -m unittest discover -s tools -p 'test_wk_long*.py'
cargo test --locked
cargo test --locked --release --features wfa2 --lib --test reference
cargo fmt --check
git diff --check
```
