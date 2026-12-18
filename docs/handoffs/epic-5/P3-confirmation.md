# Epic 5 P3 · Rested CPU confirmation

**Confirmed on both synthetic panels, 18 December 2026.** The untrimmed
`cap640` candidate from [development](P3-long-excess.md) won **10/10**
paired trials against each of five controls on each panel in each rested
round, with zero losses or ties at the 5% threshold. All 1,600 ordered
results matched inline WFA2, including warmups and post-timing traces.
These are repeats on eight fresh inputs, not 1,600 independent pairs.

Replay the [checked evidence](P3-confirmation.jsonl) with Python 3.9+:

```sh
python3 -B tools/wk_long_confirm.py replay docs/handoffs/epic-5/P3-confirmation.jsonl
```

## Results

Batch latency in ms, median / nearest-rank p95 (maximum of ten).
One inline worker, Apple M5, 24 GiB, macOS 26.6.2, Rust 1.96.1 release,
WFA2 2.3.5. Both launches used the same [frozen inputs and binary](P3-confirmation-plan.json).

| Arm | Selected A | Selected B | Mixed A | Mixed B |
|---|---:|---:|---:|---:|
| WFA2 | 116.80 / 117.09 | 116.76 / 119.20 | 270.65 / 291.19 | 270.13 / 270.64 |
| Existing 6,001 | 116.84 / 117.04 | 116.83 / 117.14 | 245.06 / 248.57 | 244.77 / 245.08 |
| Existing 2,000 | 116.87 / 117.25 | 116.88 / 117.19 | 245.01 / 247.21 | 244.54 / 245.97 |
| Exact reduction | 93.95 / 94.16 | 93.94 / 94.43 | 219.61 / 236.23 | 219.14 / 219.88 |
| Trim only | 93.48 / 93.63 | 93.47 / 94.11 | 243.40 / 317.08 | 242.90 / 243.30 |
| Cap 640 | 6.25 / 6.45 | 6.28 / 6.45 | 147.57 / 170.71 | 147.73 / 148.02 |

- **Selected, three pairs.** Median paired WFA2/candidate ratios were
  18.67× / 18.67× (A / B), saving 110.54 / 110.54 ms. Against the fastest
  control, trim only: 14.95× / 14.90×, saving 87.13 / 87.19 ms. Candidate
  throughput was 480.4 / 477.4 pairs/s or 93.03 / 92.45 million input
  bases/s. All three completed within the cap.
- **Mixed, eight pairs.** Against WFA2: 1.83× / 1.83×, saving 122.91 /
  122.45 ms. Against the fastest control, exact reduction: 1.49× / 1.48×,
  saving 71.99 / 71.56 ms. Candidate throughput was 54.21 / 54.15 pairs/s
  or 9.47 / 9.46 million input bases/s. Four completed within the cap,
  three bypassed and one restarted on the original input per batch
  (1/5 attempts, 1/8 inputs). Ordered costs: 5,001, 1,000, 7,094,
  10,002, 7,095, 0, 5,951, 6,009.
- **Remaining costs.** The separate traces show that the noisy 5 kb
  deletion spent 13.77 / 13.85 ms on the exhausted sweep before 34.12 /
  34.18 ms of WFA2 recovery. Equal-length opposing gaps bypassed excess
  and were the longest task at 91.59 / 91.94 ms. A batch win does not
  imply a win on each pair.
- **Resources.** Selected aligner setup took 6.25 / 8.46 µs; mixed setup
  took 1.96 / 9.13 µs. Peak process RSS was 11.94 MiB in both rounds,
  including both panels, oracle and traces. No budget or validation
  failures. Replay reports all control throughputs, paired medians,
  milliseconds saved and win/loss counts.

**Decision:** Carry `cap640` forward as the exact score-only comparison
for long synthetic workloads. Keep public defaults and 14 kb policies
unchanged. The two rounds confirm this mix and these inputs on one M5;
they do not establish performance on maize, other worker counts, a
different mix of high-excess cases or path generation. No external
inputs, reserved loci, Metal or paths were used. Treat these eight
backgrounds as consumed for future policy selection.

## Frozen comparison

- Use the [same Rust worker](../../../src/cpu/excess/long.rs) and the
  [development generator](../../../tools/wk_long_excess.py). The rehearsal
  uses only seed 20261219. Confirmation assigns one fresh background per
  mixed input, seeds 20312219–20312226 in order. Both rounds reuse these
  eight inputs; the three selected inputs are a subset, not extra samples.
