# P3 · Align corresponding FASTA records on CPU

December 18, 2026 · [Assignment](wavekernel-epic-6-handoff.md#p3) ·
[Sample TSV](P3-sample.tsv) · [Development evidence](P3-cli-01.jsonl)

**Implemented and development tested.** Both output modes matched direct
library calls and the stored costs on all 50 synthetic and 28 maize pairs.
No new sampling, evaluation ledger entries, rested trials or GPU runs.

## Run it

Choose the intervals, strand and both endpoints first. This is global
alignment, not a search for a local match, orientation or homologous region.
Build with Rust and a C toolchain; neither Metal nor the maize feature is needed.

```sh
cargo build --locked --release --features wfa2
target/release/wavekernel align --help
target/release/wavekernel align --reference B73.fa --query CML247.fa \
  --pairing order --mode global --backend cpu --threads 4 --output scores.tsv
target/release/wavekernel align --reference B73.fa.gz --query CML247.fa.gz \
  --cigar --output paths.tsv
```

These examples use B73 as **reference**. To reproduce Epic 5 P6, use the
founder as reference and B73 as query. Swapping preserves optimal cost but
reverses insertion and deletion roles; tied placements can differ.

Try a small pair without any data downloads (from the checkout root):

```sh
d=$(mktemp -d)
printf '>r0\nGAC\n' > "$d/ref.fa"
printf '>q0 description\ngt\ntac\n' > "$d/read.fa"
cargo run --quiet --locked --release --features wfa2 -- align \
  --reference "$d/ref.fa" --query "$d/read.fa" --cigar
```

```text
pair_id	query_id	reference_id	query_len	reference_len	cost	query_end	reference_end	cigar
0	q0	r0	5	3	3	5	3	1=2I2=
```

The two extra query bases form one insertion costing 3. Lower costs are
better: match `=` costs 0, mismatch `X` costs 1, and each maximal gap of
length *k* costs *k* + 1, even at an end. `I` consumes query only, `D`
reference only. Both ends are exclusive. Omit `--cigar` for just the first
eight columns.

## Input, execution and failure policy

- [FASTA](../../../src/align/fasta.rs): plain or gzip by magic bytes,
  including concatenated members; LF or CRLF, multiline, no final newline
  required. Start each file with `>`. First whitespace-delimited UTF-8
  header token is the ID. IDs may repeat or differ. No name joins: record
  1 goes with record 1. Both files must contain the same nonzero count.
  `pair_id` is zero-based across batches, up to `u32::MAX`.
- Nonempty sequences only. Fold ASCII case, then use `Pair::new` for the
  alphabet check. No trimming, masking or `N` substitution. Invalid bases
  report file, one-based record, ID and zero-based sequence byte offset.
  The Rust API still accepts empty slices.
- [Limits](../../../src/align.rs): `--max-bases` defaults to 100,000 per
  sequence, range 1–1,000,000. Larger requests are opt-in, not a runtime
  guarantee. Headers including `>` are limited to 65,536 bytes excluding
  the line ending. Allow at most `3 * max-bases + 1024` decoded sequence
  bytes per record including line endings and blank lines. Reads are
  bounded before allocating a whole line. Oversize records fail, never clip.
- [Execution](../../../src/align/execute.rs): one ordered batch in flight.
  `--batch-size` defaults to 16 (1–1,024), further capped at
  `floor(8,000,000 / max-bases)`. `--threads` defaults to 1 (1–64), with
  at most one worker per batch slot. Score-only uses `CpuScorer::score`
  on intact pairs. Paths use `CpuAligner::align` inline or one reusable
  thread-confined handle per private Rayon worker. Each path is checked;
  missing native scores still trigger the library's rescore. No separate
  unconditional score pass, anchor shortcut or GPU dispatch.
- [Output](../../../src/align/output.rs): UTF-8 TSV, diagnostics on stderr.
  Exit 0 means complete, 2 invalid arguments, 1 input, build-feature,
  alignment or output failure. Discard stdout on failure; it may contain
  a prefix. `--output` needs a new path on a filesystem supporting hard
  links. Flush and sync a temporary sibling, then publish with a no-replace
  link only after both inputs finish. Existing destinations, including
  aliases to inputs, are refused. A hard kill before publication can leave
  a `.wavekernel-*.tmp` sibling but no partial destination.

## Development check

`P3-cli-01` started from `586f9b0` (P1 and P2 already present). Release,
rustc 1.96.1, WFA2 2.3.5, Apple M5, 24 GiB, AC, low-power mode off.
The JSONL records the revision, source patch, lockfile, binaries and
input digests, settings, raw wall ns and child peak RSS bytes. Each child
had a 60 s watchdog and a **post-exit** 1 GiB RSS threshold. All 92
children passed: 78 direct controls and 14 fresh CLI calls. No failures,
lost IDs, wrong scores, endpoint discrepancies or invalid paths.

The [driver](../../../tools/wk_long_cli.py) checked the pinned synthetic
export and P6 cache, then ran the existing `wk_long maize-dev` single-pair
worker on both sources. It calls `CpuScorer` and `CpuAligner` directly;
seven control paths required the native missing-score recheck. For each
group the driver checked CLI ordering, names, both lengths, costs and ends
and independently replayed all paths with [the base checker](../../../tools/wk_paths.py).
It did not require identical placements of ties. Historical IDs remain
in FASTA names; each command restarts `pair_id` at zero.

Four workers, batch size 16, plain input, one cold process per mode.
Wall seconds for score / path, including startup, parsing and stdout to a
file, excluding input preparation and independent replay:

- 50 synthetic: 0.711 / 0.517.
- 16 strict maize: 1.813 / 2.342. Peak 43.30 / 60.38 MiB.
- Eight 92,500-base query diagnostics: 0.425 / 0.602.
- Four oversize partners with `--max-bases 110000`: 2.976 / 3.413.

**Streaming:** repeat synthetic ID 5 (100,000 bases per side, 100 planted
substitutions) as concatenated gzip members. At 128, 512 and 2,048 pairs
(8, 32 and 128 batches), score peak RSS was 10.03, 10.09 and 10.11 MiB;
path peak RSS was 16.72, 16.81 and 16.75 MiB. At 2,048 pairs that was
2,670 scores/s or 2,520 checked paths/s (534 or 504 million combined input
bases/s). The near-flat peaks support bounded streaming for this repeated
input, not a general memory ceiling or maize throughput estimate. These
single observations do not establish relative speed.

## Reproduce

```sh
p=docs/handoffs/epic-6
python3 -B tools/wk_long_cli.py replay "$p/P3-cli-01.jsonl"
python3 -B tools/test_wk_long_cli.py
cargo test --locked --test align
cargo test --locked --release --features wfa2 --test align
```

Compact replay verifies the seal, control vectors, schedule, statuses,
ordered result digests, paired input hashes and budgets. It cannot recheck
bases, raw CIGARs or reproduce timings. For a fresh development check
with the local P6 cache and macOS system-query access:

```sh
python3 -B tools/wk_long_panel.py check --with-data
python3 -B tools/wk_long_cli.py run "docs/handoffs/epic-6/P3-cli-$(date +%Y%m%d-%H%M%S).jsonl"
```

[CLI tests](../../../tests/align.rs) cover the example, worker and batch
order, limits, malformed records, gzip corruption, no-clobber and broken
stdout. [Replay tests](../../../tools/test_wk_long_cli.py) exercise
resealed corruption and truncated operations. CPU CI runs the release
fixture and compact replay. Also checked default Cargo tests, release
`wfa2` library/reference/`wk_long`, `cpu_path`, all-feature CLI tests,
default and all-feature Clippy, formatting, Python long and path suites,
P6 and P7 compact replays and `git diff --check`. No device claim.
