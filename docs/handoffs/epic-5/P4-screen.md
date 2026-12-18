# Epic 5 P4 · Sparse 21-mer screening at 100 kb

**Synthetic development pilot, 18 December 2026.** Screening saved about
12 ms on a seven-pair mix by avoiding one exhausted excess search. It
lost on the clean gap and did not beat plain WFA2 on the noisy gap alone.
On a repeated reference, most of the gain came from choosing the backend,
not from saving index builds. **Keep public defaults unchanged.** The
unmasked screen without persistence is the simplest candidate for a
fresh comparison. This is one non-rested round, not confirmation.

Replay the [compact evidence](P4-screen.jsonl) from the repository root:

```sh
python3 -B tools/wk_long_screen.py replay docs/handoffs/epic-5/P4-screen.jsonl
```

All **6,454 ordered arm results** including warmups and separate diagnostics
matched inline WFA2. There were **80 distinct synthetic pairs**, not 6,454
independent inputs. No external maize intervals, reserved loci, P3 confirmation
inputs, Metal, paths or minimum-only ranking were used.

## One-off scores and mixed work

Release Rust 1.96.1, WFA2 2.3.5, one inline worker, Apple M5, 24 GiB,
macOS 26.6.2 arm64, AC and low power mode off. Times are median / nearest-rank
p95 (maximum of ten) in ms through checked score return, including indexing,
backend selection and recovery. These screens rebuild for every eligible pair.

| Method | Clean 5 kb gap | Same gap + 950 substitutions | Seven-pair mix |
|---|---:|---:|---:|
| Intact WFA2 | 22.425 / 22.675 | 33.720 / 33.916 | 243.829 / 244.315 |
| P3 length-only `cap640` | 0.035 / 0.051 | 46.924 / 47.214 | 146.543 / 147.048 |
| Exact reduction + residual WFA2 | 0.022 / 0.030 | 34.010 / 34.248 | 218.862 / 219.450 |
| Unmasked 21-mer | 0.287 / 0.373 | 34.142 / 34.203 | 134.158 / 134.832 |
| Masked 21-mer | 0.284 / 0.336 | 34.018 / 34.145 | 134.072 / 134.368 |

- **Clean, cost 5,001.** Exact reduction solved it directly. Both screens
  lost 10/10 against reduction and length. The unmasked chain kept 3,019
  anchors from 3,182 query / 3,019 reference seeds, covered 46,644 query
  bases and showed a 5,000-base shift. This evidence bought no shortcut.
- **Noisy, cost 5,951.** Same shift but 2,432 anchors from 3,182 / 2,952
  seeds and 38,673 covered bases. Both screens skipped the doomed sweep
  (10/10 wins against length; 0/10 against plain WFA2 or reduction).
- **Mixed.** The seven 100 kb cases of the [P3 development mix](P3-long-excess.md),
  omitting its 14 kb tail: clean gap, 1,000 substitutions, centered noisy
  7 kb gap, opposing 5 kb gaps, split noisy 7 kb gap, identical, noisy
  5 kb gap. Ordered costs: 5,001, 1,000, 7,094, 10,002, 7,095, 0, 5,951.
  Both screens made three successful capped attempts, bypassed three
  equal-length pairs and predicted one exhaustion correctly. Zero restarts,
  ambiguous cases or wrong predictions. Each beat all three controls
  10/10 with no losses at the strict 5% threshold. Against length, median
  paired ratios were 1.092 / 1.094 and savings 12.33 / 12.55 ms
  (unmasked / masked). Unmasked throughput: 52.18 pairs/s, 10.26 million
  input bases/s. Separate traces: 1.35 ms of unmasked build + scan work
  versus 14.26 ms spent in the failed length-only sweep. The opposing
  gaps still took about 93 ms; the screen cannot save that work.

## One reference, 64 distinct queries

The candidate is a fixed 100,000-base reference. Each query is 97,500
bases. Repeat a four-query cycle with fresh positions: a 2,500-base gap
with 975, 98 or zero substitutions, then two 1,250-base gaps with 98
substitutions. No cost-based selection. These are cumulative medians in
ms at checked batch boundaries (1, then 3, 12 and 48 additional queries).
Each trial begins without an index. Cold includes the build, warm is
the median of `(T64 − T1) / 63` in ms/query. The first query is always
noisy; the cold–warm difference is **not** an estimate of build time.

