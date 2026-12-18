# P1 · Initial CPU work order

**Keep input order.** Descending absolute length difference lost all ten
pairs of trials in each of the eight comparisons. On this workload the
existing pool spent most of its time inside WFA2. Focus the next experiment
on exact scoring of the 35 pairs differing by 6,001–10,000 bases, not on
shipping a scheduler change.

## Development pilot · 17 December 2026

One uninstrumented launch, plus a separate diagnostic launch. Unrested,
battery power, low power mode off, M5 24 GiB, macOS 26.6.2, Rust 1.96.1,
WFA2 2.3.5, wgpu 31.0.1. Not an independent evaluation or a GPU win.
Local prefix `runs/p1-4883f8b-dev-20261217`; see `-report/` for five TSVs
and `SHA256SUMS` covering the raw JSONL, logs and build-time source patch.
Both launches used release SHA-256
`ee6610e51d595ccff3a02723124672c7209702880c3f9ff3b7bfe4004d3d1a39`.

Median outer ms, input → descending (p95 in parentheses):

- Mixed, 4 workers: pool 536.6 (551.4) → 1,796.4 (1,978.1);
  bypass 550.0 (630.4) → 827.3 (836.8).
- Mixed, 10 workers: pool 308.6 (339.6) → 1,798.0 (1,822.3);
  bypass 319.2 (331.3) → 472.3 (480.9). The worst paired median
  regression was 5.82× for the full ten-worker CPU pool.
- Isolated, 4 workers: pool 545.3 (623.7) → 818.1 (822.9);
  bypass 532.7 (564.1) → 819.5 (838.8).
- Isolated, 10 workers: pool 318.1 (324.5) → 468.9 (480.2);
  bypass 318.8 (333.8) → 471.6 (512.0). No isolated GPU submissions.

All 320 measured calls and 64 warmups passed parity. Mixed bypass assigned
118 directly, submitted 1,930, completed 1,908 on Metal and recovered 22.
Process peak RSS: 103,907,328 bytes plain, 103,776,256 traced. Cold setup
in the plain launch: 0.023 ms inline, 0.032 ms four workers, 0.106 ms ten,
16.804 ms Metal; lazy worker aligners warm during first use.

**Where the time went.** In the traced ten-worker mixed bypass, input
order had median W = 2,828.7 worker-ms, L = 116.2 ms, reference = 282.9 ms
and CPU phase = 312.6 ms. Median worker utilization fell from 90.5% to
59.6% after sorting, finish spread rose from 56.8 to 233.8 ms and terminal
idle share rose from 9.3% to 40.3%. Four-worker utilization went from
96.1% to 62.1%. Isolated utilization was comparable (90.5% → 60.4% at
ten, 96.0% → 62.5% at four). The large idle tail appeared **after** sorting.
An ordered slice does not guarantee largest-first execution in Rayon:
parallel splits can concentrate expensive neighbors. These traces show
imbalance in the 118-job CPU phase, not the internal split history or a
trace of the full 2,048-job CPU-only pool. Median paired trace deltas
ranged from −1.06% to +0.82%; negative values do not imply free speed.

In ten-worker mixed input order, median / p95 / maximum pair ms were
0.63 / 2.76 / 12.05 (288–999), 4.63 / 13.94 / 20.73 (1,000–3,999),
31.92 / 42.11 / 49.92 (4,000–6,000), and 68.63 / 101.95 / 127.95
(6,001–10,000). The last bin represented 85.0% of summed task time
versus 84.7% in isolation. The ten slowest median IDs were 1042, 738,
1316, 1024, 1814, 1539, 1365, 1558, 1301 and 514 (32.2% combined).
Investigate one exact scorer on intact windows with independent short
affine DP checks first. No queue, chunk-size or alternative scorer was
tested in this first order comparison.

## Frozen design

