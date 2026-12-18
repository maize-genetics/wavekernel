# Epic 5 P3 · Excess-cost scoring beyond 14 kb

**Synthetic development result, 18 December 2026.** A 640-unit excess
limit followed by an intact WFA2 restart is the candidate to confirm.
It beat both intact WFA2 and exact preprocessing on these two batches.
Simply lifting the 14 kb ceiling for the uncapped 2,000 bp policy made
the mixed batch slower. **Keep the public policies unchanged.** This was
one non-rested development round on one background, not independent
confirmation or a result on maize.

Replay the [saved evidence](P3-excess.jsonl) from the repository root:

```sh
python3 -B tools/wk_long_excess.py replay docs/handoffs/epic-5/P3-excess.jsonl
```

Python 3.9+ and repository tools only. No native binary, external bases,
Metal, network or source checkout at the measured revision is needed.

## What the matched trials show

One inline worker, release Rust 1.96.1, WFA2 2.3.5, Apple M5 with 24 GiB,
macOS 26.6.2 arm64, AC power and low power mode off. Each panel ran in
its own process using the same binary. Entries are **median / p95 ms per
ordered batch** over ten trials; nearest-rank p95 is the maximum.

| Score-only arm | Selected, 3 pairs | Mixed, 8 pairs |
|---|---:|---:|
| Intact WFA2 | 117.112 / 122.599 | 270.890 / 288.034 |
| Existing 6,001 bp rule, ≤14 kb | 117.114 / 122.157 | 244.214 / 272.643 |
| Existing 2,000 bp rule, ≤14 kb | 117.146 / 119.946 | 244.199 / 251.592 |
| Exact reduction, WFA2 on residuals | 94.452 / 100.204 | 218.979 / 219.995 |
| Trim only, WFA2 on residuals | 93.885 / 94.146 | 241.456 / 243.162 |
| Long 6,001 bp rule, uncapped | 58.133 / 58.657 | 185.573 / 187.304 |
| Long 2,000 bp rule, uncapped | 35.522 / 44.301 | 299.046 / 305.694 |
| Long 2,000 bp rule, cap 640 | 7.300 / 10.677 | 146.296 / 146.701 |
| Trim then long 2,000 bp rule, cap 640 | 7.267 / 7.610 | 143.994 / 151.493 |

**Selected.** Three 100 kb inputs with a clean 5 kb deletion, a centered
7 kb deletion plus 93 substitutions, and two 3.5 kb deletions plus 93
substitutions. All three capped attempts completed without restarting.
Median paired control/candidate ratios were 16.07 against WFA2 and 12.86
against trim alone, the fastest control (109.81 and 86.54 ms saved).
The cap won 10/10 trials against each of the five controls at the strict
1.05 threshold. It scored 411 pairs/s, 79.6 million input bases/s.

**Mixed.** In order: clean 5 kb deletion, 1,000 substitutions, centered
noisy 7 kb deletion, opposing 5 kb events, split noisy 7 kb deletion,
identical, 5 kb deletion plus 950 substitutions, then a 14,000 / 7,999
pair with seven substitutions. Four capped completions, three bypasses,
one restart per batch (1/5 attempts, 1/8 inputs). The capped arm won
10/10 against each control, with median paired ratios 1.85 against WFA2
and 1.50 against full reduction (124.23 and 72.74 ms saved). Throughput
was 54.7 pairs/s, 9.56 million input bases/s. The uncapped 2,000 bp arm
lost 9/10 to WFA2 and 10/10 to full reduction. The narrower uncapped
6,001 bp arm avoided the noisy 5 kb pair, but also missed the clean one.

Trimming before the bounded pass beat the untrimmed candidate by more
than 5% in only 1/10 selected and 0/10 mixed trials. The small differences
in medians do not justify the extra step. The opposing event remained
the longest capped-arm task in the mixed diagnostics (~93 ms); its net
difference is zero. These proportions describe the chosen inputs, not
an estimate of what a caller will encounter.

