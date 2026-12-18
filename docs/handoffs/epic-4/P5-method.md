# Epic 4 P5 · What excess-cost alignment contributes

**The evidence supports an engineering result, not a new distance or a
priority claim.** WaveKernel changes the order in which it explores an
affine alignment. On the tested M5, changing the scorer for just 10 of
2,048 pairs sped up the whole mixed maize batch. That does not guarantee
a gain on each pair: even one excess layer can take quadratic work.

## Prior work

Here `m ≤ n`, `d = n − m`, and `s` is the optimum **under each row's own
model**. Global means both ends are fixed and terminal gaps are charged.
Affine means a gap of length `r > 0` costs `o + r·g`. Space is working
storage for one alignment, not measured process RSS.

| Method and primary source | Model and output | What controls work and space | Treatment of long gaps and parallelism |
|---|---|---|---|
| [Wu, Manber, Myers & Miller (1990), §§2–3, FP recurrence](https://publications.mpi-cbg.de/Wu_1990_6334.pdf) | Exact global unit indels, **no** substitution edge; distance, with divide-and-conquer script variant | `P = (s − d)/2` deletions; `O(n(P+1))` time, linear space | Compressed distance and ordered CPU diagonal sweeps. A subsequence can have `P=0` despite many gaps. |
| [Papamichail & Papamichail (2009), Fig. 2, Lemma 2, Theorem 2](https://pmc.ncbi.nlm.nih.gov/articles/PMC2648743/) | Exact global Levenshtein score; substitutions and individual indels cost 1 | `O((s−d)·min(m,s) + m+n)` time, linear space for fixed alphabet | Indels toward/away from the target diagonal cost 0/2, mirrored across it. CPU dominance lists and lookahead tables; no affine open. |
| [Daily et al. (2016), Eqs. 2–5, Algorithm 4](https://eecs.wsu.edu/~ananth/papers/Daily_ICPP16.pdf) | Exact affine DP score, global variant here; separate local and semi-global boundaries | Full matrix work; `O(m/p + p)` per column for `p` SIMD lanes, linear rolling score storage | CPU parallel prefix scan propagates gap **scores** down a column, including extension penalties. No reduction in columns for long gaps. |
| [WFA, Marco-Sola et al. (2021), Eq. 2, Algorithms 1–3](https://pmc.ncbi.nlm.nih.gov/articles/PMC8355039/) | Exact global affine score and path; exclude WFA-Adapt | `O(ns)` time for positive `s` and fixed penalties; `O(s²)` stored history for traceback, `O(s)` live offsets suffice for score only | Long gaps raise total `s`. Independent diagonals within a score enable CPU vectorization. |
| [Akulov & Groot Koerkamp (2022), “Multiple variants” and “Affine costs”](https://curiouscoding.nl/posts/alignment-scores-transform/) | Global path-preserving potential, including affine gaps; not a separate traceback algorithm | Constant-size cost transformation; time and memory depend on the solver and transformed score | “Free insertions” shifts extension cost into deletions while preserving the opening surcharge. Discusses WFA; does not specify this tiled scan. |
| [BiWFA, Marco-Sola et al. (2023), Eqs. 1–2, Algorithm 1](https://pmc.ncbi.nlm.nih.gov/articles/PMC9940620/) | Exact global affine alignment including path | `O(ns)` time, `O(s)` space for fixed penalties | CPU forward/reverse fronts split at a score-balanced overlap, accounting for a shared gap open. Still pays for gap length in `s`. |
| [WFA-GPU, Aguado-Puig et al. (2023), Eq. 1, §§2.3.1–6](https://pmc.ncbi.nlm.nih.gov/articles/PMC10697739/) | Exact global affine distance or CIGAR; approximate banding is separate | Total-score fronts, `O(ns+s²)` work; pooled per-block budgets, rolling offsets and compressed trace history if requested | CUDA blocks cooperate within and across pairs. Oversized alignments go to CPU WFA; long gaps still consume score budget. |
| [A\*PA, Groot Koerkamp & Ivanov (2024), §§1.2.3, 2.7, Supplement A](https://pmc.ncbi.nlm.nih.gov/articles/PMC10932610/) | Exact global unit edit alignment with traceback | Expanded states and seed matches; stores search frontier, distances and heuristic data | CPU search uses length differences as lower bounds between matches, not affine layer numbers. Links Wu and Papamichail to diagonal transitions. |
| [WFA+Singletrack, López-Villellas et al. (2026), Algorithm 1, §5](https://pmc.ncbi.nlm.nih.gov/articles/PMC13171181/) | Exact global affine or dual-affine path without heuristics | CPU WFA retains `O(s²)` match history, cycles gap fronts; linear traceback time | Saves history, not total-score layers. Dual affine can change long-gap penalties; that would change our contract. |
| [WaveKernel scalar](../../../src/cpu/excess.rs) and [test-only tiled scan](../../../src/gpu/excess.wgsl) | Exact global score only, `o=g=1`, substitution 1 | `s−d` positive layers unless shortcut, width and match work below; six CPU or seven GPU rows | Rayon across pairs; Metal scans insertion **offsets** within a pair. Valid cap misses retry intact on CPU. |

This is a targeted comparison, not an exhaustive priority search. The
[later GPU discussion (§7.2)](https://ddd.uab.cat/pub/tesis/2026/hdl_10803_698616/qap1de1.pdf)
also distinguishes workload-dependent parallelism from a general GPU win.
No published timing above serves as a WaveKernel control.

## Established equivalence

Orient the shorter string first. After consuming `i,j` bases let `k=j−i`.
Replace each edge cost `c` by `c−Δk`. These changes telescope: a prefix
of cost `C` now costs `t=C−k`, and **every** complete path ends at `k=d`.
Thus the minimum is `e=s−d` and adding `d` restores the exact global score,
including ties. This is the 2022 potential `φ(i,j)=i·ΔD+j·ΔI` with
`ΔD=+1, ΔI=−1`, applied to every affine state. It need not preserve a
choice between different endpoints.

Matches/substitutions stay 0/1. Inserting from the longer string costs
`2−1=1` then `1−1=0`; deleting from the shorter costs `2+1=3` then
`1+1=2`. Equivalently, excess counts substitutions, gap opens and twice
the number of deleted bases. A single pure insertion has excess **1**,
not 0. Length alone specifies neither the gap count nor its position.

In WFA Eq. 2 substitute `C=t+k` and convert the stored horizontal offset
`j` to `i=j−k`. For example, insertion continuation at `(C−1,k−1)`
has the **same** `t`. With `M` closed, `I,D` open, and `extend` consuming
only equal in-bounds bases on diagonal `k`, the recurrence becomes:

```text
I[t,k] = max(M[t−1,k−1], I[t,k−1])
D[t,k] = 1 + max(M[t−3,k+1], D[t−2,k+1])
M[t,k] = extend(k, max(1 + M[t−1,k], I[t,k], D[t,k]))
```

Initialize `M[0,0]` to the common prefix; missing states are `−∞`
(the code keeps `−1` unreachable even after increment). Increasing `k`
computes `I` as the prefix maximum of the previous row shifted right.
Zero-cost continuation cannot cycle. Within a state and diagonal, a
farther `i` dominates: paid moves preserve order and a nearer match run
either stops first or reaches the farther start and shares its suffix.

The [scalar endpoint proof](../epic-3/02-exact-alignment/P1C-excess-wavefront.md#why-this-is-exact)
allows paid oversteps but no out-of-range matches. At the first boundary
`(m,j)`, a path reaching `(m+r,n+r)` still needs `n−j` net insertions.
Finishing directly costs no more, including any necessary open; the
other boundary is symmetric. Thus the first `M[t,d] ≥ m` cannot underprice
a legal path, and dominance ensures it cannot miss a cheaper one.
If the shorter string is a prefix of the longer one (including empty),
return 0 for equal lengths or `d+1` otherwise, subject to the inclusive cap.

## Work, not just layers

Substitute across the shared length and append any terminal gap:
`B=m+[d>0]` suffices, so the sweep terminates. For a capped attempt
replace `B` by `min(B,cap)`; exhaustion is not a score. Each deletion
costs at least two excess units, including those needed to return from
above `d`. The scalar loop visits `−⌊t/2⌋ … d+⌊B/2⌋` inclusive, hence
`w(t)=1+d+⌊B/2⌋+⌊t/2⌋` cells per positive layer through `T=min(e,B)`.
The CPU allocates four closed and two deletion rows, each
`d+2⌊B/2⌋+3` i32s including guards. In increasing order the `t−2`
deletion at `k+1` is read before overwrite.

Outside the prefix shortcut, time is `O(n + Σw(t) + L)` for `L`
successful match steps. On a reachable diagonal, the next layer advances
at least one via substitution, so successful extensions across layers
total at most `m` per diagonal. This gives `O(n²)` worst-case time and
`O(n)` space, **not** an `O(ne)` time guarantee.

**Counterexample.** Compare `A^m` with `C A^(m+d−1)` for `m,d>0`.
One leading gap suffices. At `t=1`, each `k=1…d` starts at `i=0` and
matches all `m` bases: at least `md` successful steps. Move the C to the
end and the prefix shortcut takes `m` matches with no row sweep. Both
scores are `d+1`. The [counter test](../../../src/cpu/excess/p3.rs) checks
both against WFA2 at `m=d=2,000`, including ≥4 million matches in the
first case. These are constructed inputs, not timings.

Metal assigns one 256-lane group per pair. Each layer takes
`ceil(w(t)/256)` sequential tiles. A tile carries the previous maximum
into lane zero and doubles scan distance eight times: `O(p log p)` lane
work and `O(log p)` scan depth for `p` lanes, plus match extension.
There are ten explicit workgroup barriers per tile (eight steps and two
around the carry read), a storage barrier and uniform completion load
per layer, plus setup. Separate deletion output avoids parallel overwrite.
At excess cap 640 the fixed seven-row pitch of 10,643 costs 298,004 bytes
per job, plus 2,112 workgroup bytes. Tile counts are not GPU timings.

## Measured engineering results

- [P1 rested mixed panel](../evidence/epic4-p1-confirm.tsv): same ordered
  2,048 pairs, ten workers, [WFA2 2.3.5](../../../src/cpu.rs) end-to-end
  score only, identical penalties, no heuristic, one native thread per
  worker. `Excess2000` routed 41 jobs versus 31 for `Excess6001`, using
  WFA2 elsewhere. Median paired whole-call speedups in A / B were
  **2.731× / 2.735× vs plain WFA2** and **1.111× / 1.117× vs 6,001 bp**
  (8/10 and 9/10 wins over the latter). Four workers also qualified.
  New loci, same assemblies; no claim about other populations.
- [P1 mixed IDs](P1-cpu-cutoff.md#reservation--18-december-2026) 792 and 1615
  had `(d,e)=(5936,4)` and `(5917,443)`. With [shorter lengths](../../../testdata/golden/p1-gaps/manifest.tsv)
  4,000 and 3,953, the formula predicts 31,752 and 3,546,547 scalar
  updates. These are derived counts, not per-job confirmation timings.
- [P3 diagnostics](P3-cpu-profile.md) counted 53,287,946 updates and 16,116,478
  successful non-prefix matches on **53 development targets**. Scratch
  and band changes were inconclusive for mixed speed. [P2 Metal](P2-metal-scaling.md)
  lost on 35 mixed targets, won on 64 enriched and was inconclusive on
  64 pooled targets. No confirmed Metal crossover or whole-batch win.

## Verification

Base `4d5deb1`, 18 December 2026. [Appendix](00-brief.md#appendix--commands-available-at-the-reviewed-revision)
checks 1–4 passed (Cargo offline; Metal required device access). The first command
below needs no bases or GPU. Replays require the existing ignored archives.
No new loci, timing launches, policy changes or optional legacy pilots.

```sh
cargo test --locked --offline --release --features wfa2 --lib one_excess_layer
cargo fmt --all -- --check
cargo clippy --locked --offline --release --all-features --lib --tests --examples -- -D warnings
python3 -B -m unittest discover -s tools -p 'test_p[123].py'
python3 -B tools/p1.py replay runs/epic4-p1-confirm-20261218
python3 -B tools/p2.py replay runs/epic4-p2-dev-20261218
python3 -B tools/p3.py replay runs/epic4-p3-matched-20261218
```

| Epic 4 item | Status as of P5 |
|---|---|
| [P1 cutoff](P1-cpu-cutoff.md) | Independently confirmed on M5 mixed maize at four and ten workers. |
| [P2 tiled Metal](P2-metal-scaling.md) | Tested on development data; regressed on 35 mixed targets. Independent confirmation untested. |
| [P3 CPU variants](P3-cpu-profile.md) | Tested on development data; inconclusive for mixed speed. |
| [P4 Rust policies](P4-rust-api.md) | Implemented and parity-tested on development data. |
| P5 method | Comparison and counterexample complete; relative timing on repeats untested. |

## Contribution and open question

WaveKernel implements a score-only affine wavefront with an ordered
insertion scan and demonstrates a repeatable benefit from length-only CPU
routing on mixed M5 maize. Keep [the explicit ten-worker policy](P4-rust-api.md)
for that workload and plain WFA2 as default. Akulov & Groot Koerkamp
already give the potential, and WFA supplies the recurrence; priority
for the particular implementation remains unresolved. The smallest
useful follow-up is to time the two constructed cases above against
score-only WFA2 in paired trials at fixed worker count and batch size,
checking every score. A loss only on the leading-C
case would limit advice for repetitive inputs; it would not overturn P1
or justify a new cutoff without fresh mixed confirmation.
