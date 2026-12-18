# P4 dispatch decision and P5 CPU routing pilot

[Assignment](00-brief.md) · [P3 evidence](P3-sparse-screen.md) ·
[Raw development launch](../../evidence/selective-screen-dev.jsonl.gz) ·
[Timing and routing comparison](../../evidence/selective-screen-dev.tsv)

**P4: stop before porting.** None of the six offline diagnostics cleared
the 8/10 hurdle in any cell with eligible pairs, even with the entire
screen removed. **P5: keep length alone if already using bounded Metal.**
Retain explicit CPU-only WFA2. Neither selective chaining nor masking
earned a place in the scoring path. These are decisions about further
work on these policies, not stable backend performance claims.

## Development results (chr1–4)

**Mixed, 2,048 pairs.** Median ms per batch:

- Ten-worker WFA2 took 365.81; length alone 406.34 (446.25 p95,
  5,042 pairs/s). Length assigned 118 directly to CPU, completed 1,908
  on Metal and recovered 22. Initial CPU work took 391.96, alignment
  dispatch 13.45 and recovery 1.33. Moving all 22 misses to the initial
  CPU batch with offline labels took 435.19 end to end, including 422.35
  on CPU. Avoided recovery is not avoided scoring.
- Sketch alone took 415.58, catching 3 misses and diverting 42
  completable pairs. Unmasked 1%, 5%, 10% and 25% took 413.35, 423.20,
  446.04 and 461.60. They chained 19, 96, 193 and 193 pairs respectively:
  only 193 were uncertain. No live selective arm cleared 5% more than
  twice. Full unmasked and masked took 517.77 and 581.24.
- At 10%, the unmasked sketch pass took 0.84, selection 0.004 and
  chaining 14.35. Chaining caught just 2 more misses and diverted 12
  additional completions. Masking took 23.13 in chaining and diverted
  one more for the same catch count. Freezing those two routes gave
  430.88 and 404.21, with 2/10 and 4/10 wins against length. Even the
  better replay had a negative paired budget (−61.52 ms). The small
  median difference does not justify a new dispatch.

**Balanced complex, 64 pairs.** Pool 19.92, length 23.34. The sketch
caught 18 of 60 misses. Chaining 16 pairs at 25% raised this to 32
without losing a completion, but took 26.08 unmasked and 26.66 masked.
Even offline perfect labels (22.80) cleared 5% in just 5/10 trials.

**Other cells.** For 50–287 bp gaps the sketch caught 3/12 and diverted
5, taking 1.77 vs 1.52 length and 0.71 pool. Repeat and ordinary had
no misses; the sketch changed no assignments in either. The four bins
starting at 288 bypassed every pair without sketching or chaining.

One unrested battery pilot, unchanged power settings at both observations.
Base `7f53094` plus this change, Apple M5 24 GiB, macOS 26.6.2,
Rust 1.96.1, wgpu 31.0.1, WFA2 2.3.5. Peak process RSS 100,630,528
bytes (`/usr/bin/time -l`). The archive records binary SHA-256, ordered
input checksums, oracle costs and timings. Zero discrepancies across
1,800 timed calls and 360 warmups. No rested controls, regression launches,
WK29 confirmation scoring or GPU screening measurements.

**Development repeat at `8f6f614`.** Same release binary and M5, again
unrested on battery. All 180 workload/method rows reproduced the routing
counts. Mixed medians were 430.95 ms for the pool, 440.08 for length,
454.01 for sketch and 475.01 for unmasked 10%. On balanced complex
windows, unmasked 25% caught 32/60 misses but took 27.00 ms versus 24.91
for length. No live or offline screen cleared 8/10 against length in any
eligible cell. Peak RSS was 100,253,696 bytes. Local outputs (outside Git):
`runs/p5-8f6f614-dev.jsonl`, `runs/p5-8f6f614-dev.tsv` and
`runs/p5-8f6f614-dev.log`. Neither pilot counts toward the rested series.

## What the pilot tests

The [P3](P3-sparse-screen.md) 1/64 containment scan spent 35.51 of 39.24 ms
extracting seeds on mixed inputs. Neither that scan nor the frozen dense
decisions showed a mixed-batch benefit. Test the cheaper WK23 signal before
considering a GPU kernel. All screening is on CPU. Metal is the existing
two-bit S=288 alignment pipeline, not a second screening implementation.

`bench --selective-screen` is opt-in. Use inline WFA2 for the ordered
oracle, one ten-worker pool for scheduled work and subsequent recovery,
and at most one Metal submission. Check every ordered score and every
submitted raw status outside the timer. Include partitioning, copying,
scoring, recovery and restoration inside. No index reuse or ranking.

1. Apply the global length proof before scanning. On eligible pairs count
   [WK23](../WK23.md)'s 32 local 12-mer hits within ±8 bases. Do not use
   WK23's whole-batch middle-bucket dispatch rule. Keep the length route
   for strings shorter than 43 or fewer than six hits. Send 6–9 hits to
   exact CPU scoring, 25–32 to Metal. These are heuristics, not bounds.