## Why the result changes with noise

The [P3 worker](../../../src/cpu/excess/long.rs) uses the original lengths
only for admission: both ≤100,000 and `minimum ≤ d ≤ 10,000`, where `d`
is the absolute difference. A separate minimum of 2,000 admits the 5 kb
pilot; 6,001 does not. The two controls call the existing `CpuPolicy`
predicates. All arms use one common inline result loop. Neither a known
optimum nor a fixture label reaches the router.

The [scalar sweep](../../../src/cpu/excess.rs) indexes excess `e = C − d`
for exact global cost `C`. It checks signed offsets (including paid steps
past the rectangle), endpoints, guard indices, allocation sizes and the
cost conversion before allocation. Six i32 rows each have
`d + 2 floor(B/2) + 3` elements for excess budget `B`. The prefix
shortcut allocates no rows. A separate observer sums actual vector
capacities and counts visited cells. At `L` completed layers the expected
count is `L × (d + floor(B/2) + 1) + floor(L²/4)`. This excludes work
within match extensions. No counters or stage clocks in paired trials.

Forward diagnostic observations below are one instrumented call each,
not paired latency estimates. The uncapped arm ran before the bounded
arm. The 5 kb pilot pairs reproduced [P1](P1-cpu-baseline.md) IDs
35, 40 and 45 byte-for-byte by generator convention (trial 1).

- **Clean deletion, cost 5,001.** Uncapped: 2,400,072 row bytes and
  52,501 cells even at `e = 1`. Capped: 135,432 bytes and 5,321 cells.
  [Exact trimming](../../../src/bench/preprocess/reduce.rs) solved it
  directly in 0.030 ms without either sweep. Credit that result to trim.
- **Same deletion plus 950 substitutions, cost 5,951.** Uncapped:
  50,154,551 cells, 172.43 ms. The cap exhausted after 3,507,840 cells,
  wasting 16.25 ms before 34.37 ms of WFA2 recovery. Intact WFA2 alone
  took 33.60 ms. Even when trimming had reduced the pair to 99,773 /
  94,773, recovery used the original 100,000 / 95,000.
- **Opposing 5 kb events, cost 10,002.** Equal lengths bypassed excess;
  intact WFA2 took 92.99 ms. With 100 or 1,000 background substitutions
  the exact costs were 10,096 and 10,954, below the planted upper bounds.
- **Inclusive cap.** Verified centered 5 kb fixtures at excess 639, 640
  and 641 against WFA2. The first two completed; only 641 restarted
  (13.83 ms wasted + 30.22 ms recovery). Both orientations agreed.
- **Unrelated block.** A 7 kb deletion and 5 kb independent replacement
  block cost 10,079. The uncapped arm visited 167,099,639 cells. Its
  reverse call was the longest diagnostic task at 696.66 ms. Forward
  bounded work took 19.44 ms before 103.71 ms recovery.

At fixed `d = 6,001` with floor(0.1% of shorter length) substitutions,
uncapped row bytes rose from 336,096 at 14 kb to 2,400,096 at 100 kb.
Cells rose from 80,032 to 4,984,397; the measured excess also rose from
8 to 94. At 100,001 the long rule bypassed. The same-cost centered and
terminal 7 kb clean deletions illustrate a different effect: the terminal
case needed no rows because the shorter sequence was a complete prefix.

## Evidence and limits