| Method | 1 (cold) | 4 | 16 | 64 | 64 p95 | Warm |
|---|---:|---:|---:|---:|---:|---:|
| Intact WFA2 | 10.890 | 27.261 | 109.410 | 436.269 | 437.836 | 6.752 |
| P3 length-only | 18.319 | 20.624 | 83.577 | 332.608 | 333.476 | 4.989 |
| Exact reduction | 11.152 | 17.341 | 70.971 | 287.254 | 287.782 | 4.382 |
| Rebuild unmasked | 11.159 | 14.331 | 58.411 | 231.845 | 233.664 | 3.503 |
| Rebuild masked | 11.115 | 14.237 | 58.471 | 231.758 | 236.543 | 3.503 |
| Reuse unmasked | 11.142 | 13.990 | 57.223 | 227.007 | 241.426 | 3.427 |
| Reuse masked | 11.174 | 14.050 | 57.170 | 226.993 | 228.545 | 3.426 |

Each screen sent 16 pairs straight to WFA2 and completed the other 48
within the cap. No failed predictions, ambiguous cases or restarts.
Length alone restarted 16 times. Reduction solved 16 directly, certified
15 and sent 33 residuals to WFA2. Screens issued no certificates.

At 64, unmasked reuse beat the fastest unscreened control (reduction)
10/10, median paired ratio 1.265, saving 60.08 ms. Throughput: 281.9
pairs/s, 55.68 million input bases/s. Against rebuilding the same screen,
the ratio was only 1.021 (4.86 ms saved; 0 wins, 0 losses). Masked reuse
was similar, 1.021 and 4.70 ms saved. Neither cache justified a separate
performance claim. One unmasked reuse trial raised the 16- and 64-query p95.

**Break-even depends on the control.** The diagnostic unmasked build took
0.080 ms once versus 4.970 ms for 64 builds. At this mix's average
per-query saving before indexing, the estimate
`ceil(build / median((Tlength − Treuse + build) / 64))`
is one query for either screen. The first observed
prefix beating **all** unscreened controls by >5% in ≥8/10 trials was
four, not one. Rebuild also passed at four. No measured prefix showed
that much benefit from caching versus rebuilding. Do not extrapolate
to callers with few or no capped misses.

## What the screen can get wrong