2. For 10–24 hits, chain at most `floor(eligible × percent / 100)` with
   percent 0 (sketch only), 1, 5, 10 or 25. Take the lowest hit counts
   first and break ties by input position. No minimum of one. Use the
   [original](../../../../testdata/golden/maize-gaps/protocol.md) unmasked and
   strictly masked 21-mer rules on the same subset. Overflow, weak chains
   and unselected pairs keep the length decision. Also time both dense
   rules on every eligible pair without the sketch.
3. Before timing, freeze the sketch, both 10% policies and both dense
   decisions by position. The 10% point is a fixed intermediate budget,
   not a post-hoc best arm. Independently route every WFA2 cost above 288
   to CPU. All six diagnostics still score every pair. None is available
   at runtime. The oracle is not an upper bound on speed: batch
   composition affects both processors.

## Reading the comparison

`caught` and `diverted` count avoided recoveries and lost Metal completions
relative to length alone. For selective arms subtract the sketch-only
counts to isolate the chain increment. `chain_weak` includes `capped`.
`sketch_ns` includes length, hit counting and collecting candidates;
`selection_ns` times sorting and truncation; `chain_ns` includes building
the selected indexes. `grouping_ns` includes all three and partitioning.
For the full-chain controls use grouping as the inclusive scan cost.
`dispatch_ns` is alignment packing through readback. Phase medians need
not sum to wall medians. Nearest-rank p95 is the maximum of ten trials.

For a free-decision arm, `budget_8of10_ns` asks how much constant extra
time the observed replay could afford per batch while still beating length
by the required margin. For each paired outer time `L` and replay `R`,
solve `20L > 21(R + extra)` in integer nanoseconds. Take the eighth
largest allowable extra across ten trials. A negative result means even
free decisions failed the hurdle. A positive value is not a GPU estimate:
any port would still have to cover packing, dispatch, transfers, readback,
synchronization, CPU work and contention with alignment. No launch with
zero eligible pairs can justify a screen.

## Reproduce

Replay without assemblies or Metal:

```sh
python3 -B tools/test_wk_selective.py
python3 -B tools/wk_selective.py docs/handoffs/evidence/selective-screen-dev.jsonl.gz
```

For a fresh development pilot use a Metal Mac, [WK03](../../epic-1/WK03.md) build
prerequisites, the [locked inputs](../../../../testdata/golden/maize-gaps/protocol.md)
and new output paths:

```sh
set -eC
mkdir -p runs
export WK_BENCH_HOST=m5-local
python3 -B tools/check_maize_gaps.py --with-data
cargo build --locked --release --all-features
cargo test --locked --release --all-features --lib --test reference --test parity -- --test-threads=1
exe="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/wavekernel"
WK_RESTED=0 /usr/bin/time -l "$exe" bench --selective-screen --parity-verified > runs/new-selective.jsonl 2> runs/new-selective.log
python3 -B tools/wk_selective.py runs/new-selective.jsonl > runs/new-selective.tsv
```

For regression only, reserve one idle host and one binary with the same
power source and settings throughout. Follow [WK21](../WK21.md) before
**each** launch, including at least five awake idle minutes. Set the
rest attestation only then. Run the first command separately for
`round=a,b,c`, then the second separately for `round=a,b`:

```sh
WK_RESTED=1 "$exe" bench --metal-variance --parity-verified > "runs/selective-ac-$round.jsonl"
WK_RESTED=1 /usr/bin/time -l "$exe" bench --selective-screen --evaluation --parity-verified > "runs/selective-eval-$round.jsonl" 2> "runs/selective-eval-$round.log"
```

```sh
python3 -B tools/wk_controls.py runs/selective-ac-{a,b,c}.jsonl
python3 -B tools/wk_selective.py runs/selective-eval-{a,b}.jsonl \
  --stability runs/selective-ac-{a,b,c}.jsonl > runs/selective-regression.tsv
```

The paired TSV keeps each launch's measurements and repeats the joint
decision on both rows. The replay checks for five distinct rested sessions,
matching host and release binary, the locked evaluation workloads and
consistent routing counts. Missing or changed power settings and unstable
WK21 controls leave the gates `untested`. A single file still produces
diagnostic metrics only.

Two warmups, ten trials, rotating every two and reversing odd trials.
`screen_gate` requires paired baseline/candidate >1.05 in at least 8/10
trials in **each** launch versus length, and for masking also versus the
matching unmasked route. `sketch_wins` separately compares each selective
arm with sketch alone to isolate the value of adding chaining. No credit
for offline diagnostics, all-bypass cells or chain arms that chained zero
pairs. `gpu_gate` tests length and passing screens against both CPU
controls using the same rule, only with real Metal completions. Published
chr5–6 loci are regression only. A new policy needs independent confirmation.