The [launcher](../../../tools/wk_long_excess.py) regenerates 39 synthetic
conditions using seed 20261219, the first P1 background or its prefix
and the same SplitMix stream and replacement shuffle. The evidence header
lists shape, longer length, difference and substitutions in order; `2i`
and `2i+1` are the forward and swapped IDs. These are **39 conditions,
not 78 independent backgrounds**. Centered, terminal, split and opposing
events have 0, 0.1% and 1% noise. The sparse score matrix covers every
[requested boundary](wavekernel-100kb-handoff.md#p3), with additional
25 and 50 kb points. Unit tests cross all length and difference boundaries
both ways. No external loci were accessed, consumed or reserved.

Each diagnostic process took one condition in both orientations. Across
78 ordered inputs the capped arm had 42 completions, 24 bypasses and 12
restarts (12/54 attempts). With trim: 30 direct, 26 excess, 10 WFA2 and
12 restarts. Full reduction: 30 direct, 14 certified and 34 residual WFA2.
The trace includes per-pair stage times, residual and WFA2 input lengths,
score and route. Both timed panels reuse these inputs. Their counts above
come from these separate traces, not timing instrumentation.

Each timed process checked two warmups and ten trials per arm against a
separate `CpuScorer::new(1)` oracle. Rotate left every two timed trials,
reverse on odd trials. Measure `Batch::score_with` through ordered result
checks, including any preprocessing and recovery. Exclude input generation,
validation/construction, oracle, output comparisons and I/O. This is
score latency, not full pipeline latency. Aligner setup was 6.17 / 8.00 µs;
process peaks were 12.73 / 13.03 MiB (selected / mixed), including stdin,
oracle and shared aligner. No timeout, RSS failure or parity failure under
the 60 s per-process watchdog and 1 GiB post-exit RSS check. All 1,890 arm
results matched, including warmups and diagnostics. No paths were requested;
a caller needing one still pays for a separate [P2 BiWFA pass](P2-checked-paths.md).

Started clean on `main` at `20354891befbc0340d02eb8de973c0e0d8e7a84e`.
Compared with `c3a04c5`: retained the Epic 4 policies and P2 path code.
No changes to public routing, Cargo features, publication or Metal. The
worker is an ignored WFA2 library test; reduction helpers are crate-private.
The [P1 launcher](../../../tools/wk_long.py) shares host metadata, child
watchdog, RSS and sealed-record checks. The run header identifies the exact
binary, patch, lock, commands and host. The sandbox blocked `sysctl` during
preflight; the actual run had host access for `sysctl` and `pmset`.

```sh
export CMAKE="$PWD/target/wk03-tools/cmake/data/bin/cmake"  # omit if on PATH
out="runs/long100-excess-$(date +%Y%m%d-%H%M%S)"
python3 -B tools/wk_long_excess.py smoke --out "$out"
python3 -B tools/wk_long_excess.py replay "$out"
```

Raw replay: `python3 -B tools/wk_long_excess.py replay runs/long100-excess-20261218-01`.
Exported with `--save docs/handoffs/epic-5/P3-excess.jsonl`. Raw replay
additionally checks binary, patch, lock, logs and stdout. Compact replay
regenerates input hashes and verifies the schedule, ordered results,
route vectors, allocation, work counts, stage bounds, recovery and budgets.
It does not rerun WFA2. The vector pin, report details and
[damage tests](../../../tools/test_wk_long_excess.py) were finalized
after the run. The original binary and measurements remain unchanged.

Checks passed (default 67 passed / 2 ignored; WFA2 73 / 9 plus 3 doctests):

```sh
cargo test --locked
cargo test --locked --release --features wfa2 --lib --test reference --example wk_long --example cpu_path
cargo test --locked --features wfa2 --doc
cargo check --locked --all-features --all-targets
cargo clippy --locked --release --features wfa2 --lib --tests -- -D warnings
cargo fmt --all -- --check
git diff --check
python3 -B tools/test_wk_excess.py
python3 -B tools/test_wk_long.py
python3 -B tools/test_wk_paths.py
python3 -B tools/test_wk_long_excess.py
```

**Next decision.** Freeze the untrimmed capped candidate, new development-
independent backgrounds, mixed proportions and controls before confirmation.
Require two fresh, operator-confirmed rested rounds with ≥8/10 paired wins
against every applicable control in each. The `smoke` command is development
only. Neither qualifying rounds nor multi-worker scaling ran here. P4–P7
remain at [P1 status](P1-cpu-baseline.md#remaining-matrix-and-handoff).
