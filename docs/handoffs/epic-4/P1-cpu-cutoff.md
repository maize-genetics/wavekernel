# Epic 4 P1 · CPU cutoff confirmation

**Recommend 2,000 bp for mixed maize on this M5.** At ten workers, route
intact pairs to uncapped CPU excess scoring for absolute length differences
2,000–10,000 bp inclusive with both lengths ≤14,000; use WFA2 otherwise.
Four workers independently passed the same rule. Public defaults are
unchanged. The [rested WK29 control](../epic-3/WK29.md) remains the 6,001 bp
baseline; its 3.62× / 3.47× over WFA2 was on a different panel.

## Rested confirmation · 18 December 2026

Both rounds cleared the prespecified ≥8/10 wins against **each** comparator
on the full mixed batch. All controls were stable. A / B below are separate
processes; ratios and savings are medians of paired trials.

- **Ten workers:** 6,001 bp took 113.85 / 115.96 ms; 2,000 bp took
  102.51 / 102.92 ms. Paired speedups 1.111× / 1.117×, savings 11.34 /
  12.32 ms, 8 / 9 wins, no losses. The other three trials were within
  the 5% margin. Candidate p95 fell to 104.45 / 106.75 ms from 120.86 /
  119.44 ms. Against plain WFA2: 2.731× / 2.735×, 10 / 10 wins.
- **Four workers:** 152.94 / 156.11 ms → 125.87 / 113.58 ms. Paired
  speedups 1.214× / 1.368×, savings 25.11 / 41.51 ms, 9 / 10 wins,
  no losses. Against plain WFA2: 4.047× / 4.253×, 10 / 10 wins.

[All 24 rested comparisons](../evidence/epic4-p1-confirm.tsv) include p95,
throughput and per-process RSS. No candidate p95 regressed. Every ordered
ID and score matched inline WFA2, including both warmups per arm. Cold
ten-worker setup was 0.118 / 0.127 ms, four-worker 0.114 / 0.103 ms.
Peak RSS was 69,222,400 / 68,911,104 bytes (limit 1 GiB). Both operator-
attested launches used AC with low power off; memory free was 73% before
and after each. B began 373 seconds after A exited.

## Reservation · 18 December 2026

The [protocol](../../../testdata/golden/p1-gaps/PROTOCOL.md) and
[manifest](../../../testdata/golden/p1-gaps/manifest.tsv) reserve 2,048 mixed
and 64 + 64 enriched pairs on chr5–6. No shortfalls. These are new regions
from the same five assemblies, not external validation. Of 19,350 nominations,
1,870 failed anchoring, 210 size, 67 delta and 18 alphabet checks; 5,983
were outside the requested cells, 8,430 past quota, 169 duplicates and
427 overlapping. Counts are mutually exclusive in selection order.

By length only, the control routes 31/2,048 mixed jobs and the candidate
41/2,048. Only **10** change versus 18 in the earlier
[development crossover](../epic-3/03-m5/P2B-gap-crossover.md). All 64 jobs change in each
enriched cell; neither cell votes. **All 2,176 pairs were consumed in A.**
Exclude these regions and sequence pairs from future confirmation draws.

All ten changed mixed jobs were founder-longer. Their `ID:difference/excess`
values were:

- 2,000–3,999: `26:3465/199`, `363:3574/26`, `594:2758/5`, `1338:2806/8`,
  `1726:3466/60`, `1807:3149/32`. None had excess ≥200.
- 4,000–6,000: `792:5936/4`, `942:5012/10`, `1122:4193/512`,
  `1615:5917/443`. Two had excess ≥200.

The lower enrichment had 28 B73-longer and 36 founder-longer jobs (2 and
3 with excess ≥200); the upper had 30 and 34 (0 and 1 with excess ≥200).
The mixed result does not establish an orientation-specific gain for
B73-longer jobs. There was no per-job tracing in confirmation, so individual
contributions to the mixed wall-time gain are unknown.

## Development only · M5 on battery, not rested

