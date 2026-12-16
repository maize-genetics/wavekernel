"""Check the frozen files without downloading assemblies or computing scores."""

import csv
import hashlib
import sys
from collections import Counter, defaultdict
from fractions import Fraction
from pathlib import Path

from maize_panel import FOUNDERS, HEADER, K, REASONS, ROOT, SEED, digest, gc, require


def rows(path):
    with path.open(encoding="utf-8") as f:
        return list(csv.DictReader(f, delimiter="\t"))


def check(folder):
    for line in (folder / "SHA256SUMS").read_text().splitlines():
        sha, filename = line.split()
        require(digest(folder / filename) == sha, filename)
    primary = rows(folder / "manifest.tsv")
    stress = rows(folder / "challenges.tsv")
    require(list(primary[0]) == HEADER, "manifest schema")
    counts = Counter((int(r["chr"]), int(r["length_bp"]), r["founder"]) for r in primary)
    require(counts == {(c, size, f): 10 for c in range(1, 11)
                       for size in (150, 1000) for f in FOUNDERS}, "primary quotas")
    excluded = rows(folder / "exclusions.tsv")
    require(Counter((int(r["chr"]), int(r["length_bp"]), r["reason"]) for r in excluded)
            == {(c, size, reason): 1 for c in range(1, 11)
                for size in (150, 1000) for reason in REASONS}, "exclusion strata")
    spans = defaultdict(set)
    queries = {}
    for group in (primary, stress):
        index = {(r["locus_id"], r["founder"]): r for r in group}
        require(len(index) == len(group), "duplicate record")
        for (key, founder), r in index.items():
            d = index[r["decoy_id"], founder]
            chrom, length = int(r["chr"]), int(r["length_bp"])
            require(d["decoy_id"] == key != r["decoy_id"], key)
            require(r["split"] == ("holdout" if chrom >= 9 else "development"), key)
            require(all(r[k] == d[k] for k in ("chr", "length_bp", "split")), key)
            require(r["seed"] == SEED and r["strand"] == "+", key)
            require(key == f"B73v5:{chrom}:{r['b73_start']}:{length}", key)
            require(queries.setdefault(key, r["query"]) == r["query"], key)
            require(len(r["query"]) == length, key)
            for name, prefix, field in [("B73", "b73", "query"), (founder, "founder", "candidate")]:
                seq = r[field]
                require(seq and not set(seq) - set("ACGT"), key)
                require(hashlib.sha256(seq.encode()).hexdigest() == r[field + "_sha256"], key)
                a, b = int(r[prefix + "_start"]), int(r[prefix + "_end"])
                require(a >= K and b - a == len(seq) and r[prefix + "_contig"] == f"chr{chrom}", key)
                spans[name, chrom].add((a - K, b + K, key))
            if group is primary:
                seqs = [t[k] for t in (r, d) for k in ("query", "candidate")]
            else:
                require(r["class"] == d["class"] and {r["role"], d["role"]} == {"query", "decoy"}, key)
                if r["role"] == "decoy":
                    continue
                seqs = [r["query"], d["candidate"]]
            require(max(map(len, seqs)) - min(map(len, seqs)) <= length // 20, key)
            require(max(map(gc, seqs)) - min(map(gc, seqs)) <= Fraction(1, 20), key)
    require(len(queries) == 200 + len(stress), "reused challenge locus")
    for group in spans.values():
        ordered = sorted(group)
        for x, y in zip(ordered, ordered[1:]):
            require(x[1] <= y[0], f"overlap: {x}, {y}")
    print(f"Verified {len(primary)} primary rows and {len(stress)//2} challenge pairs")


if __name__ == "__main__":
    check(Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "testdata/golden/maize")
