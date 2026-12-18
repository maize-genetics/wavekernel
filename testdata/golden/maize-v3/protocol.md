# Maize-v3: constructed candidate groups

One JSON line per B73 locus in `panel/<split>.jsonl`. `version=3`,
`mixture=constructed`. Use only development for tuning. Keep the intermediate
evaluation split closed until methods and weights are fixed, and reserve
confirmation for WK29. No candidate trace, verified duplicates, independently
verified structural variants or ancestry truth are supplied.

## Reading a group

- `query` is both the query and locus ID: `B73v5:chrom:start:1000`. `partner`
  is another query ID in this file. Partners are reciprocal; use the pair
  as the sampling unit. The partner supplies negatives, not extra queries
  to append to a batch.
- For each `windows` entry (150 then 1000), take `sequences.B73.bases` as
  query. Iterate **this row's** `candidates` in order. Split each `id` at
  `@` into `founder` and `source_locus`; look up that source row **in this
  split**, at the same `bp`, then `sequences[founder].bases`. `same_locus`
  points to `query`, `matched_negative` to `partner`. IDs and order are
  shared across both windows. A comparison key is `(query, bp, id)`.
  Do not deduplicate equal strings or append unlisted negatives.
- Forward strand only; `chrom` maps to FASTA `chrN`, summary `N`, EDTA
  `B73_chrN`. `span` is zero-based half-open, excluding anchors. `bp` is
  B73 length, `length` is actual sequence length, `sha256` hashes uppercase
  ASCII `bases`. `anchors` are outer left, inner left, inner right, outer
  right in B73 coordinate order. `blocks[founder]` gives founder block
  start, exclusive end and Dryad block ID (WK03 prefixes the latter with
  `founder:chrN:` for CML247/Oh43).
- `annotations` contains the first qualifying EDTA `[start,end,type]`
  per B73 label in source order. Ignore target-site duplications. One
  feature covering ≥80% gives `repeat_rich`; an endpoint strictly inside
  the window for a type ending in `transposon`, `helitron` or `LINE_element`
  gives `te_boundary`. Labels may overlap and are recomputed per window.
  Neither establishes a structural difference or duplicate.

## Selection before scoring

1. Verify the original WK03 and WK16 panels and the local source pins
   ([sources](panel/sources.tsv)). Split first: chromosomes 1–4 development,
   5–6 evaluation, 7–8 confirmation. WK03's summary reader also checks
   CML247/Oh43 members on chromosomes 9–10; no loci from them enter v3.
   Exclude **all** prior primary, challenge, partner and WK16 outer spans
   in every shared assembly, with their 31 bp anchors. Earlier experiments
   used other loci on these chromosomes.
2. Use the WK03 ranked 2,048-start prefix per 1 kb chromosome and the
   WK16 B73/B97/Ki11 [extraction rules](../maize-v2/protocol.md). Use only
   B73 grid hits (unique forward exterior flanks genome-wide). Require
   collinear `alignable_region` coverage including anchors for each founder;
   use WK03 nomination for CML247 and Oh43, rejecting insertion cases.
   Convert 1-based closed summaries to zero-based half-open. Search each
   founder's block for the same four B73 31-mers (one exact forward hit
   each, no reverse hits). The B73 inner start is outer start + 425.
   Require ordered, non-overlapping anchors and nonempty nested ACGT
   interiors. Keep natural lengths. Founder uniqueness is block-local.
3. In ranked order match each eligible locus to the earliest compatible
   waiting locus on its chromosome. For **each** length L and founder, the
   spread across both B73 and both founder interiors must be ≤ floor(L/20)
   in length and ≤ 1/20 in GC fraction. Reject overlapping outer spans
   including anchors in any assembly, including conflicts in the waiting
   list after committing a pair. Emit waiting locus then new locus. Stop
   at six pairs per chromosome; record any shortfall, never pad.
   [Exclusions](panel/exclusions.tsv) count the first failure or final
   status per prefix entry (`old_panel` is early WK03 B73 rejection;
   `prior_overlap` is the later all-assembly check).
4. Include all four same-locus founders. At zero-based within-chromosome
   ordinal `i`, add `(0,1,2,4)[i % 4]` partner candidates. Take the lowest
   SHA-256 keys of ASCII `wk24:<query>:<id>` among partner candidates,
   then order the entire group by the same key. This equal weighting of
   four fan-outs is a control, not a deployment estimate. No scores,
   sequence equality, class labels, device limits or timings enter selection.

`panel/SHA256SUMS` covers only pre-scoring generated inputs. The separate
`development-oracle.jsonl` follows manifest order, one line per `(query,bp)`.
`ids` and `costs` are parallel arrays; `winners` contains **all** IDs
at `minimum` in input order. Only 1 kb defines the full-window answer.
See [WK24](../../../docs/handoffs/epic-3/WK24.md) for reproduction and lock hashes.