- Mixed case order: clean 5 kb deletion, 1,000 substitutions, centered
  7 kb deletion + 93 substitutions, opposing 5 kb gaps, split 7 kb deletion
  + 93 substitutions, identical, 5 kb deletion + 950 substitutions, then
  14,000 / 7,999 with seven substitutions. The first seven have longer
  length 100,000. Selected: the first, third and fifth mixed inputs.
  The plan's panel indices refer to the case list; IDs are twice the
  index. The manifest includes ordered IDs, lengths and both sequence
  hashes. No selection by observed costs.
- One inline worker. Candidate admits original length differences
  2,000–10,000 inclusive, both lengths ≤100,000, searches through excess
  640 inclusive, and restarts intact WFA2 only on exhaustion. Controls:
  WFA2, both existing 14 kb policies, exact reduction plus residual WFA2,
  trim alone plus residual WFA2. Score ordered batches through the return
  checks, excluding generation, construction, the independent inline WFA2
  oracle, result comparisons and file I/O.
- Each round runs selected then mixed in one fresh process. Each panel
  has two checked warmups and ten paired trials per arm. Predeclared
  order is the five controls above then candidate; reverse odd trials
  and rotate left every two measured trials before reversing. Run a
  separate candidate trace on the mixed panel only after timing both.
  Budget: 60 s per process and 1 GiB peak RSS checked on exit.
- For each panel separately, require `control / candidate > 1.05` on
  ≥8/10 matched trials against **each** control **in each round**.
  Reciprocal losses use `< 1/1.05`. Report incomplete evidence as
  unconfirmed. Do not treat repeated timing trials as independent inputs.

## Run record and operator sequence

Operator-confirmed rest before both launches. Kernel awake intervals
were 331.31 s from freeze to A and 324.13 s from A's end to B. AC and
low power off were verified before and after each round. Local and compact
replay agreed, including the separately saved plan. Plan SHA-256 over
the JSON without its trailing newline:
`e1f63d0e096f20b4ffc9203dd84c86f761619581cee27bf7da4afee21b716779`.
The commands below record the completed runs. Use the replay command
above to check them; existing outputs cannot be overwritten.

From the repository root. Start at `878fe3b2ed0ac2cc0cf5084b9766a8d64ea8bb25`
plus the captured source patch. Do not rebuild, commit or change the
experiment between freeze and B. Keep the M5 on AC, low power mode off,
awake and otherwise idle. Each launch needs a separate operator
attestation after at least five awake idle minutes since the last build,
test, rehearsal or launch. The [launcher](../../../tools/wk_long_confirm.py)
checks both elapsed wall time and kernel awake uptime; neither can certify
idle time. Never set `WK_RESTED` globally. A started round is not retried.

The first rehearsal (`runs/long100-confirm-20261218-01`) was superseded
before either launch. Python 3.9 on this Mac reports `monotonic_ns()`
relative to each process, so that clock cannot verify rest across A/B.
Use `CLOCK_UPTIME_RAW` across processes, with a parent/child regression
test. Both rehearsals use only development inputs.

```sh
export CMAKE="$PWD/target/wk03-tools/cmake/data/bin/cmake"  # if needed
out=runs/long100-confirm-20261218-02
python3 -B tools/wk_long_confirm.py freeze "$out" --save docs/handoffs/epic-5/P3-confirmation-plan.json
```

Resume the same frozen directory. Run each line separately, with the
required rest **before each launch**:

```sh
WK_RESTED=1 python3 -B tools/wk_long_confirm.py launch runs/long100-confirm-20261218-02 a
WK_RESTED=1 python3 -B tools/wk_long_confirm.py launch runs/long100-confirm-20261218-02 b
```

After B, replay the local logs and export a new compact evidence file:

```sh
python3 -B tools/wk_long_confirm.py replay runs/long100-confirm-20261218-02 --save docs/handoffs/epic-5/P3-confirmation.jsonl
python3 -B tools/wk_long_confirm.py replay docs/handoffs/epic-5/P3-confirmation.jsonl
```

Pre-freeze checks: release WFA2 library, reference and `wk_long` tests
(73 passed, 9 ignored), formatting, Clippy with warnings denied, P1/P2/P3
development replay tests (33 passed), and
[confirmation tests](../../../tools/test_wk_long_confirm.py) (9 passed).
The latter use development records and mock clocks to exercise the two-round
decision, strict threshold, missing B, incorrect input, missing recovery and
rest checks without scoring confirmation inputs.
