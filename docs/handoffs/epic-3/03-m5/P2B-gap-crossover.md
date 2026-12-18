# M5 P2B · CPU crossover and capped restarts

**Advance 2,000–10,000 bp uncapped, with both lengths ≤14,000 bp, for
fresh independent testing.** On the full mixed development batch it beat
both the 4,000 bp control and the frozen 6,001 bp rule at four and ten
workers in both rounds. The next extension to 1,000 bp was inconclusive.
No cap qualified. Keep WK29 and the public scorer unchanged. This is
unrested development evidence; neither swapped inputs nor prior WK29
holdouts constitute independent validation.

## Results · 17 December 2026

Round A / B below. Times are median (p95) ms; ratios and absolute savings
are medians of the paired measurements, not ratios or differences of medians.

- **Ten workers:** 4,000 bp 58.75 (77.95) / 64.35 (67.08) → 2,000 bp
  51.16 (54.19) / 54.44 (58.31), 40,035 / 37,620 pairs/s. Won 9/10
  and 8/10, no losses. Saved 7.78 / 8.87 ms, 1.149× / 1.163×.
- **Four workers:** 4,000 bp 91.73 (93.99) / 99.54 (100.75) → 2,000 bp
  73.13 (83.62) / 80.71 (84.07), 28,006 / 25,376 pairs/s. Won 9/10
  and 10/10, no losses. Saved 15.12 / 18.71 ms, 1.204× / 1.231×.
- **Against frozen 6,001 bp:** the 2,000 bp rule won 10/10 with no losses
  in every comparison. Ten workers 71.92 (75.15) / 77.23 (80.48) before,
  1.423× / 1.431× paired speedup. Four workers 107.32 (111.42) /
  115.15 (122.40) before, 1.466× / 1.420×.
- **Stop at 2,000 bp:** 1,000 bp reached 47.87 (52.38) / 50.90 (62.46)
  at ten, but won only 6/10 in each round vs 2,000 (1 / 2 losses).
  Four workers 73.90 (79.14) / 77.27 (106.96), 2 / 5 wins and
  2 / 1 losses. The smaller median at ten is not a repeatable win.
- **Diagnostics:** swapped mixed also qualified 2,000 vs 4,000 (9 / 9
  wins at ten, 10 / 8 at four), not 1,000 vs 2,000. On synthetic alone
  1,000 beat 2,000 (9 / 8 wins at ten, 10 / 10 at four); all caps lost
  10/10 in every synthetic comparison against uncapped 1,000. Keep these
  as checks, not workload weights.

### Slow jobs and recovery

The four uncapped thresholds route 35, 42, 53 and 69 mixed jobs to excess
scoring respectively. The selected policy leaves 1,995 on WFA2. Its
ten-worker trace reduced median summed work from 489.27 to 408.43 worker-ms
vs 4,000, though terminal idle share rose from 20.76% to 24.85%. At four
workers work fell from 363.54 to 314.65 worker-ms and terminal idle share
fell from 10.58% to 7.20%.

The worst median regression among the 11 added jobs at 2,000 was ID 1724
(`d=2525`, excess 480), costing an extra 0.74 ms at ten and 0.87 ms at
four. Adding the next 16 at 1,000 exposed ID 707 (`d=1452`, excess 682):
extra 7.91 ms at ten and 6.23 ms at four, worst individual extra 12.35 ms.
At ten, cap 64 reduced this job's median from 13.54 to 6.04 ms, but
increased median summed work on the two 2,000–3,999 jobs with excess >256
from 16.81 to 19.11 worker-ms vs uncapped 1,000.

Each capped arm attempted 69 excess alignments. Caps 64 / 128 / 256
required 13 / 7 / 4 restarts, hence 1,992 / 1,986 / 1,983 total WFA2
calls including 1,979 ordinary jobs. At ten their median paired ratios
vs uncapped 1,000 were respectively 0.936 / 0.896, 0.956 / 0.929 and
0.976 / 0.950. Cap 64 lost at four (8 / 9 losses); all other cap
comparisons vs uncapped 1,000 were inconclusive on mixed. Do not advance
these caps. Capping older intervals or only the 2,000 bp rule was not tested.

## Comparison

