# WK16 maize-v2: pre-scoring lock

Use only the pinned B73 v5, B97 v1 and Ki11 v1 NAM assemblies, Dryad
265581 summaries, B73 EDTA and WK03 ranked flank cache. Verify the old
panel, but never select its primary, challenge or decoy spans including
31 bp anchors. No chromosome 9 or 10. Split by **new loci**: chromosomes
1–4 for performance only and 5–8 for evaluation only. Other loci on
these chromosomes have been seen; this is not a chromosome holdout.
No scores, backend limits or times in selection. No tuning on either set.

For each chromosome visit the 2,048 previously hash-ranked B73 1 kb
starts in WK03 order. Ignore old founder hits. Require globally unique
forward B73 exterior anchors and no ambiguous bases. Check each Dryad
summary for continuous coverage on both axes up to the FASTA lengths.
Convert 1-based closed to zero-based half-open coordinates; N, chrN and
B73_chrN identify the same numbered chromosome. Require one collinear
alignable block per founder containing the entire B73 span. In its
founder interval require a single exact forward hit and no reverse hit
for each of four exterior B73 31-mers: the pair for the 1 kb window
and the pair for its centered 150 bp window (offset 425). Require the
same local uniqueness in the B73 block. This is block-local evidence,
not a claim of genome-wide founder uniqueness. Require nested,
non-overlapping anchors, nonempty ACGT interiors, and retain natural
lengths. The two lengths intentionally share one locus. No longer
windows: this experiment isolates the original length contrast.

Disallow overlapping outer spans including anchors in all three
assemblies across selected loci. Within chromosome, pair the next eligible
locus with the earliest disjoint waiting match. For each length and
founder independently apply WK03's inclusive length spread ≤ floor(L/20)
and GC spread ≤ 1/20 across both queries and both candidates. Commit
both, remove conflicts, and use reciprocal decoys within founder. Stop
at six pairs per chromosome or record the shortfall without replacement.
Count first rejection, waiting, overlap and unvisited starts. Evaluate
only a complete, independently regenerated and checksum-verified panel.

Freeze the first qualifying EDTA feature in source order per label and
length. Repeat-rich: a single feature other than target-site duplication
covers ≥80% of the B73 interior. TE boundary: an annotated transposon
(type ending in `transposon`), helitron or LINE_element has a start or
end strictly inside it. Report overlap; neither label implies TE absence
in a founder. No independent duplicate annotation: report unavailable,
never infer duplicates from repeats, equal costs or equal sequences.

For both lengths, score B73 against the two same-locus candidates and
their two decoys. Check ordered costs against independent global affine
DP and WFA2, raw Metal classifications and recovered costs (WK15 two-bit
S=288, four recovery workers), reversed batch order and joint reverse
complement. Fail closed on missing rows or disagreement. Report signed
decoy minus same cost by founder (positive/zero/negative = win/tie/loss),
the absolute gap between founder costs, every tied minimum among founders
and among all four, and recovery by role and annotation. Report unique
loci, reciprocal pairs and matched-length tie transitions. Descriptive
only; no pass threshold, ancestry, haplotype or founder truth.

Separately time the performance split only: each query with both
founders and both decoys, by length and interleaved across lengths.
No repeated rows within a batch. Compare ten-worker WFA2 to the same
unprofiled Metal path. Two warmups each, ten alternating paired host
trials per mixture including recovery through ordered output. Require
release parity and actual completions; apply WK07's strict 8/10 rule.
All-fallback mixtures are inconclusive. No selection based on timings.