Development pilot on `4883f8b` plus local changes. No change to public
scoring defaults. Use only the [locked mixed chr1–4 input](../../../../testdata/golden/maize-gaps/protocol.md).
Weight each pair once in the complete call. The 118 direct jobs in manifest
order form a separate diagnostic, not a second vote. Exclude enriched cells,
other splits and ranking. Do not trim trials. Keep the 8,192-pair / 40 Mi-base
admission limits; report launch peak RSS against a 1 GiB process budget.

- `bench --work-order --parity-verified`: within each workload and worker
  count (4, 10), compare pool/input, pool/descending, bypass/input and
  bypass/descending. Charge ordering by decreasing absolute length difference
  then original position, gathering borrowed descriptors, and restoration.
  Change only the first CPU call. Keep two-bit S=288 Metal and recovery order
  fixed. Reuse the same pool. Check ordered scores and submitted statuses
  against inline WFA2 after every call, including warmups.
- `bench --work-order-trace --parity-verified`: separately pair plain and
  traced execution of both orders for the isolated pool and mixed bypass.
  Time initial WFA2 jobs relative to batch start, excluding recovery. Buffer
  by Rayon worker. Report the traced/plain paired ratio as a noisy overhead
  estimate, never combine these trials with the main comparison.
- Two warmups per arm, ten trials, rotate every two and reverse odd trials.
  Count paired ratios strictly above 1.05 and below 1/1.05 within a launch.
  No adoption without ≥8 wins in each of two eligible independent complete
  workload rounds against required controls, zero errors and the
  [WK21 stability checks](../WK21.md). These launches cannot qualify. A new
  long-gap policy needs independent loci.

## Reproduce locally

On an M5 with [WFA2 prerequisites](../../epic-1/WK03.md), Metal and the locked TSVs,
choose a fresh prefix. Capture the local source diff including new modules
before the launches. Run serially, without other tests or builds.

```sh
set -eC
mkdir -p runs
prefix=runs/new-p1-dev
python3 -B tools/check_maize_gaps.py --with-data
python3 -B tools/test_wk_work_order.py
cargo build --locked --release --all-features
cargo test --locked --release --all-features --lib --test parity -- --test-threads=1
exe="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/wavekernel"
export WK_BENCH_HOST=m5-local WK_RESTED=0
{ git diff HEAD -- src; git ls-files --others --exclude-standard src | while read -r f; do
    git diff --no-index /dev/null "$f" || test $? = 1
done; } > "$prefix.patch"
/usr/bin/time -l "$exe" bench --work-order-trace --parity-verified > "$prefix-trace.jsonl" 2> "$prefix-trace.log"
/usr/bin/time -l "$exe" bench --work-order --parity-verified > "$prefix.jsonl" 2> "$prefix.log"
python3 -B tools/wk_work_order.py "$prefix" --out "$prefix-report"
shasum -a 256 -c "$prefix-report/SHA256SUMS"
```

Replay requires only Python 3.9+, the tracked panel and the five files
sharing the prefix. `timing.tsv` uses outer times, nearest-rank p95 (maximum
of ten), median pairs/s and paired wins against the opposite order within
the same route and worker count. Process RSS is shared by the whole launch.
`workers.tsv` gives each worker's summed busy and last finish times per trial.
`phases.tsv` takes medians of per-trial measures: W is summed task wall time
(not CPU cycles), L is the longest task, reference = max(W/p, L), busy =
W/(p × CPU phase), tail idle = Σ(last finish − worker finish)/(p × CPU phase).
The reference holds durations fixed; neither it nor task intervals measure
hardware occupancy. `bins.tsv` pools all ten observations per ID, keeping
each worker count, workload and order separate. `slow.tsv` ranks IDs by
median duration, breaking ties by ID; `top10_pct` uses their summed share
of W across all ten trials. The raw trace nests tasks under the trial, with
the local batch index and unchanged mixed ID. Post-timing serialization,
verification and cold setup are excluded.
