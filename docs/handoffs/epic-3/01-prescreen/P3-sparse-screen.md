# P3: sparse positional matches and sampled containment

[Assignment](00-brief.md) · [WK23](../WK23.md) ·
[P1](P1-length-bypass.md) · [P2](P2-index-reuse.md) · [Replay](../../../../tools/wk_sparse.py)

**Keep length alone on the bounded path. Stop both sparse screens and
their masked variants here.** No sparse arm beat length by >5% even once
in ten mixed trials. Even free decisions showed little room for a scan.
Keep CPU-only WFA2 and the existing defaults. This is one unrested
development pilot, not a stable performance claim.

## Development pilot (chr1–4)

**Mixed, 2,048 pairs.** Length bypass left 22 misses among 1,930
eligible pairs. Median batch times in ms; see the [full speed and
routing table](../../evidence/sparse-screen-dev.tsv) for all 135 comparisons.

- **Controls:** ten-worker pool 326.4, length alone 353.2, WK23 726.1.
  WK23 grouping cost just 0.64 ms but its middle bucket never qualified
  for Metal. It sent all 1,908 completable pairs to the CPU.
- **Offline only:** free unmasked routing caught 8 misses, diverted 15
  completions and took 368.7; masked caught 9, diverted 19 and took
  407.0. Routing all 22 remaining misses correctly took 402.0. Length
  spent only 1.07 ms in recovery. With oracle routing, initial CPU work
  rose from 339.4 to 389.9 ms while dispatch fell from 14.2 to 11.6.
  Avoiding a recovery does not eliminate the alignment work.
- **Sparse chains:** at 30.98 and 15.44 query seeds/kb they caught
  6 and 2 misses, diverted 13 and 8 completions, and took 453.9 and
  436.7. Masking changed neither count and took 455.1 and 433.3.
  The sparser chains fell back for weak evidence on 5 pairs unmasked
  and 6 masked. No mixed pair hit the cap or repeat fallback.
- **Containment:** both rates caught 14 misses, diverting 52 and 56
  completions, in 429.8 and 412.8. Masking caught the same 14 and
  diverted 53 and 56 in 430.5 and 418.2. The fastest variant spent
  39.24 ms scanning (20.33 µs/eligible pair), 35.51 ms of it extracting
  seeds. Halving density still requires visiting both strings. This
  profile alone does not justify a GPU port.

**Balanced complex, 64 pairs.** Of 60 eligible misses, the denser
unmasked chain caught 34 without diverting a completion, but took
28.74 ms versus 24.19 length and 20.63 pool. The fastest sparse method,
1/64 unmasked containment, caught 20 and took 26.14 ms. Even oracle
routing (23.54 ms) cleared 5% in only 5/10 trials. WK23 took 20.42 ms
with no Metal completions. Do not generalize these rates to mixed.

**Other cells.** Repeat and ordinary had no misses. Containment diverted
one ordinary pair. In the 50–287 gap cell the fastest sparse arm took
2.88 ms versus 1.57 length, catching 6/12 and diverting 6. The other
four gap cells bypassed all pairs without a scan.

Base `8107965` plus P3, Apple M5 24 GiB, macOS 26.6.2, Rust 1.96.1,
wgpu 31.0.1, WFA2 2.3.5. Unchanged battery power settings. Peak process
RSS 101,040,128 bytes (`/usr/bin/time -l`). Zero discrepancies in 1,350
timed calls and 270 warmups. The [archive](../../evidence/sparse-screen-dev.jsonl.gz)
records the release binary hash, ordered input checksums and oracle costs.
No rested stability series, evaluation launch or confirmation scoring.

## What the comparison isolates

`bench --sparse-screen` is opt-in. Use one ten-worker WFA2 pool for
both scheduled work and recovery, sequentially, with one two-bit S=288
Metal submission when needed. Keep inline WFA2, the pool, length alone
and the original WK23 route as controls. No P2 index reuse, ranking,
pruning, estimated scores or WK29 inputs.

1. **Remove the cost of deciding.** Before timing, freeze the original
   unmasked and masked chain decisions, including length bypass, by input
   position. Independently label every cost above 288 with inline WFA2.
   `replay_unmasked`, `replay_masked` and `oracle_misses` are offline
   diagnostics, unavailable at runtime. Each still partitions, copies,
   scores every pair, recovers and restores order inside the timer.
   Oracle routing is a comparison, not a theoretical best time: changing
   batch composition can change CPU and GPU throughput.
2. **Reproduce WK23.** Keep the original 32 query 12-mers, ±8 search
   band, buckets and minimum middle bucket of 2,048. This is a whole-batch
   control, not a length-first classifier. Its grouping time includes the
   fused local match count and bucket allocation. The release calibration
   reproduced 8,061, 144 and 517 middle-bucket pairs at 5%, 1% and 13%.
