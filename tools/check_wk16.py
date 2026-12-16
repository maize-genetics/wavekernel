"""Headless integrity checks on the frozen maize-v2 data, without scoring."""

import hashlib
import json
import sys
from collections import Counter, defaultdict
from fractions import Fraction
from pathlib import Path

from check_maize import rows
from maize_panel import K, digest, gc, require
from wk16_panel import (CHROMS, FOLDER, FOUNDERS, LENGTHS, NAMES, PREFIX, QUOTA,
                        REASONS, previous, split)


def check_annotations(row):
    a, b = row["sequences"]["B73"]["span"]
    for label, (lo, hi, kind) in row["annotations"].items():
        require(0 <= lo < hi and kind != "target_site_duplication", row["locus"])
        if label == "repeat_rich":
            require(5 * (min(b, hi) - max(a, lo)) >= 4 * (b - a), row["locus"])
        else:
            require(label == "te_boundary" and (a < lo < b or a < hi < b)
                    and (kind.endswith("transposon") or kind in ("helitron", "LINE_element")),
                    row["locus"])


def validate(windows):
    index = {(r["locus"], r["length"]): r for r in windows}
    require(len(index) == len(windows), "duplicate locus/length")
    require(Counter((r["chrom"], r["length"]) for r in windows)
            == {(c, n): QUOTA for c in CHROMS for n in LENGTHS}, "incomplete panel")
    old, spans = previous(), defaultdict(list)
    for (locus, size), row in index.items():
        chrom = row["chrom"]
        decoy = index[row["decoy"], size]
        short, long = index[locus, 150], index[locus, 1000]
        require(row["split"] == split(chrom) and locus != row["decoy"]
                and decoy["chrom"] == chrom and decoy["decoy"] == locus, locus)
        require(all(short[k] == long[k] for k in ("split", "chrom", "decoy", "anchors", "regions")), locus)
        start = long["sequences"]["B73"]["span"][0]
        require(locus == f"B73v5:{chrom}:{start}:1000" and start % 100 == 0
                and row["sequences"]["B73"]["span"][0] == start+(1000-size)//2, locus)
        require(set(row["sequences"]) == set(NAMES) and set(row["regions"]) == set(FOUNDERS), locus)
        require(len(row["anchors"]) == 4 and all(len(s) == K and not set(s)-set("ACGT")
                                                 for s in row["anchors"]), locus)
        check_annotations(row)
        for name, seq in row["sequences"].items():
            a, b = seq["span"]
            bases = seq["bases"]
            require(seq["strand"] == "+" and a >= K and b-a == len(bases) > 0
                    and not set(bases)-set("ACGT")
                    and hashlib.sha256(bases.encode()).hexdigest() == seq["sha256"], locus)
            if name == "B73":
                require(b-a == size, locus)
            else:
                strings = [r["sequences"][n]["bases"] for n in ("B73", name) for r in (row, decoy)]
                require(max(map(len, strings))-min(map(len, strings)) <= size//20
                        and max(map(gc, strings))-min(map(gc, strings)) <= Fraction(1, 20), locus)
            if size != 1000:
                continue
            spans[name, chrom].append((a-K, b+K))
            if name == "B73":
                require(all(b+K <= lo or hi <= a-K for lo, hi in old[chrom]), "WK03 overlap")
            else:
                lo, hi, x, y, block = row["regions"][name]
                require(lo <= start-K and start+1000+K <= hi and x <= a-K and b+K <= y
                        and block.startswith(f"chr{chrom}_"), locus)
            inner = short["sequences"][name]
            i, j = inner["span"]
            require(a+K <= i < j <= b-K and bases[i-a:j-a] == inner["bases"]
                    and [bases[i-a-K:i-a], bases[j-a:j-a+K]] == row["anchors"][1:3], locus)
    for key, intervals in spans.items():
        intervals.sort()
        require(all(b <= c for (_, b), (c, _) in zip(intervals, intervals[1:])), key)


def check(folder=FOLDER):
    require(digest(folder / "SHA256SUMS") ==
            "02d547d75efd96f36431eed9da880e7f7f94218ac394c6b37a31267c0966f45b",
            "not the frozen WK16 source and protocol lock")
    sums = (folder / "SHA256SUMS").read_text().splitlines()
    require([s.split()[1] for s in sums] == ["exclusions.tsv", "manifest.jsonl",
                                            "protocol.md", "sources.tsv"], "artifact set")
    for line in sums:
        sha, filename = line.split()
        require(digest(folder / filename) == sha, filename)
    counts = rows(folder / "exclusions.tsv")
    require(Counter((int(r["chr"]), r["reason"]) for r in counts)
            == {(c, k): 1 for c in CHROMS for k in REASONS}, "missing exclusions")
    for c in CHROMS:
        group = [r for r in counts if int(r["chr"]) == c]
        require(sum(int(r["count"]) for r in group) == PREFIX and
                all(r["split"] == split(c) and int(r["count"]) >= 0
                    and (r["reason"] != "selected" or int(r["count"]) == QUOTA) for r in group), c)
    windows = [json.loads(line) for line in (folder / "manifest.jsonl").read_text().splitlines()]
    validate(windows)
    return windows


def freeze(first, second):
    """Initial installation only. Never replace a previously frozen panel."""
    require(first.resolve() != second.resolve(), "two independent preparations required")
    for folder in (first, second):
        check(folder)
    files = ["protocol.md", "manifest.jsonl", "sources.tsv", "exclusions.tsv", "SHA256SUMS"]
    require(all(digest(first / name) == digest(second / name) for name in files), "preparations differ")
    require(digest(first / "protocol.md") == digest(FOLDER / "protocol.md"), "protocol changed")
    for name in files[1:]:
        with (FOLDER / name).open("xb") as out:
            out.write((first / name).read_bytes())


if __name__ == "__main__":
    if sys.argv[1:2] == ["--freeze"]:
        freeze(*map(Path, sys.argv[2:]))
        windows = check()
    else:
        windows = check(Path(sys.argv[1]) if len(sys.argv) > 1 else FOLDER)
    print(f"Verified {len(windows)//2} unique loci, {len(windows)} nested windows, no cross-locus overlap")