Follow [P2A](P2A-gap-range.md) with seven CPU policies. Only the complete
2,048-job chr1–4 mixed batch counts for decisions. Compare 4,000 vs
6,001 bp again, then 2,000 vs 4,000, then 1,000 vs 2,000. All upper
limits stay at 10,000 bp difference and 14,000 bp per sequence. The
288–999 bp interval stays on WFA2. The replay also compares each
candidate directly with the frozen 6,001 bp baseline.

Test excess caps 64, 128 and 256 against the uncapped 1,000 bp policy.
Caps affect only the added 1,000–3,999 bp jobs so they cannot discard
P2A's larger-gap gains. A cap `C` accepts **through** total cost `d+C`.
The [wavefront band proof](../02-exact-alignment/P1C-excess-wavefront.md#why-this-is-exact) applies
with `min(C, m + [d>0])`: every deletion consumes at least two excess
units, so no path finishing within budget needs a wider band. Failure
to reach the endpoint restarts exact WFA2 on the original intact pair on
the same worker. Include all scratch, counters, failed work and recovery
through ordered assembly in elapsed time. No labels enter routing.

Each process uses one pool per worker count, input order, two warmups
and ten trials per arm with paired rotation and reversal. Count ratios
strictly above 1.05 for wins and below its reciprocal for losses;
require ≥8/10 in **each** untraced round. Keep outliers; p95 is the max.
Use a third process for task distributions, grouping by excess only after
checking every ordered cost against fresh inline WFA2. Swapping every
query/candidate and testing nine deterministic synthetic cases in both
orientations are separate diagnostics. Synthetic cases vary lengths,
gap placement, repeated sequence, substitutions and additional gaps.

## Local evidence

Zero parity discrepancies over 1,260 timed calls and 252 warmups, including
the separate trace. The bounded scorer also matched the independent affine
reference on 16,129 short ordered pairs for caps from zero through exact
excess plus one. Tests cover both sides of the cutoffs, 14,000 / 14,001 bp,
empty strings and cap − 1 / cap / cap + 1 in both orientations.

`runs/p2b-m5-20261217-225203/` · Apple M5, 24 GiB, macOS 26.6.2,
AC, low power off. Rust 1.96.1, WFA2 2.3.5, release without GPU.
Admission 8,192 pairs / 40 Mi bases. Peak RSS A / B / trace 79,839,232 /
65,912,832 / 70,533,120 bytes, all under 1 GiB. Base
`0fa388b7d2425927bca9b2fb1e61ede381c3db2a`. SHA-256:

- Patch `2e6dd599936f01340d5b66b444695831c98f13b289ed9b9cc74be806bb55340e`
- Binary `6c1923d36fc330fc9bf0f731eae580b759b935298e9bc8dd6d4b99a07e4fd4f3`
- Mixed `e5cd1eb22b18176049d627def9e442d7ddcee5bcdd980481d7437fbcc522cf18`
- Swapped `4e4ac6fdb0d0eecf5ef855b6e23326748a788f2027177319915a9abe04e38c37`
- Synthetic `71a172cdae8aec0cef964777c2e375861804d87482398b7c3509ae75263cb29d`
- Report `30cd761d44cfec7ab492b9e6be9bf9426caa086f88941019c4cf29b0aa744e30`

```sh
out=runs/p2b-m5-20261217-225203
python3 -B tools/wk_gap_crossover.py "$out" | cmp - "$out/report.json"
```

## Reproduce

Use the [P2A prerequisites](P2A-gap-range.md#reproduce) and the mixed
development TSV. From the repository root:

```sh
set -eC
cargo test --locked --release --features wfa2 --lib cpu::
python3 -B tools/test_wk_gap_crossover.py
out="runs/p2b-m5-$(date +%Y%m%d-%H%M%S)"
python3 -B tools/run_gap_range.py --p2b "$out"
python3 -B tools/wk_gap_crossover.py "$out" > "$out/report.json"
```

The launcher uses the release `wk_gap_range --p2b` example, appending
`--trace` only in the third process. `report.json` includes every paired
comparison, cold setup, peak RSS, checksums, power settings, timing
distributions, throughput, attempts, restarts and trace summaries.
