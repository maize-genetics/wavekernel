"""Headless WK24 validation. Never score evaluation or confirmation inputs."""

import json
import sys
from collections import Counter, defaultdict
from pathlib import Path

from check_maize import rows
from check_wk16 import check_annotations
from wk24_panel import (FOLDER, FOUNDERS, K, NAMES, REASONS, SPLITS, candidates, digest,
                        disjoint, matched, prior_spans, require, sha, summary, v2)


PANEL = FOLDER / "panel"
LOCK = "23644a81a323dc3389957bdc92d3bdb899d4202108016a1ee960eb5403b51265"
ORACLE = FOLDER / "development-oracle.jsonl"
ORACLE_SHA = "fb7e0f5bd7ba910916feb8b87caf6376518b38444c2f94ba347412e3a38f8e10"


def read(path):
    return [json.loads(line) for line in path.read_text().splitlines()]


def validate_locus(row, seen):
    chrom, locus = row["chrom"], row["query"]
    short, long = row["windows"]
    start = long["sequences"]["B73"]["span"][0]
    require(locus == f"B73v5:{chrom}:{start}:1000" and start % 100 == 0, locus)
    require(set(row["blocks"]) == set(FOUNDERS) and len(row["anchors"]) == 4
            and all(len(s) == K and not set(s)-set("ACGT") for s in row["anchors"]), locus)
    for window, size in zip((short, long), v2.LENGTHS):
        require(window["bp"] == size and set(window["sequences"]) == set(NAMES), locus)
        check_annotations(dict(window, locus=locus))
        for name, seq in window["sequences"].items():
            a, b = seq["span"]
            bases = seq["bases"]
            require(a >= K and b-a == seq["length"] == len(bases) > 0
                    and not set(bases)-set("ACGT") and sha(bases) == seq["sha256"], locus)
            if name == "B73":
                require(b-a == size and a == start+(1000-size)//2, locus)
            if size != 1000:
                continue
            if name != "B73":
                lo, hi, block = row["blocks"][name]
                require(0 <= lo <= a-K and b+K <= hi and block, locus)
            require(disjoint(seen, name, chrom, a, b), f"prior or cross-locus overlap: {locus}")
            seen[name, chrom].add((a-K, b+K))
            inner = short["sequences"][name]
            i, j = inner["span"]
            require(a+K <= i < j <= b-K and bases[i-a:j-a] == inner["bases"]
                    and [bases[i-a-K:i-a], bases[j-a:j-a+K]] == row["anchors"][1:3], locus)


def validate(groups):
    require(set(groups) == set(SPLITS), "missing split")
    seen = prior_spans()
    for split, chroms in SPLITS.items():
        panel = groups[split]
        index = {row["query"]: row for row in panel}
        require(len(index) == len(panel) and Counter(r["chrom"] for r in panel)
                == {c: v2.QUOTA for c in chroms}, "missing or duplicate loci")
        ordinal = Counter()
        for row in panel:
            chrom, query, partner = row["chrom"], row["query"], row["partner"]
            require(row["version"] == 3 and row["mixture"] == "constructed"
                    and row["split"] == split, "split or version")
            require(partner in index and partner != query and index[partner]["partner"] == query
                    and index[partner]["chrom"] == chrom, "partner link")
            require(row["candidates"] == candidates(query, partner, ordinal[chrom]), "candidate links")
            ordinal[chrom] += 1
            validate_locus(row, seen)
            for i, size in enumerate(v2.LENGTHS):
                for f in FOUNDERS:
                    strings = [r["windows"][i]["sequences"][n]["bases"]
                               for r in (row, index[partner]) for n in ("B73", f)]
                    require(matched(strings, size), "unmatched negative")


def check(folder=PANEL):
    require(digest(folder / "SHA256SUMS") == LOCK, "not the WK24 pre-scoring lock")
    for line in (folder / "SHA256SUMS").read_text().splitlines():
        expected, name = line.split()
        require(digest(folder / name) == expected, name)
    groups = {s: read(folder / f"{s}.jsonl") for s in SPLITS}
    validate(groups)
    require((folder / "summary.json").read_text() ==
            json.dumps(summary(groups), sort_keys=True, indent=2) + "\n", "summary")
    counts = defaultdict(dict)
    for r in rows(folder / "exclusions.tsv"):
        key = r["split"], int(r["chr"])
        require(r["reason"] not in counts[key] and int(r["count"]) >= 0, key)
        counts[key][r["reason"]] = int(r["count"])
    require(set(counts) == {(s, c) for s, chroms in SPLITS.items() for c in chroms}, "strata")
    for key, entries in counts.items():
        require(set(entries) == set(REASONS) and sum(entries.values()) == v2.PREFIX
                and entries["selected"] == v2.QUOTA, key)
    return groups


def verify_oracle(development, results):
    require(len(results) == len(development)*2, "missing oracle row")
    ties = Counter()
    for i, result in enumerate(results):
        row, size = development[i//2], v2.LENGTHS[i % 2]
        ids = [candidate["id"] for candidate in row["candidates"]]
        costs = result["costs"]
        require(row["split"] == "development" and result["query"] == row["query"]
                and result["bp"] == size and result["ids"] == ids
                and len(costs) == len(ids) and all(type(c) is int and c >= 0 for c in costs),
                "oracle order or coverage")
        best = min(costs)
        winners = [cid for cid, cost in zip(ids, costs) if cost == best]
        require(result["minimum"] == best and result["winners"] == winners, "lost or reordered tie")
        ties[size] += len(winners) > 1
    return dict(ties)


if __name__ == "__main__":
    groups = check(Path(sys.argv[1]) if len(sys.argv) > 1 else PANEL)
    require(digest(ORACLE) == ORACLE_SHA, "development oracle changed")
    print("Verified loci:", {s: len(v) for s, v in groups.items()})
    print("Development tied minima by bp:", verify_oracle(groups["development"], read(ORACLE)))