Two fresh processes on the original chr1–4 inputs passed ordered WFA2
parity, including all warmups. [All 24 comparisons](../evidence/epic4-p1-dev.tsv)
use paired medians, ten trials and per-process RSS. None had a candidate
p95 regression. The lower enriched development cell includes 29 jobs
below 2,000 bp, unlike the reserved cell.

- Ten workers, mixed: control 70.11 / 71.78 ms, candidate 50.76 / 51.28 ms.
  Paired 1.351× / 1.399× vs control and 5.889× / 5.948× vs plain WFA2.
- Four workers, mixed: control 110.57 / 116.25 ms, candidate 78.06 / 81.77 ms.
  Paired 1.390× / 1.432× vs control and 6.621× / 6.508× vs plain WFA2.
- Both budgets won 10/10 vs each comparator in each development round.
  These runs did not vote. Ten-worker cold pool creation was 0.198 /
  0.161 ms; four-worker 0.105 / 0.135 ms. Peak RSS across the two rounds
  and separate trace stayed below 66 MiB.

Of 18 changed development jobs, 11 were in 2,000–3,999 (four B73 longer,
seven founder longer; one of each with excess ≥200). All seven in
4,000–6,000 were founder longer, four with excess ≥200. ID 1724
(`d=2525, e=480`) was the only median paired worker-time regression:
0.12 ms extra at ten and 1.10 ms at four. The top three jobs accounted
for 45.7% / 45.6% of positive worker-ms savings at ten / four. Median
idle fraction changed from 22.4% to 25.3% at ten, 3.23% to 3.06% at four.
Worker time does not establish which jobs determined wall time.

## Offline replay

```sh
python3 -B tools/p1.py replay runs/epic4-p1-confirm-20261218
```

Ordered `[id,cost]` SHA-256 digests agreed across rounds:

- Mixed: `ea570c21e047d33993c5fd81f5451029f3df23ee4cc0f97ef0410a43a32a5dcd`
- 2,000–3,999: `d0d0a7c58458317d1d88a18a760bdc298b10905d9be093a4a2bf9ba4a820c631`
- 4,000–6,000: `c77a9d29dfd63d2e766943d3ceec324c276bb3c4243d1a30d3d29aba4814ae9b`

Do not retry a consumed panel or substitute enriched timings. P2–P5
remain outside this change; WK27 still requires other hardware.

## Reproduction

The frozen protocol records the original generation and launch steps. For this checkout,
substitute `runs/epic4-p1-dev-20261218` and `runs/epic4-p1-confirm-20261218`
for the two run directories. Raw timings, ordered vectors, traces, logs,
source patch, binary and telemetry stay under ignored `runs/`. Input TSVs
stay under ignored `data/p1-gaps/`. No issues, pushes or publication.

The base revision is `c3a04c5aeecd318c99c539d2d3d3d1794fef3e6b`.
The sampler is `tools/p1_panel.py`, launcher `tools/p1.py`, replay
`tools/p1_replay.py` and headless suite `tools/test_p1.py`. The existing
`wk_gap_range` example calls `src/bench/adaptive/p1.rs` via `--p1`;
both routed arms reuse the benchmark's `GapRange` with no cap.

```sh
python3 -B tools/p1.py replay runs/epic4-p1-dev-20261218
```

SHA-256 locks for this local series:

- Source patch: `6779c16cbc01177e0c8ff7d057bc33aececd3adbc66156e6e8831445444c5997`
- Binary: `40ed2054b807ebd06dfc465dbfddbb5fee80df45dbf253b32a38f8c6414d6e49`
- Development plan: `7f05feef3631c31cf7799d82d0a0f8452656e8507c6c0dcaea9c5a652ff9a3b2`
- Confirmation plan: `f03c9f97aa6469485952e3089685368e2e85728e1e27e133f9c350ce8d8af6f9`

Checks passed: appendix 1–4 (including local bases and Metal parity),
eight P1 Python tests, both Rust P1 tests, formatting and WFA2 library /
example Clippy. A second score-free extraction reproduced the manifest,
summary and all three TSV hashes. All 48 retained rows matched replay.
Skipped optional appendix 5: the new rehearsal already exercised CPU
development data and no tiled scaling measurement is part of P1.
