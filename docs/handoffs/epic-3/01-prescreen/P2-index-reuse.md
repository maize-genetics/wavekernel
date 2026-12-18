# P2: how many comparisons pay for a query index?

[Assignment](00-brief.md) · [P1](P1-length-bypass.md) ·
[WK24](../WK24.md) · [Replay](../../../../tools/wk_reuse.py)

**Keep the grouped index experimental. Stop short of a cross-batch cache.**
In one development pilot, two comparisons paid for construction within the
WK24 screen. No cold indexed arm beat length alone by >5% in 8/10 trials.
Keep scoring defaults unchanged. [All 225 method/cell summaries](../../evidence/index-reuse-dev.tsv)
and [raw trials](../../evidence/index-reuse-dev.jsonl.gz).

## Development pilot

The maize-gaps manifests have **no reuse** on either side: 2,560 distinct
queries and candidates in development and 2,545 of each in evaluation.
Only development was timed. In mixed, all 1,930 length-eligible pairs
needed separate indexes. Median wall times: pool 318.6 ms, length 336.2,
uncached masked 496.8, cold masked 503.3, warm masked 411.7. Cold masked
spent 78.2 ms building, 1.9 looking up queries, 68.7 scanning candidates
and 14.9 chaining; estimated 9,497 bytes/index. Even a prebuilt index
left substantial work. The four gap bins starting at 288 built no indexes.
See separate rows for smaller gaps, complex, repeat and ordinary windows.

WK24 development has **48 B73 queries per length**, with 12 groups each
of 4, 5, 6 and 8 comparisons. Founder content also repeats: 69 distinct
candidate strings at 150 bp, 124 at 1 kb. Keep all 276 candidate IDs per
length in order (110 / 188 distinct sequence pairs). These are real windows
in constructed mixtures, not independent samples of deployment frequency.
The 1, 2, 4 and 8 curves take nested manifest prefixes of the same twelve
eight-way groups, not copies of a single pair.

- At both lengths, cold grouping first cost less than uncached grouping
  at **two** comparisons for both masks. For 1 kb, masked grouping at
  1, 2, 4, 8 was 0.234, 0.344, 0.569, 1.039 ms cold vs 0.228, 0.461,
  0.877, 1.778 ms uncached. The estimate from the one-comparison arm
  was two for masking and one for unmasked (0.1361 vs 0.1359 ms at one).
  At 150 bp both estimates were two. These are screening crossovers,
  not a reliable end-to-end threshold.
- On the full 1 kb panel, masked grouping fell from 5.409 to 3.351 ms
  cold (2.852 warm). Cold wall time was 10.928 ms vs 13.539 uncached,
  9.590 length and 4.845 pool. Cold masking won 7/10 against uncached
  and 3/10 against length. All three routes submitted all 276 pairs and
  recovered the same 84. At 150 bp cold masking took 0.918 ms vs 1.292
  uncached, 0.410 length and 0.323 pool.
- **Synthetic only:** 32 fixed 4 kb queries, distinct deterministic
  candidates with one substitution per 100 bases, 1–32 comparisons.
  Cold masking first beat uncached masking at two (4.59 vs 5.69 ms),
  and at 32 took 47.12 vs 79.56 ms. Length alone took 0.82 and 6.03 ms
  respectively. Do not extrapolate these easy pairs to maize.

Base `9725991` plus P2, Apple M5 24 GiB, macOS 26.6.2, Rust 1.96.1,
wgpu 31.0.1, WFA2 2.3.5. One unrested battery launch, unchanged power
settings, peak RSS 126,386,176 bytes (`/usr/bin/time -l`). Zero ordered
score discrepancies in 2,250 timed calls and 450 warmups. The raw header
records the binary hash and the workload records pin input hashes and costs.
Replay without Metal or assemblies:

```sh
python3 -B tools/wk_reuse.py
python3 -B tools/test_wk_reuse.py
python3 -B tools/wk_reuse.py docs/handoffs/evidence/index-reuse-dev.jsonl.gz
```

## Experiment

1. Count exact forward sequence hashes on both sides, within each locked
   batch. Count candidate IDs separately from distinct sequence pairs.
