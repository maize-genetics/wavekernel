# P2 · Can internal matches save exact alignment work?

December 18, 2026 · [Assignment](wavekernel-epic-6-handoff.md#p2) ·
[P1](P1-maize.md) · [Development evidence](P2-anchors-01.jsonl)

**Decision: keep intact WFA2 for scores and direct checked BiWFA for
paths.** The exact route returned every answer correctly, but certified
**0/4** expensive candidates. The proof alone took nearly as long as
scoring the whole panel. Keep the chains for diagnostics only. Neither
scheduling comparison justified changing the production queue. Proceed to
P3 without a new acceleration policy.

## Development results

`P2-anchors-01` ran on Apple M5, 24 GiB, AC power, low-power mode off,
rustc 1.96.1, locked WFA2 2.3.5, release. All 25 fresh children finished
within the 60 s watchdog and 1 GiB post-exit RSS threshold (peak **48.89
MiB**). Setup, TSV loading, serialization and independent checks excluded;
in-memory work including required validation, proof and recovery included.
Raw clocks in ns. Three rotated cold scheduling observations per arm and
worker count; one instrumented serial pass per arm, summing 16 individual
calls. These are development observations, **not** rested A/B trials or
an independent speedup claim. No `WK_RESTED` attestation.

- **Scheduling.** Chain priority started the queue with 11, 9, 6, 10;
  length difference picked 10, 6, 11, 12. Chain features and sorting
  cost 4.56–5.01 ms per panel. At four workers ordinary / length / chain
  medians were 1,814.38 / 1,785.46 / 1,775.45 ms. Paired median
  ordinary/chain 1.0219× (38.92 ms saved), length/chain 1.0056×
  (10.01 ms). At ten workers: 1,848.11 / 1,795.46 / 1,811.96 ms;
  1.0052× (9.55 ms) and 1.0002× (0.32 ms). No ratio exceeded 1.05×
  against either control. Each priority arm also changed dispatch from
  ordinary work stealing, so the modest difference vs ordinary cannot
  be credited to seeds alone. All 288 scheduled results retained order
  and cost.
- **Candidates.** 815.71 ms for all 16, including 5.06 ms for unique
  chains. All anchor digests and jump totals match P1. Unmasked
  diagnostics took 5.24 ms separately; ID 8 alone exceeded the hit
  budget (2,052 unique + 2,383 repeated). Unique vs unmasked disjoint
  anchors: 6: 822/1,059; 9: 1,028/1,241; 10: 903/981; 11: 656/660;
  12: 1,413/1,733. ID 11 has only 13,776 anchored bases and a 30,976 bp
  uncovered query interval, vs 29,673 and 8,188 for 12. Even 12 missed
  the optimum by 3. P1's inconclusive floor on 10 hid a gap of 3,061.
  More hits alone do not establish a better path.
- **Score.** 5,392.27 ms total: 4.95 ms chaining, 807.67 ms candidate
  assembly/checking and 4,579.63 ms deciding. Intact WFA2 took 4,616.68
  ms, the existing exact reduction 4,604.42 ms and Epic 5's unmasked
  screen with capped excess and exact recovery 4,589.75 ms. Net **775.59
  ms slower** than intact and **802.52 ms slower** than the fastest
  observed control. Six cheaper exact searches supplied scores directly;
  zero additional unbounded score restarts.
- **Path.** 11,200.45 ms vs 5,805.29 ms direct (**5,395.15 ms slower**).
  4.79 ms chaining, 804.39 ms building, 4,598.75 ms deciding and
  5,792.51 ms for six intact path recoveries. No score or path mode
  bypasses or inconclusive searches on this panel. Both modes certified
  10/16 (62.5%): one elementary and nine bounded. Zero false
  certificates, wrong costs, invalid paths or lost IDs. All 48 raw
  CIGARs (16 candidates, 16 direct, 16 routed) independently replayed.

### Strict panel, in caller order

`gap = U − optimum`. `E` elementary, `B` bounded proof, `R` cheaper
exact score and path recovery if requested. Timings in ms: candidate-only
pass including chain; decision in the score pass; recovery in the path
pass; net saved = corresponding direct control minus complete route.
Different passes are not additive. A displayed 0.00 may be sub-resolution
after rounding. See the JSONL for both modes' per-case clocks, query and
reference spans, multiplicities, uncovered lengths, jumps and digests.

```text
ID  optimum       U    gap  via   candidate   decision   recovery   score saved   path saved
 0       91      91      0   B        0.72       0.02       0.00         -0.70        -0.62
 1      853     853      0   B        1.30       0.58       0.00         -1.29        -0.88
 2      153     154      1   R        1.04       0.03       0.11         -1.04        -1.02
 3      263     263      0   B        1.08       0.07       0.00         -1.07        -0.94
 4        0       0      0   E        1.05       0.00       0.00         -1.04        -0.90
 5       11      11      0   B        1.07       0.01       0.00         -1.03        -0.90
 6    33901   54920  21019   R      103.17    1067.33    1374.43        -93.93     -1169.30
 7      166     166      0   B        1.24       0.04       0.00         -1.40        -1.18
 8      184     184      0   B        1.08       0.04       0.00         -1.06        -0.97
 9    33598   58854  25256   R      184.29    1051.47    1310.59       -175.08     -1235.47
10    30429   33490   3061   R      261.91     857.59    1023.42       -250.11     -1120.89
11    40963  101509  60546   R      231.58    1560.73    2041.12       -221.84     -1793.90
12     7998    8001      3   R       22.14      41.62      42.84        -22.29       -64.34
13        3       3      0   B        1.25       0.00       0.00         -1.18        -1.25
14      143     143      0   B        1.49       0.03       0.00         -1.33        -1.42
15      203     203      0   B        1.31       0.05       0.00         -1.19        -1.17
```

## What was tested

The only commit since the reviewed `567b75f` was P1 (`d4db6eb`). Started
clean. Used the existing ordered 16 strict development pairs, 3,135,963
input bases; B73 is the query and the founder the reference. No new
selection, reservation, evaluation score, GPU work or production policy.
The prototype compiles only in `wfa2` library tests.

- [Chain](../../../src/bench/adaptive/prescreen/reuse/long/anchors.rs):
  forward 21-mers, existing content selector at 1/32, at most 4,096
  sampled starts per side and 4,096 eligible position pairs. Count repeated
  hits before expanding them, check the bases of every admitted hit. Use
  two-sided unique keys, increasing query order, descending reference
  starts within a query row, strict increasing subsequence on reference
  starts, then keep the first non-overlapping starts on both axes.
  Also run the same diagnostic without masking. This query-first
  convention reproduces the P1 plots; the original reference-first
  Epic 5 screen is unchanged.
- [Scheduling](../../../src/cpu/excess/long/anchors/pilot.rs): predict
  work by summing absolute changes of diagonal through the chain, including
  the ends. With no chain use the absolute length difference. This sum
  is **not** a bound on the optimum. Compare with length difference alone
  and ordinary `CpuScorer`. Both priority arms use a shared next-index
  queue, descending priority, input position for ties, one native handle
  per worker and restoration by original position. Feature construction,
  sorting, dispatch and restoration are timed. The comparison with ordinary
  Rayon includes changing the queue; length vs chain isolates the predictor.
- [Candidate](../../../src/cpu/excess/long/anchors.rs): run checked
  BiWFA on every nonempty uncovered interval, including either end and
  single-sided gaps. Insert each anchor once, coalesce, and replay the
  entire path on the original bases with the [shared checker](../../../src/cpu/path.rs).
  This gives a feasible cost `U`, even when it exceeds the trivial
  all-substitutions-plus-terminal-gap upper bound. It does not give an
  optimal alignment. The native missing-score verification remains active.
- **Proof:** a length difference `d > 0` forces `d` gap bases and at
  least one opening. Equality to `d + 1` (or zero for equal lengths)
  certifies immediately. Otherwise use the existing heuristic-free
  [inclusive WFA2 decision](../../../src/cpu.rs) on the intact pair at
  `U − 1`. In pinned 2.3.5 the step check precedes extension, so this
  allows every score strictly below `U`. Only an over-limit result at
  that full threshold proves `U`. A cheaper completed search already
  supplies the exact score; for path output obtain fresh checked BiWFA
  on the original pair and require agreement. A smaller exhausted work
  budget or no chain requires unbounded recovery. Native errors, invalid
  paths and contradictory results propagate. No segment floor is used
  for proof; no corridor or quadratic long-pair DP.

## Falsification before timing

[Tests](../../../src/cpu/excess/long/anchors/tests.rs) inject the unique
21-base A hit in `A²¹C²¹` vs `C²¹A²¹` and reverse the roles. The
forced path costs **44**; independent DP and the exact route give **42**.
An injected native failure returns an error. Budget 41 exhausts and
recovers; 42 already finds the cheaper optimum.

All 16,129 ordered pairs over `{A,C}` through length six, including
empties, matched the independent final-gap-enumerating DP. Deliberately
choose the first shared query base and its last reference placement:
592 elementary proofs, 884 bounded proofs, 14,328 cheaper solutions
and 325 bypasses. These deliberately adverse frequencies are not maize
estimates. All 256 seeded A/C/G/T cases (128 pairs both directions,
seed 20261218) matched intact WFA2. Checked both output modes and replayed
returned paths. Tests also cover zero, alternate placements, adjacent
anchors, crossed/overlapping and false hits, opposing gaps, repeats,
no hits, and inclusive decision, seed and hit limits.

## Reproduce

From the checkout root, offline first:

```sh
p=docs/handoffs/epic-6
python3 -B tools/wk_long_anchors.py replay "$p/P2-anchors-01.jsonl"
python3 -B tools/test_wk_long_anchors.py
cargo test --locked --release --features wfa2 --lib anchors -- --nocapture
```

Fresh desktop development run (requires the verified P6 input cache and
macOS hardware/power queries):

```sh
python3 -B tools/wk_long_panel.py check --with-data
python3 -B tools/wk_long_anchors.py run "docs/handoffs/epic-6/P2-anchors-$(date +%Y%m%d-%H%M%S).jsonl"
```

The [driver](../../../tools/wk_long_anchors.py) checks the frozen input hash
before launching, sends only the mode, worker count and original pairs to
each child, and compares with the pinned P1 rows after the call. It
independently replays raw candidate and returned operations with
`wk_paths.check_cigar` before replacing them with run counts and SHA-256.
Compact replay checks the seal, schedule, hashes, decisions, costs,
stage clocks and recovery records; it cannot recheck bases. A fresh run
is required for that. Failed launches leave unsealed evidence and logs.
Never overwrite an existing run.

Passed the P6 panel checks with and without local inputs, P6 maize and
comparison and three P7 compact replays, 132 long-tool tests including
[P2 corruption checks](../../../tools/test_wk_long_anchors.py), nine
path tests, default Cargo tests, release `wfa2` library/reference/`wk_long`
tests, release all-feature anchor tests, `cpu_path`, formatting, all-feature
all-target Clippy and `git diff --check`. Host metadata required macOS
system-query access outside the sandbox. No Metal execution, confirmation
launch or new evaluation ledger entries.