The [test-only router](../../../src/cpu/excess/long/screen.rs) uses
[P3's confirmed length rule](P3-confirmation.md) as its unscreened
baseline: lengths ≤100,000 and difference 2,000–10,000 inclusive.
Outside the band, use intact WFA2 without indexing. Inside it, the
[sparse index](../../../src/bench/adaptive/prescreen/reuse/long.rs)
uses the existing forward 42-bit keys, content sampling at 1/32,
strictly increasing positional chain and supported diagonal jump.
An optional mask drops hits for keys repeated on either side, never
bases. Reuse requires identical candidate bytes and mask mode. No
query counts, chains or scores are cached.

With two supported triples, predict exhaustion if the chain retains
less than 87% of the smaller sampled count, roughly the survival of a
21-mer under 640 scattered changes in 95 kb. This is a heuristic, not
a bound. A predicted miss selects intact WFA2. Otherwise run exact
`cap640`, restarting intact WFA2 on exhaustion. No supported chain or
budget left means the same exact length-only fallback. No internal
anchors are forced, no flank scores added and no oracle, ID or label
is used in dispatch.

The diagnostic-only stress process checked nine pairs with all five arms:

- Tandem `ACGT` and poly-A exhausted the reference budget; poly-C
  produced no seeds. A shared 120-base A run exceeded the unmasked hit
  budget; masking discarded 10,000 hits. Four ambiguous cases unmasked,
  three masked. All completed through the length rule.
- Duplicated blocks with competing placements (300 discarded hits masked)
  and a gap crossing the midpoint both cost 5,001. Equal-length opposing
  gaps bypassed both screens and cost 10,002.
- Both screens predicted completion incorrectly on the inversion and
  clustered replacement. Despite 2,967 and 2,910 masked anchors the
  costs were 6,240 and 6,244 at difference 5,000. Each wasted about
  14.4 ms before about 36 ms of WFA2 recovery. Per screen: six excess
  completions, two restarts, one length bypass. Zero incorrect scores.
- A separate 10 kb cache regression initially expected a pure gap to
  trigger a capped attempt. A 120-base A run instead lowers masked
  retention below 87% because all copies count in the denominator.
  The test now checks this false skip and agreement with a fresh index.
  No threshold or k change was made.

## Reproduction and limits

Started clean on `main` at `5576ba0`, compared with `c3a04c5`. P3's
rested evidence replayed successfully. The [launcher](../../../tools/wk_long_screen.py)
uses the [P3 build and trace checks](../../../tools/wk_long_excess.py)
and P1 watchdog. Each workload ran in a fresh process with the same
release binary. Development seed 20261219 for P3 cases, 20265218 for
the repeated reference, 20265318 + query index for its edits and
20265219 for random stress inputs. The two singles recur in mixed.

Two checked warmups then ten paired trials, rotating left every two
trials and reversing odd trials. Order starts as listed in each table.
Separate final instrumented pass; stress has only that pass. Time
includes reference equality checks, indexing, routing, alignment and
ordered `Batch::score_with` return checks. Excludes generation, pair
and batch construction, oracle, cross-checks, output formatting, final
cache teardown and I/O. Aligner setup in µs (clean/noisy/mixed/stress/reuse):
12.13 / 1.33 / 1.13 / 2.21 / 2.21. Replay prints all paired ratios,
savings, win/loss counts, throughput and route counts.

One retained index, at most 4,096 sampled positions per side and 4,096
chain hits. Stop at the first excess; never allocate the Cartesian product.
Observed index payload estimates were 180,320 / 184,416 bytes excluding
hash controls, allocator overhead and temporary query/chain buffers.
Process peak RSS including inputs, oracle and diagnostics: 5.81 / 6.03 /
8.52 / 8.64 / 18.70 MiB, respectively. No 60 s child timeout or 1 GiB
post-exit RSS violation. Reuse was the longest process at 26.12 s.

```sh
export CMAKE="$PWD/target/wk03-tools/cmake/data/bin/cmake"  # if needed
out="runs/long100-screen-$(date +%Y%m%d-%H%M%S)"
python3 -B tools/wk_long_screen.py smoke --out "$out"
python3 -B tools/wk_long_screen.py replay "$out"
```

Local run: `runs/long100-screen-20261218-01`. Raw and compact replay
agreed. `sysctl` was blocked in the sandbox; the actual launch had
host access for machine and power metadata. The evidence header pins
the command, source patch, revision, binary and dependency lock. Raw
replay additionally checks those files, stdout and empty error logs.
Offline replay regenerates the input digests and checks timings, schedule,
ordered score digests, deterministic diagnostic vectors, recovery and
budgets. It does not execute WFA2. Vector pins, replay checks and
[damage tests](../../../tools/test_wk_long_screen.py) were finalized
after measurement; the measured worker and timings remain archived.

Final checks passed: 67 default Rust tests (2 ignored), 75 release
WFA2 tests (10 ignored), 48 long-run Python tests including 15 for
P4, 9 path tests, all-target checks, Clippy and formatting.

```sh
cargo test --locked
cargo test --locked --release --features wfa2 --lib --test reference --example wk_long
cargo check --locked --all-features --all-targets
cargo clippy --locked --release --features wfa2 --lib --tests -- -D warnings
cargo fmt --all -- --check
git diff --check
python3 -B -m unittest discover -s tools -p 'test_wk_long*.py'
python3 -B tools/test_wk_paths.py
```

**Next decision:** freeze the unmasked rebuild candidate and independent
synthetic backgrounds before two operator-rested rounds. Include a mix
with fewer misses and report the clean-gap cost separately. Neither
independent confirmation nor performance on maize has been established.
