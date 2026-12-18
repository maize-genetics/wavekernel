# WaveKernel | Epic 6 · Practical long-sequence alignment in maize

**Desktop implementation handoff · December 18, 2026**  
[Repository](https://github.com/maize-genetics/wavekernel) · [Reviewed main at 567b75f](https://github.com/maize-genetics/wavekernel/tree/567b75f7096edd1900fcb6b2265b46e1aef55544) · [Epic 5 results](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P7-scale.md)

**Goal** — Give a collaborator a command that aligns two corresponding maize intervals up to 100 kb, with an exact cost and an optional verified alignment path. Find out whether internal sequence matches can reduce the time spent on the few pairs that dominate a real batch.

**Target machine** — Apple M5 MacBook Air, 24 GiB unified memory. Keep the CPU workflow usable without a GPU. Use Metal for local device measurements. NVIDIA and AMD work remains tracked in [WK27](https://github.com/maize-genetics/wavekernel/issues/37).

## Assignment for the desktop agent

Work in the WaveKernel checkout. Implement the work, run the available checks and leave reproducible evidence. Start with **P1**. In the first session, reproduce the four-locus result and get one small FASTA pair through the **P3** command. Continue with the **P2** correctness experiment before investing in an optimized implementation. The CLI can ship even if every acceleration experiment fails.

Treat the commands labeled *proposed* as interfaces to build. The baseline commands refer to the reviewed revision. The appendix audit was run against its committed evidence. Read the checkout's current instructions, inspect local changes and compare the current revision with the one above. Reuse any work completed since this handoff. Preserve local edits, frozen ledgers, ignored inputs and prior run directories.

| Priority | Decision to make | Deliverable |
|---|---|---|
| [P1](#p1) | Why do four loci consume nearly the entire scoring time? | Locus table, path summaries and comparable dot plots |
| [P2](#p2) | Can internal matches help without changing the optimum? | Exactness tests, a bounded prototype and a measured decision |
| [P3](#p3) | Can a collaborator run this on their own FASTA files? | CPU CLI, compressed input, checked CIGAR and smoke tests |
| [P4](#p4) | How does the complete workflow compare with current alternatives? | Reproducible benchmark driver and compatibility table |
| [P5](#p5) | Does the result carry over to unseen maize intervals? | Audited sampling plan, development validation and conditional confirmation |
| [P6](#p6) | Is there enough independent work for Metal to help? | Measured CPU versus Metal comparison or a documented reason to stop |

**Working assumption.** The caller has chosen the intervals, orientation and both endpoints. Align the full sequences, including terminal gaps. A request to locate the best local match, orient a contig or discover homologous intervals requires a separate objective and reference tests. Document that distinction in the CLI help and collaborator example. The [1 Mb study](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P7-scale.md) established synthetic feasibility on one machine. Keep the first delivery focused on 100 kb per sequence and report both actual lengths.

## What the existing measurements tell us

On the [Epic 5 development panel](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P6-maize.md), all 28 pairs returned a verified score and path. The primary group contains 16 B73 windows of 100,000 bases with partners no longer than 100,000. Its single-worker scoring times summed to **4.791 s**. Four pairs accounted for **99.10%** of that sum. These are individual cold observations. The [matched batch trials](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P6-comparison.md) are a separate experiment.

| ID | Founder | Partner bp | Length difference | Cost | Excess | Score ms | Path ms |
|---:|---|---:|---:|---:|---:|---:|---:|
| 11 | CML247 | 91,572 | 8,428 | 40,963 | 32,535 | 1,633.06 | 2,093.99 |
| 9 | B97 | 98,801 | 1,199 | 33,598 | 32,399 | 1,106.49 | 1,356.32 |
| 6 | Oh43 | 77,400 | 22,600 | 33,901 | 11,301 | 1,105.92 | 1,416.62 |
| 10 | B97 | 76,872 | 23,128 | 30,429 | 7,301 | 902.78 | 1,069.60 |
| 12 | CML247 | 92,206 | 7,794 | 7,998 | 204 | 41.93 | 43.84 |

**Why include ID 12?** IDs 11 and 12 have similar length differences. ID 11 took about 39 times as long to score as ID 12. Of the 16 pairs, only these two met the experimental 2,000–10,000 bp length rule. Only ID 12 had excess at or below 640. Even eliminating its 41.93 ms entirely would save **0.875%** of this serial pilot's time, assuming all other work stays fixed. Further tuning of the same screen has little room to help this batch.

| Existing capability | Keep as the control |
|---|---|
| [Shorter mixed maize](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-4/P1-cpu-cutoff.md) | The explicit `CpuPolicy::Excess2000` policy won on 2,048 pairs with four and ten workers. The custom sweep applies only when both lengths are ≤14,000 and the absolute difference is 2,000–10,000 inclusive. |
| [Long pairs](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P1-cpu-baseline.md) | Use intact WFA2 for every exact score. Use [checked BiWFA](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P2-checked-paths.md) when a path is requested. |
| [Capped scoring](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P3-confirmation.md) and [sparse screening](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P4-confirmation.md) | Keep as experimental comparisons. Synthetic gains did not clear the 5% threshold on either matched maize panel. |
| [Metal](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P5-metal.md) | Keep explicit. The tiled kernel beat the matched capped CPU by more than 5% in only 6 of 10 selected trials. |

## Start here in the checkout

Run from the repository root. These checks use existing commands. Run the replay block even if the native build or local assemblies are unavailable.

```sh
git status --short --branch
git rev-parse HEAD
git log -5 --oneline
git diff --stat 567b75f7096edd1900fcb6b2265b46e1aef55544 HEAD
p=docs/handoffs/epic-5
python3 -B tools/wk_long_panel.py check
python3 -B tools/wk_long_maize.py replay "$p/P6-maize.jsonl"
python3 -B tools/wk_long_maize_compare.py replay "$p/P6-comparison.jsonl"
python3 -B tools/wk_long_scale.py replay "$p/P7-250kb.jsonl" "$p/P7-500kb.jsonl" "$p/P7-1000kb.jsonl"
```

If the reviewed commit is absent in a shallow checkout, record the current revision and continue with available files. Consult the [build instructions](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/README.md) for native prerequisites.

```sh
cargo test --locked
cargo test --locked --release --features wfa2 --lib --test reference --example wk_long
cargo run --locked --release --features wfa2 --example cpu_path
python3 -B -m unittest discover -s tools -p 'test_wk_long*.py'
python3 -B tools/test_wk_paths.py
```

### Correctness rules shared by all six priorities

- Use global affine cost. Matches cost 0, substitutions 1 and each maximal gap run of length `k` costs `k + 1`. Charge terminal gaps. Minimize the total. The [library](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/src/lib.rs) accepts uppercase A/C/G/T and requires unique numeric IDs within a batch.
- Preserve input order, orientation, exact costs and all ties where ranking is used. In the [path API](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/src/cpu/path.rs), the candidate is the reference and the query is the read. `=` and `X` consume both, `I` consumes query only, `D` consumes reference only. End coordinates are exclusive.
- Check each reported path against both sequences, consumed lengths and affine cost. Multiple optimal paths may differ. Keep the existing native missing-score verification inside `CpuAligner::align`. A correct path request can be served directly by that API.
- Preserve the distinction between an exhausted search, a bypass, an invalid result and a completed exact score. Recover uncertain optimization attempts by aligning the original pair. Surface implementation errors, corrupt data or failed validation explicitly. Never report a partial cost as exact.

<a id="p1"></a>

## P1 | Explain the four expensive maize alignments

**First deliverable** — Reproduce the timing distribution from [the compact evidence](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P6-maize.jsonl) and [ordered manifest](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P6-development/manifest.tsv). The [standalone audit](#audit) at the end of this handoff is a working starting point. Keep all 16 strict rows in the primary table. Report the eight 92.5 kb queries and four oversize partners separately. Focus diagnostic plots on IDs 6, 9, 10, 11 and the comparison case 12.

### Recover the input and path evidence

The compact records contain timings, path metadata, a digest and the longest gap. Full CIGARs and nucleotide sequences live in the original desktop run directories. If available, verify them before computing new statistics.

```sh
python3 -B tools/wk_long_panel.py check --with-data
python3 -B tools/wk_long_maize.py replay runs/p6-dev-cpu-01
```

Use `data/long-p6-dev/pairs.tsv` and `runs/p6-dev-cpu-01/maize-dev-<id>.jsonl`. Reuse [the existing replay code](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/tools/wk_long_maize.py) and [base-level checker](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/tools/wk_paths.py). When only the sequences exist, run a fresh `wk_long_maize.py smoke --out` into a new directory and replay it. If both are absent but the pinned caches exist, follow the [regeneration commands](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P6-maize.md#reproduce-and-resume) and compare the manifest and input digests. If those caches are also unavailable, complete the compact report, implement the parser and plot tests on synthetic inputs, then continue P2 and P3. State exactly which measurements still need the original data.

### Decompose each cost

For a checked path, let `I` and `D` be total inserted and deleted **bases**, `G` the number of maximal gap **runs**, and `X` the number of mismatched bases. Check all three identities.

```text
d      = abs(query_length - reference_length) = abs(I - D)
cost   = X + I + D + G
excess = cost - d = X + 2 * min(I, D) + G
```

This separates substitution cost, gaps in opposite directions and gap openings. For example, ID 9 has a 4,172-base `D` and a query longer by 1,199 bases. Its path must contain at least 5,371 inserted bases. Check that lower bound against the raw path. A small net difference can hide substantial internal changes.

1. Export one row per pair with coordinates, both lengths, founder, cost components, longest gap of each type, number of gaps ≥50/500/5,000 bp, longest exact run, score and path times, peak process RSS, and counts of locally shiftable gap boundaries. Label the thresholds as descriptive bins.
2. Draw a dot plot for each focal pair with candidate position on x and query position on y. Use verified forward 21-mer hits, show repeated hits faintly or in a separate layer, and overlay the checked path and the proposed anchor chain in distinct styles. Count capped or discarded hits. Keep equal physical units on both axes and include a close-up of the largest diagonal shift. A plot of the CIGAR alone is a path plot.
3. In 1 kb query windows, summarize exact-match coverage, mismatch count, gap bases, seed density, multiplicity and low-complexity sequence. State how a deletion at a window edge is assigned. If B73 EDTA annotations match the assembly and coordinates, report overlap with the B73 spans of interest. Use the original B73 query coordinates. Do not transfer those annotations to a founder by simple offset.
4. Measure work in separate diagnostic passes. Record time spent indexing, chaining, scoring and validating. Capture wavefront widths or visited cells only if observable with instrumentation. Label a cost-derived estimate as a proxy. Compare one, four and ten workers on the same 16 pairs and record the last worker to finish. Separate single-pair cost from batch scheduling effects. For context, the slowest cold pair alone took 1.633 s out of 4.791 s. If those times held and pairs were indivisible, even ideal scheduling would top out near 2.93× on that panel. Treat this as an illustration and measure actual scaling.

**Acceptance** — The compact and full reports agree on IDs, costs, endpoints and original timings where available. New timings have distinct run IDs. Every path decomposition sums exactly. Explain each slow case using observations, distinguish hypotheses from evidence and identify a measurable target for P2. Gaps and repeat overlaps alone do not establish structural variants, TE insertions or unique breakpoints.


<a id="p2"></a>

## P2 | Test anchor-guided alignment without losing exactness

**Research question** — Can an inexpensive chain of exact internal matches reduce the work required to prove the optimal global score on difficult maize pairs?

Separate three outcomes in code and in the report. A **candidate** is a feasible alignment with cost `U`. A **certificate** proves that no cheaper alignment exists. An **exact fallback** obtains the answer from intact WFA2 or checked BiWFA when proof is unavailable. Only the last two outcomes may complete an exact request.

### P2a · Build a diagnostic chain

1. Reuse the [sparse sampler](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/src/bench/adaptive/prescreen/sparse.rs) and [long-pair index](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/src/bench/adaptive/prescreen/reuse/long.rs). Start with forward 21-mers, content sampling near 1/32, 4,096 selected seeds per side and a 4,096-hit budget. Keep the historical experiment replayable. Expose positions through a separate diagnostic path if the existing API only returns summary counts.
2. Verify exact bases at each proposed hit. Begin with keys unique within both intervals. Compare with the existing unmasked approach on development inputs. Use deterministic tie-breaking. Prevent overlapping anchors from claiming the same bases twice. Merge exact collinear overlaps or select disjoint intervals increasing in both coordinates.
3. Record candidate coverage, chain span, largest uncovered interval, diagonal jumps, repeat multiplicity, budget exhaustion and wall time. Compare IDs 9 and 11 with 12 and with the remaining strict panel. Weak evidence, repetitive overload or crossed hits may cause a bypass. Preserve the original pair.
4. Test the cheapest use first. Predict expensive jobs from sequence features and schedule them first, restoring the caller's order. Compare ordinary scheduling, length-only ordering and chain-based ordering at four and ten workers. Include feature computation. This can improve throughput without constraining the alignment itself.

### P2b · Construct a candidate and try to prove it

For each disjoint chain, align the leading, internal and trailing uncovered segments. Include exact anchors once. Concatenate and coalesce the operations, then replay them on the full inputs. Use the resulting cost as the upper bound `U`. Handle empty segments, shifted coordinates and terminal gaps. A forced internal match can exclude every global optimum.

Start with two inexpensive, auditable proofs.

- **Elementary lower bound.** A nonzero length difference `d` requires at least `d + 1` cost. Equal lengths give a lower bound of zero. Accept a validated candidate when it meets this bound. Use the existing [exact reduction](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/src/bench/preprocess/reduce.rs) as a second control and preserve its preconditions. Do not add bounds from subintervals whose boundaries depend on unproven anchors.
- **Bounded decision.** For `U > 0`, an exact search on the original pair that proves no alignment costs at most `U − 1` certifies `U`. A cheaper exact score rejects the candidate. If a checked path is required, recover the corresponding optimal path. A work limit, a timeout or an exhausted heuristic search supplies no such proof. Record how much work this verification adds.

**Optional extension if profiling supports it.** Try an adaptive corridor around the chain on small inputs. Model affine match, insertion and deletion states separately. Compute an exact optimum inside the corridor and consider every possible first transition to an excluded state. Bound each escaping path by the shortest in-corridor prefix to the source state, the transition cost and a valid remaining-cost lower bound. The absolute difference of remaining lengths is a conservative suffix bound even with an open gap. If every escape bound is at least the validated in-corridor cost, the cost is globally optimal. Include boundary rows, edge transitions and all three states. If coverage of exits is uncertain, widen under a fixed work budget or fall back. Document the proof before using this result. A full 100 kb by 100 kb DP matrix is outside the intended experiment.

### P2c · Falsify the shortcut before timing it

**Required counterexample.** Let the query be 21 A bases followed by 21 C bases, and the reference be 21 C bases followed by 21 A bases. The all-substitution path costs **42**. Forcing the unique 21-base A match requires two 21-base gaps and costs **44**. Feed that anchor directly into the candidate builder so sampling cannot remove the test. Verify 42 using [the independent tiny DP](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/tests/common/mod.rs). Under normal operation the exact route must return 42. A separate injected reference failure must surface an explicit error.

- Exhaustively compare all pairs over `{A,C}` through length six, including empty inputs. Lower the diagnostic seed size or inject anchors so the tests exercise the constrained path. Verify accepted candidates, rejected candidates and fallback. Add randomized A/C/G/T cases checked against intact WFA2.
- Include identical sequences, homopolymers, tandem repeats, a misleading unique hit, overlapping seeds, swapped roles, disjoint equal optima, gaps that cross a proposed split, opposing large gaps, no seeds, exhausted hit budgets and one below/at/above each search limit. Exercise `U = 0` without subtraction underflow.
- Force every exit category. Check that any accepted certificate has the optimal score, every returned path replays, and every inconclusive attempt recovers correctly. Track search exhaustion separately from invalid paths or native errors. Keep a minimized reproducer for the first discrepancy.

### P2d · Decide whether to continue

Measure intact WFA2, the strongest applicable prior exact control, scheduling alone, candidate generation alone for diagnostics, and the **complete certified route including recovery**. For path requests compare against a direct `CpuAligner::align` call. Keep development decisions separate by output mode. Report each case's candidate gap `U − optimum`, proof cost, certification rate, fallback count and net milliseconds saved. Only use the reference optimum after routing.

**Acceptance** — No false certificates, score differences, invalid paths or lost IDs. Include the full 16-pair result in the local report alongside the four expensive cases. If proof costs more than the work saved, keep diagnostic chains and any beneficial scheduling change. Leave the research route disabled and continue with the CLI. A precise negative result completes the experiment.

<a id="p3"></a>

## P3 | Deliver a collaborator-facing FASTA command

**First milestone** — A user with the CPU build can give WaveKernel two FASTA files and obtain one ordered TSV row per corresponding record. They can request a checked extended CIGAR without running a benchmark or writing Rust.

### Proposed interface

```sh
cargo build --locked --release --features wfa2
target/release/wavekernel align --help
target/release/wavekernel align --reference B73.fa --query CML247.fa \
  --pairing order --mode global --backend cpu --threads 4 \
  --output scores.tsv
target/release/wavekernel align --reference B73.fa.gz --query CML247.fa.gz \
  --pairing order --mode global --backend cpu --threads 1 \
  --cigar --output paths.tsv
```

**Orientation matters.** In this example B73 is the reference. The historical P6 study used B73 as the query. To reproduce that study's CIGAR orientation, pass the founder as `--reference` and B73 as `--query`. Swapping records preserves the optimum cost and reverses insertion/deletion roles. Tied placements can change.

### Proposed behavior

| Area | First implementation |
|---|---|
| Arguments | Require reference and query paths. Support `--pairing order` explicitly. Use global alignment, CPU, one worker and score-only output as defaults. Reject unsupported modes and zero workers. |
| Pairing | Read record 1 against record 1 and continue in lockstep. Use the first nonempty header token as the external ID and a monotone zero-based `pair_id` as the unique internal key. Names can differ or repeat. Fail on an unmatched trailing record. Never infer all-versus-all or a name join. |
| FASTA | Support multiline sequences, LF/CRLF, lowercase ASCII normalization, plain files and gzip detected by magic bytes. Report non-ACGT symbols, including `N`, with file, record, ID and zero-based base offset. Reject missing IDs, empty files, empty records and truncated gzip streams. Preserve the Rust API's separate support for empty slices. |
| Output | Use UTF-8 TSV. Default to stdout with diagnostics on stderr. For a file, write to a temporary sibling and publish only on full success. Refuse an existing destination and input/output collisions. A failed stdout stream may contain a prefix, so document exit status. |
| Resource limits | Expose `--max-bases` per sequence, initially 100,000, plus a bounded `--batch-size`. Permit explicit larger limits after checked size arithmetic. Bound decompressed bytes, record buffers and the output reorder queue. Reject oversize inputs before alignment. Never silently truncate. |
| Failures | Use exit 0 for complete success, 2 for argument errors and 1 for input, alignment or output failures. Include record context. An interrupted run must leave the destination untouched. |

Use this proposed column order. Include the final `cigar` column only in path mode.

```text
pair_id  query_id  reference_id  query_len  reference_len  cost  query_end  reference_end  cigar
```

Use literal tabs in output. Global end coordinates equal the respective lengths. The score-only path can derive these endpoints directly. Keep timing and run metadata separate from the scientific output. Document that a lower cost is better.

### Implementation map

- Add the subcommand at the [existing dispatcher](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/src/main.rs) and isolate argument parsing, FASTA iteration, bounded execution and TSV writing. Keep `bench`, `demo`, version and help compatible. The [existing panel loader](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/src/panel.rs) validates frozen fixtures and should remain independent.
- Preserve the feature-light default build. Gate the scorer on `wfa2` and provide an actionable message when it is missing. [Cargo.toml](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/Cargo.toml) already has optional `flate2` under `maize`. One option is to enable `dep:flate2` for `wfa2` as well so the commands above cover gzip. If keeping compression separate, document and test the exact feature combination. Use a decoder that supports concatenated gzip members.
- Validate and normalize records once before creating `Pair` values. Hold the owned buffers until the borrowed batch finishes. Reuse [`CpuScorer`](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/src/cpu.rs) for scores. For paths, start with one [`CpuAligner`](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/src/cpu/path.rs) and add a bounded pool with a handle created and reused inside each worker. Respect thread confinement. Avoid nested pools and preserve order. Reject unsupported thread choices clearly during staging.
- Do not run score-only and traceback unconditionally for every CLI pair. Keep internal path validation and the existing rescore when native metadata is absent. Put independent control calls in tests and benchmarks. Record the chosen input, execution and output policies in the usage guide.

### Proposed smoke test after implementation

This fixture exercises different headers, multiline input, normalization, a mismatch and both orientations of a gap. Run from the checkout root after building the command. It uses a temporary directory and validates file output, gzip, record order and malformed-input failure.

```sh
python3 -B - <<'PY'
import csv, gzip, subprocess, tempfile
from pathlib import Path

exe = Path("target/release/wavekernel").resolve()
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    q = root / "q.fa"
    r = root / "r.fa.gz"
    q.write_bytes(b">q0 desc\r\ngt\r\ntac\r\n>q1\nGAC\n>q2\nACGT\n")
    r.write_bytes(gzip.compress(b">r0\nGAC\n>r1\nGTTAC\n>r2\nATGT\n"))
    base = [str(exe), "align", "--query", str(q), "--reference", str(r),
            "--pairing", "order", "--mode", "global", "--backend", "cpu"]
    cols = "pair_id query_id reference_id query_len reference_len cost query_end reference_end".split()
    expected = [
        ["0", "q0", "r0", "5", "3", "3", "5", "3", "1=2I2="],
        ["1", "q1", "r1", "3", "5", "3", "3", "5", "1=2D2="],
        ["2", "q2", "r2", "4", "4", "1", "4", "4", "1=1X2="],
    ]
    for name, args in [("scores", ["--threads", "4"]), ("paths", ["--threads", "1", "--cigar"])]:
        out = root / (name + ".tsv")
        subprocess.run(base + args + ["--output", str(out)], check=True)
        with out.open(newline="") as handle:
            rows = list(csv.reader(handle, delimiter="\t"))
        want = [cols + ["cigar"]] + expected if name == "paths" else [cols] + [x[:-1] for x in expected]
        if rows != want:
            raise SystemExit(f"{name} mismatch: {rows!r}")
    for i, bad in enumerate([b">bad\nAGN\n>q1\nGAC\n>q2\nACGT\n", b">only\nGAC\n"]):
        q.write_bytes(bad)
        dest = root / f"bad{i}.tsv"
        p = subprocess.run(base + ["--output", str(dest)], capture_output=True)
        if p.returncode != 1 or not p.stderr or dest.exists():
            raise SystemExit(f"invalid failure behavior for case {i}")
    print("CLI smoke passed")
PY
```

**Acceptance** — Add permanent integration tests for these fixtures, repeated IDs, corrupt gzip, missing files, truncated records, destination collisions, stdout errors, small batch boundaries, long headers, exactly 100,000 and 100,001 bases, and stable output across workers. Cross-check the 50 Epic 5 synthetic cases and available development pairs against direct library calls. Stream a repeated input substantially larger than one batch and report memory plateau and throughput. Add a short README recipe and a sample TSV that a collaborator can inspect immediately.


<a id="p4"></a>

## P4 | Compare equivalent work across alignment tools

**Question** — What does the collaborator gain or pay for by using WaveKernel, including input parsing, checking and output? Build one driver that feeds the same ordered, hashed pairs to each implementation and records a compatibility verdict before comparing time.

| Comparator | Role | Checks before including a timing |
|---|---|---|
| Intact WFA2 through `CpuScorer` | Mandatory score control | Same release build, worker count, cost model and no heuristic cutoff |
| Checked BiWFA through `CpuAligner` | Mandatory path control | Same output and validation requirements. Include any native metadata recheck |
| Direct native WFA2 / BiWFA | Wrapper overhead | Match the pinned library revision and configuration. Separate native compute from conversion, checks and serialization |
| KSW2 and Parasail | Optional external CPU comparisons | Identify a compatible implementation on the available machine. Verify fixed endpoints, penalty conventions, integer width, saturation, banding and early termination |
| minimap2 | Practical mapping comparison | Report mapped fraction, strand, primary/secondary handling, spans, coverage and timing separately. A mapping may cover only part of the intervals |
| WFA-GPU | Future same-host comparison | Defer to WK27 until NVIDIA hardware is available. No cross-host speedup ratios |

### Implementation and minimum matrix

1. Add an adapter interface with tool version, build flags, command, input digest, worker count, objective, output type, support status, stage timings and reason for each exclusion. Verify installed versions and mode semantics before selecting flags. Optional tools may be unavailable. Continue with the native controls and produce an actionable compatibility report.
2. Use known-answer tests before larger inputs. Identical sequences cost 0, one substitution costs 1, and one- and three-base gaps cost 2 and 4. Test leading, internal and trailing gaps in both directions. Include a long case with a trusted cost above 32,767 to detect saturation. A sign inversion alone cannot fix different scoring objectives.
3. Start with one worker on the 50 synthetic long pairs, the 16 strict maize pairs and eight shorter diagnostics. Run affordable, comparable cases with four and ten workers. Report the oversize diagnostic and a small optional 250 kb / 500 kb / 1 Mb feasibility sample separately. Use preflight memory and time estimates before launching any quadratic reference.
4. Time three scopes separately. Measure the in-memory API, a fresh command through completed file output, and sustained streaming through multiple batches. Separate score-only from checked traceback and uncompressed from compressed input. For mapping, include index build once and report the reuse assumption.
5. Report median, p95, peak RSS, pairs/s, total input bases/s, failure counts, and absolute milliseconds saved. Retain timeouts, unsupported modes and partial mappings as distinct outcomes. Verify all comparable scores and replay paths outside the timed block. Include checks required by the public API inside its timing.

**Acceptance** — The driver reproduces the CPU controls from one documented command, rejects a deliberately incompatible scorer and can replay a compact results file offline. An absent external tool appears as untested. Describe exactly what each comparison supports.

<a id="p5"></a>

## P5 | Validate on independent maize intervals

**Run now on development data.** Pass the 16 strict and eight short pairs through the CLI in historical orientation and compare with the stored cost vector. Evaluate the four oversize partners separately with an explicit higher limit. If the collaborator supplies their own sequences, document how they selected endpoints, strand and expected output. Keep their data local and their results separate from the frozen maize experiment.

**Prepare now, launch conditionally.** Reserve a fresh performance test for a candidate that clears correctness and shows a repeatable whole-batch improvement on development data. If the goal is solely to validate the baseline CLI on independent material, specify that as a separate feasibility study. Do not spend evaluation loci to continue tuning the existing 21-mer thresholds.

### Sampling and reservation ledger

1. Extend [the prior exclusions](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/tools/wk_long_panel.py). Its `exclusions()` incorporates earlier studies through Epic 4. Explicitly add **all 28 Epic 5 P6 pairs**, including both flanked assembly spans, plus any subsequent selections. Merge nested, touching and overlapping ranges. Exclude swapped and jointly reverse-complemented copies. Verify with a second sorted interval sweep.
2. Keep chr1–4 for development. Use remaining eligible regions on chr5–6 only for the frozen evaluation. Leave chr7–10 reserved. Do not assume an entire chromosome is unused. First test the new sampler and interruption handling with synthetic coordinates or development data.
3. Reuse the assembly, collinear-block and exterior 31-mer checks in [P6](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P6-maize.md). Use fresh deterministic ordering, zero-based half-open interiors, common orientation and no scoring of exterior anchors. Record source hashes, coordinates, lengths, strand, founder, both sequence digests and every exclusion reason. Keep interior sequence intact.
4. Propose up to **64 mixed pairs first**, without choosing by internal event, score or time. For comparability, keep the primary B73 length at 100,000 and the partner at ≤100,000. In P6 that ceiling excluded 202 of 432 intact nominations. Report this selection effect. Retain independent shorter-query and oversize diagnostics when inventory permits.
5. Separately seek up to **16 disjoint pairs per challenge** for large length differences, repeat-rich interiors and opposing changes. Freeze thresholds, evidence sources, tie order and overlap rules using development data first. Use annotation or independent block evidence for challenge nomination. Keep labels inferred from the evaluated CIGAR descriptive. Report shortfalls rather than filling quotas from used panels.
6. Before the first evaluation score, freeze the inclusion algorithm, salt, prior ledger, quotas, ordered input hashes, binary, policies, timing plan and budgets. Mark the panel consumed at first scoring, including an interrupted launch. Reuse the identical frozen panel for round B. A policy redesigned after seeing those results needs fresh confirmation.

**Biological checks** — Include known synthetic insertions, deletions, substitutions and compensating events. Use the planted edit cost as an upper bound. Verify the optimum independently and allow alternative optimal placements in repeats. For a small set of real cases inspect flanking support and placement ambiguity with the collaborator. Report by founder and stratum. Distinguish path validity from biological event validation. Avoid founder-level performance rankings from small unbalanced groups.

**Acceptance** — The ledger accounts for every nomination. No overlap or duplicate survives. A replay reproduces selection and score checks. Report the actual sample size, output validity, latency distribution, recovery and total wall time. If the candidate did not qualify, deliver tested development tooling and a clearly unlaunched confirmation plan.

<a id="p6"></a>

## P6 | Determine which work belongs on Metal

Begin with the existing [ordinary and tiled experiments](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/P5-metal.md) and [tiled worker](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/src/gpu/excess/chunks/long.rs). At 100 kb, the ordinary shader's tested limit was **288 total cost**. The tiled experiment used **640 excess cost**. The two limits answer different questions.

For 64 selected long-gap pairs the previous medians were 526.32 ms for intact WFA2, 28.57 ms for capped CPU and 27.36 ms for tiled Metal. The tiled p95 was 42.59 ms versus 33.13 ms for capped CPU. Use the strongest eligible CPU method as the principal control.

1. **Count the available work.** Use P1/P2 traces to summarize independent segment counts, lengths, predicted dispatch sizes and the largest job per batch. Count how often a certified answer is possible. For proposed anchor segments, keep the full proof and fallback cost in the caller's total. If there are few independent jobs, measure across pairs before implementing a new kernel.
2. **Measure existing kernels first.** Test 1, 8, 32, 64 and 128 eligible tasks where available. Separate naturally distinct inputs, repeated synthetic scaling and whole caller batches. Check device limits, chunk boundaries, memory estimates, packed offsets, partial workgroups and pooled buffer reuse. Compare results against intact CPU scores.
3. **Change one component per comparison.** Try grouping by predicted work, reducing queue waits, reusing buffers and overlapping independent CPU jobs with device work. Measure packing, upload, submission, waiting, download, recovery, reordering and complete wall time. Include a CPU-only arm with the same scheduling and worker budget. Avoid counting overlapped stages twice.
4. **Consider GPU seed processing only after profiling.** Estimate the maximum batch time saved if extraction and chaining were free. If the removable fraction cannot meet the decision threshold, record that calculation and stop. Otherwise validate exact hit keys, positions, repeated-hit handling and deterministic chain selection on adversarial fixtures.
5. **Exercise failures.** Test over-limit scores, hit-budget exhaustion, device errors and malformed readbacks. Preserve raw statuses, count all CPU recoveries and propagate genuine errors. No candidate may escape verification because its segments completed on the device.

**Acceptance** — Record whether the complete path wins against the strongest applicable CPU, how much of the batch benefits and where time is lost. Keep experimental dispatch opt-in. Follow the [WK21 hardware protocol](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-3/WK21.md) before recommending Metal. A compile or host-side check establishes no device timing.

## Measurement rules and decision record

Use the [Epic 5 comparison rules](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/epic-5/wavekernel-100kb-handoff.md#shared-measurement-and-decision-rules) for continuity. Development pilots, correctness tests and CLI implementation can proceed without rested hardware measurements.

- **Match the work.** Supply identical ordered inputs, output obligations and worker budgets. Keep validation, certification and recovery required for a returned answer in the measured call. Keep the independent oracle and diagnostic counters outside. Never select a route using the reference cost, completed path, future status or locus ID.
- **Qualifying CPU runs.** Use the same release binary in fresh processes A and B on AC power, with low-power mode off. Keep the M5 awake and idle for five minutes after builds, tests or a prior run before each launch. Record `WK_RESTED=1` only with actual operator attestation. Label other measurements development. For Metal also run WK21's three independent initial/sustained control launches.
- **Paired comparison.** In each round take two checked warmups per arm and ten matched timed trials. Predeclare the order, rotate every two trials and reverse on odd trials. Retain all measurements. Calculate `r = control_time / candidate_time` for each pair. A win requires `r > 1.05`, a loss `r < 1/1.05`. Require ≥8/10 wins against **each** required control in **each** round to recommend a speedup. Apply the reciprocal rule to losses. Other complete results are inconclusive. Incomplete or unstable evidence remains unconfirmed.
- **Summaries.** Report paired median ratios, median paired time saved, per-arm medians and nearest-rank p95, which is the maximum of ten. Separate cold setup, throughput, peak child RSS and device allocations. Count distinct loci, timed calls, bypasses, failed predictions, certifications, restarts, wrong answers and incomplete jobs independently.
- **Resources.** Begin isolated development checks with the prior 60-second single-pair watchdog and 1 GiB child peak RSS acceptance threshold. These are study budgets. A post-exit RSS check cannot enforce a hard memory limit. Estimate input, pool, traceback, queued output and device storage before scaling. Set new batch budgets using measured pilot times. The prior four-arm study projected roughly 974 seconds for 64 similar pairs per round, before challenges or rest. Avoid reusing its 600-second worker timeout blindly.
- **Failure handling.** Stop the affected experiment on a correctness failure, preserve the smallest failing input, and keep independent work moving. A watchdog termination yields no accepted cost. On excessive memory or device pressure, reduce only the development workload and report the change. Preserve a frozen evaluation exactly.
- **Reproducibility.** Record Git revision and patch digest, lockfile and binary hashes, compiler, dependencies, hardware, power, worker settings, input digests, seeds, command, timing units, raw trials, stage counts and error logs. Replay compact data without Metal or external bases. Require raw operations and bases for a CIGAR replay. Test missing trials, reordered IDs, changed hashes, invalid statuses, truncated operations, wrong units and lost recovery records.


## Finish and report back

Use the repository's existing organization. Suggested locations are `docs/handoffs/epic-6/` for short reports and compact evidence, `tools/` for standard-library replay and tests, and `runs/` and `data/` for ignored raw outputs and input caches. Update [the handoff index](https://github.com/maize-genetics/wavekernel/blob/567b75f7096edd1900fcb6b2265b46e1aef55544/docs/handoffs/README.md) with links to Epic 5 and Epic 6, and update the README with the new command. Keep historical evidence and frozen source checks intact. Add a CPU-only CI check for the CLI fixture and compact replay.

Run the baseline checks again, plus the new tests with default, CPU-only and GPU-enabled builds where supported. The following commands exist at the reviewed revision. Record any missing native dependency or hardware explicitly.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-features --all-targets -- -D warnings
cargo test --locked
cargo test --locked --release --features wfa2 --lib --test reference
cargo test --locked --release --features wfa2 --example wk_long
git diff --check
```

On the M5 with Metal access, add these device checks before making a GPU claim.

```sh
cargo test --locked --release --features gpu --test gpu_batch -- --nocapture
cargo test --locked --release --features gpu --test gpu_score -- --nocapture
cargo test --locked --release --all-features --test parity -- --nocapture
```

Return a concise report with the following items.

- A copyable collaborator command and one row of verified output, including which sequence is the reference.
- A P1–P6 status table with links to changed code, tests, reports and replay commands. Distinguish implemented, development tested, independently confirmed, inconclusive and untested.
- The dominant cost components for each slow locus, plus any benefit from scheduling, candidate generation and certification after overhead.
- One recommendation each for score-only CPU use, full paths, long-sequence acceleration and Metal. Name the evidence that would change each recommendation.
- All failed, deferred or unavailable checks, the exact state of the evaluation ledger and the next reproducible command.

**Successful outcome** — A collaborator can obtain a verified 100 kb global alignment through a documented CPU command. The team can explain the main source of runtime variation and can reproduce the evidence behind the next performance decision. A GPU speedup is optional.

---

<a id="audit"></a>

## Appendix | Reproduce the P1 opportunity estimate

Run this read-only block from the WaveKernel root with Python 3.9 or later. It checks the published Epic 5 records against their reviewed file hashes, joins all 28 loci, computes which strict pairs were within the experimental length and excess limits, and recalculates the matched timing ratios. It uses no assemblies, GPU, native build or network. It complements the repository's full replay and cannot check CIGAR bases.

```sh
python3 -B - <<'PY'
import csv, hashlib, io, json
from pathlib import Path
from statistics import median

root = Path("docs/handoffs/epic-5")
pins = {
    "P6-maize.jsonl": "b0710a3fd0d3b36e6602a908ad6f769f827a174205da3d54b2d70c9e8f2348f2",
    "P6-comparison.jsonl": "27b35cb2daf9f4e987b2e5936d06483ae57a47d7bff107c1fb216d3be7075605",
    "P6-development/manifest.tsv": "176b2b4e123cdf82f3b474789182fbe906da47830fd12d36c5ffbe7fb57fe971",
}

def require(ok, message):
    if not ok:
        raise SystemExit(message)

def read(name):
    raw = (root / name).read_bytes()
    require(hashlib.sha256(raw).hexdigest() == pins[name], f"Inspect changed evidence: {name}")
    return raw

def records(name):
    *lines, seal = read(name).splitlines(keepends=True)
    require(hashlib.sha256(b"".join(lines)).hexdigest() == json.loads(seal)["sha256"], name)
    return [json.loads(line) for line in lines[1:]]

manifest = read("P6-development/manifest.tsv").decode()
loci = list(csv.DictReader(io.StringIO(manifest), delimiter="\t"))
runs = records("P6-maize.jsonl")
require(len(loci) == len(runs) == 28, "Unexpected panel size")
groups = {"strict": [], "short": [], "oversize": []}
for i, (loc, run) in enumerate(zip(loci, runs)):
    row, = run["rows"]
    path = row["path"]
    q, c = (int(loc[s+"1"]) - int(loc[s+"0"]) for s in ("q", "c"))
    require(i == int(loc["id"]) == row["id"], "ID or order")
    require(row["unit"] == "ns" and row["status"] == "complete", "Unit or status")
    require(all(row[k] == loc[k] for k in ("query_sha256", "candidate_sha256")), "Digest")
    require((q, c) == (path["query_end"], path["candidate_end"]), "Endpoints")
    require(row["cost"] == row["path_cost"], "Path cost")
    d = abs(q-c)
    excess = row["cost"] - d
    eligible = max(q, c) <= 100000 and 2000 <= d <= 10000
    groups[loc["cell"]].append((i, row["cost"], row["score"], row["owned"], eligible, excess))

strict = groups["strict"]
require([len(g) for g in groups.values()] == [16, 8, 4], "Strata")
slow = sorted(strict, key=lambda r: -r[2])[:4]
in_range = [r for r in strict if r[4]]
within_cap = [r for r in in_range if r[5] <= 640]
total = sum(r[2] for r in strict)
print("strict score sum, seconds", round(total / 1e9, 6))
print("slowest IDs", [r[0] for r in slow])
print("their share, percent", round(100 * sum(r[2] for r in slow) / total, 4))
print("length eligible", [r[0] for r in in_range])
print("also within cap", [r[0] for r in within_cap])
print("within-cap share, percent", round(100 * sum(r[2] for r in within_cap) / total, 4))

for run in records("P6-comparison.jsonl"):
    header, *trials = run["rows"]
    group = header["mode"].split("-")[-1]
    require(header["oracle"] == [[r[0], r[1]] for r in groups[group]], "Oracle")
    require(len({r["results_sha256"] for r in trials}) == 1, "Different result hashes")
    times = {}
    for arm in header["arms"]:
        rows = [r for r in trials if r["arm"] == arm and 2 <= r["trial"] < 12]
        require(sorted(r["trial"] for r in rows) == list(range(2, 12)), "Trial schedule")
        times[arm] = {r["trial"]: r["elapsed"][0] for r in rows}
    for arm, t in times.items():
        ratios = [times["plain"][i] / t[i] for i in range(2, 12)]
        print(group, arm, "median ms", round(median(t.values()) / 1e6, 3),
              "paired ratio", round(median(ratios), 4), "wins", sum(x > 1.05 for x in ratios))
PY
```

Expected checkpoints for the reviewed files are **4.791181 seconds**, slowest IDs **11, 9, 6, 10**, **99.1038%** of summed score time, and only ID **12** within both limits at **0.8751%**. The strict unmasked screen has a median paired ratio of **1.0089×** and zero wins above 1.05×. These are retrospective calculations. Routing at runtime cannot use the eventual optimal cost.