2. Compare length alone, the two original pair-local chain screens and
   their cold and warm indexed equivalents. Keep inline and pooled WFA2 as
   controls. No ranking, pruning, new default, or WK29 inputs.
3. Check whether construction pays for itself against the same screen,
   then compare **total batch time** with length alone. Do not infer a
   GPU win from reduced screening time.

`bench --index-reuse` uses the same sequential ten-worker pool for CPU
assignments and S=288 recovery. First bypass by length. Index eligible B73
**queries** by exact byte content, not ID, coordinates or allocation address.
Each map has one orientation, k=21, stride 16 and one masking policy.
Strict masking visits every start on each side and saturates at two;
candidate positions are always local to one comparison. Ambiguous inputs
still fail `Pair::new`. The cap, strict increasing chain, weak fallback and
dispatch rule are shared with `bench --prescreen`.

Cold starts with no indexes on every call. `build_ns` includes grouping
and hashing the eligible queries. Warm is a diagnostic: build for this very
batch outside its timer, then discard the map after the call. Both charge
query hashing and lookup, candidate scans, chaining, scheduling, scoring,
recovery and ordered restoration. Neither caches across batches. Index
bytes/window estimate the struct and allocated slot, sample and count
capacities; they exclude hash control bytes, allocator overhead, outer
map, borrowed inputs and per-comparison scratch. Peak RSS is process-wide.

Each cell checks the ordered chains, decisions and counters against the
uncached implementation before timing. Every call checks ordered WFA2
results and submitted capacity statuses outside timing. Two warmups, ten
paired trials, rotate every two and reverse odd trials. TSV times are
medians in ns; p95 is the largest of ten outer wall times. Stage medians
need not sum to wall time. Wins count paired control/candidate ratios
above 1.05. A diagnostic launch alone cannot establish a performance win.

The estimated comparison count rounds up median cold build time per
indexed window divided by (uncached minus warm median grouping time)
per screened pair. `none` means nonpositive savings; `NA`
means inapplicable. Compare cold grouping and wall medians directly:
hashing grows with batch size and the estimate excludes scoring noise.

## Reproduce

Use the [locked maize-gaps data](../../../../testdata/golden/maize-gaps/protocol.md)
and [WK03 prerequisites](../../epic-1/WK03.md). Use new output paths.

```sh
set -eC
mkdir -p runs
export WK_BENCH_HOST=m5-local
python3 -B tools/check_maize_gaps.py --with-data
python3 -B tools/wk_reuse.py
cargo build --locked --release --all-features
cargo test --locked --release --all-features --lib --test reference --test parity -- --test-threads=1
exe="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/wavekernel"
WK_RESTED=0 /usr/bin/time -l "$exe" bench --index-reuse --parity-verified > runs/new-reuse.jsonl 2> runs/new-reuse.log
python3 -B tools/wk_reuse.py runs/new-reuse.jsonl > runs/new-reuse.tsv
```

For regression only, use the same binary and fixed power configuration
on an otherwise idle M5. Rest awake and idle for five minutes before
**each** separate launch. `WK_RESTED=1` is an operator attestation.
Run the first command for `round=a,b,c` individually, then the second
for `round=a,b` individually. Evaluation uses only published chr5–6
maize-gaps cells, not WK24 evaluation or confirmation.

```sh
WK_RESTED=1 "$exe" bench --metal-variance --parity-verified > "runs/reuse-ac-$round.jsonl"
WK_RESTED=1 /usr/bin/time -l "$exe" bench --index-reuse --evaluation --parity-verified > "runs/reuse-eval-$round.jsonl" 2> "runs/reuse-eval-$round.log"
```

```sh
python3 -B tools/wk_controls.py runs/reuse-ac-{a,b,c}.jsonl
python3 -B tools/wk_reuse.py runs/reuse-eval-a.jsonl > runs/reuse-eval-a.tsv
python3 -B tools/wk_reuse.py runs/reuse-eval-b.jsonl > runs/reuse-eval-b.tsv
```

Replay summarizes one launch, never authorizes a decision. Require stable
[WK21](../WK21.md) controls, matching host, binary and power across all five
launches and at least 8/10 wins in **each** evaluation against length and,
for masking, the corresponding unmasked arm. GPU claims additionally need
actual completions and wins against both CPU controls. Confirmation of any
new policy requires fresh independent loci.