3. **Compare two signals on identical samples.** Only after length
   bypass, reuse the rolling forward 42-bit representation. Select each
   21-mer if the high five or six bits of its wrapping 64-bit product
   with `0x9e3779b97f4a7c15` are zero (nominal 1/32 or 1/64). Match exact
   keys, not hashes. Content sampling selects every occurrence of a
   retained key on either side, so strict masking can remove keys repeated
   anywhere on either side without a second scan. Density counts selected
   positions before masking per 1,000 eligible bases, separately by side.
4. **Keep weak evidence on Metal.** Require at least 16 distinct usable
   query keys and six shared keys. Containment routes to CPU below 60%
   shared / usable distinct query keys. The positional arm uses the
   original strict increasing chain and supported shift ≥144. It omits
   the original absolute coverage cutoff because thinning alone lowers
   coverage. Missing supported runs and more than 4,096 hits fall back.
   `repeat_fallback` counts too few distinct keys despite ≥16 query
   positions or too few shared keys after masking despite ≥6 before.
   `sparse_fallback` counts other evidence failures; caps are separate.

## Reading the evidence

The [TSV](../../evidence/sparse-screen-dev.tsv) reports one row per cell and
method. `caught` is the reduction in recoveries from length alone;
`diverted` counts lost GPU completions against that baseline. CPU-only
arms thus account for every eligible miss and every possible completion.
Neither a bypass nor an exact CPU recovery is a GPU completion. Cells
with no eligible pairs have no per-pair scan time. Keep enriched cells
separate from mixed; the gap bins starting at 288 test bypass, not seeds.

Two warmups and ten paired trials, rotating every two and reversing odd
trials. Every call checks ordered scores and every submitted raw status
against inline WFA2. Median and nearest-rank p95 (maximum of ten) use
outer wall times. Grouping includes the length check, scan, timers and
partitioning. `scan_ns` includes per-pair scratch destruction; allocation
covers initial sample, slot and position buffers. Growth stays with the
phase that incurs it. Extraction visits both strings; counting builds
query slots and counts matching candidate occurrences. Matching filters
keys and gathers positions; chaining includes LIS scratch and the shift
test. Phase medians need not sum to wall time.

## Reproduce

Replay [raw trials](../../evidence/sparse-screen-dev.jsonl.gz) without a GPU
or assemblies:

```sh
python3 -B tools/wk_adaptive.py --diagnostic docs/handoffs/evidence/WK23-pilot.jsonl.gz
python3 -B tools/wk_sparse.py docs/handoffs/evidence/sparse-screen-dev.jsonl.gz
python3 -B tools/test_wk_sparse.py
```

For a fresh pilot, use the [locked external inputs](../../../../testdata/golden/maize-gaps/protocol.md),
[WK03 prerequisites](../../epic-1/WK03.md), a Metal Mac and new paths:

```sh
set -eC
mkdir -p runs
export WK_BENCH_HOST=m5-local
python3 -B tools/check_maize_gaps.py --with-data
cargo test --locked --release --lib sketch_calibration -- --ignored --nocapture
cargo build --locked --release --all-features
cargo test --locked --release --all-features --lib --test reference --test parity -- --test-threads=1
exe="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/wavekernel"
WK_RESTED=0 /usr/bin/time -l "$exe" bench --sparse-screen --parity-verified > runs/new-sparse.jsonl 2> runs/new-sparse.log
python3 -B tools/wk_sparse.py runs/new-sparse.jsonl > runs/new-sparse.tsv
```

For a regression comparison only, follow [WK21](../WK21.md) with the same
binary, host and power settings, no concurrent jobs and at least five
minutes awake and idle before **each** launch. Only then attest rest.
Run the first command individually for `round=a,b,c`, then the second
individually for `round=a,b` (published chr5–6 only).

```sh
WK_RESTED=1 "$exe" bench --metal-variance --parity-verified > "runs/sparse-ac-$round.jsonl"
WK_RESTED=1 /usr/bin/time -l "$exe" bench --sparse-screen --evaluation --parity-verified > "runs/sparse-eval-$round.jsonl" 2> "runs/sparse-eval-$round.log"
```

```sh
python3 -B tools/wk_controls.py runs/sparse-ac-{a,b,c}.jsonl
python3 -B tools/wk_sparse.py runs/sparse-eval-a.jsonl > runs/sparse-eval-a.tsv
python3 -B tools/wk_sparse.py runs/sparse-eval-b.jsonl > runs/sparse-eval-b.tsv
```

Single-launch TSVs do not decide wins. Require stable controls and
matching host, binary and power across all five launches. Require paired
baseline/candidate >1.05 in ≥8/10 trials **in each** regression launch
versus length and, for masking, the same unmasked method. GPU claims
also require actual completions and wins against both CPU controls.
Only fresh independent loci can confirm a newly selected policy.
