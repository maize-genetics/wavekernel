# WK25 and WK26 pilot freeze

Base `d9908f7dadb2101aab12a4a1dd247aa8ca5f5ab4`. Fixed before opening
WK24 intermediate evaluation. No selection or tuning on that split.

- Use the [WK24 locks](../../../testdata/golden/maize-v3/panel/SHA256SUMS)
  for development and evaluation **separately**, never confirmation. One
  vote per query (equal fan-out strata); partners remain related. No
  exclusions. Report by locus, fan-out, full B73 repeat/TE labels and
  availability. Synthetic WK26 controls are separate, equally weighted.
- Reference: inline exhaustive WFA2 on all 1 kb candidates. Compare the
  entire ordered ID list, plus minimum cost for exact methods only.
  Contested groups retain all ties. No ancestry interpretation.
- WK25: inline exhaustive full, exhaustive short (150 bp), and short
  then **all** full candidates iff tied. No margin or choice of subset.
  A singleton follows the same rule. Absent short: short-only abstains,
  refinement uses full. Without full there is no evaluable reference;
  withhold group comparisons. Count disjoint winner sets as reversals;
  missed/spurious ties mean a missing member of a true tie / extra member
  of a predicted tie. Also count all omitted and extra winners. Neither
  short policy is eligible for exact decisions.
- WK26: exhaustive inline and ten-worker WFA2; seed with the first exact
  cost in manifest order, skip strictly worse affine length bounds, then
  compare inline WFA2 capped at the running best against a fixed inclusive
  S=64 batch (WFA2 or 64-lane two-bit Metal). Reduce completions before
  recovering ambiguous misses inline. Synthetic homopolymers exercise
  S−1/S/S+1, all misses, late improvements, ties and length pruning.
- One synchronous group per call from resident windows; include pair and
  batch construction, selection, scoring, recovery and ID assembly. Report
  setup separately. Two warmups and ten paired trials, rotate every two
  and reverse odd trials. Primary latency: sum over the split per trial;
  show group tails and work too. Single-launch diagnostics only. No
  performance decision without two independent rested rounds under
  [Epic 3](https://github.com/maize-genetics/wavekernel/issues/29).
