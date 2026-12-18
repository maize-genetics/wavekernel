"""Check the locked maize panel without scoring or accessing source assemblies."""
import argparse
import csv
import json
from bisect import insort
from collections import defaultdict

from maize_gaps import (CELLS, DATA, FOUNDERS, GOLD, HEADER, K, LOCK, SPLITS, TARGET,
                        conflict, digest, exclusions, require, sha)


SUMMARY_SHA = "6c1c43113faf6492999793bf5e362aede8f4cac38b124b6c40bc5ccb566f1d90"
PANEL_SHA = "25b78edf045048358e7d731694fbaa8eae905b306fb4b4365f4e92d14c6569c4"


def locked_summary():
    panel = GOLD / "panel"
    require(digest(panel / "SHA256SUMS") == PANEL_SHA, "changed panel lock")
    require(digest(panel / "summary.json") == SUMMARY_SHA, "summary changed")
    for line in (panel / "SHA256SUMS").read_text().splitlines():
        expected, name = line.split()
        require(digest(panel / name) == expected, name)
    summary = json.loads((panel / "summary.json").read_text())
    require(summary["source_lock"] == LOCK and summary["target"] == TARGET, "source or target")
    return summary


def check(with_data=False):
    panel = GOLD / "panel"
    summary = locked_summary()
    seen = exclusions()
    for split, chroms in SPLITS.items():
        grouped = defaultdict(list)
        with (panel / f"{split}.tsv").open() as f:
            rows = csv.DictReader(f, delimiter="\t")
            require(rows.fieldnames == HEADER, "manifest columns")
            for r in rows:
                c, name, cell = int(r["chrom"]), r["founder"], r["cell"]
                require(c in chroms and name in FOUNDERS and cell in CELLS, "stratum")
                require(int(r["id"]) == len(grouped[cell]), "ordered ID")
                for key in ("left", "right"):
                    require(len(r[key]) == K and not set(r[key])-set("ACGT"), "anchor")
                lengths = []
                for assembly, key in (("B73", "q"), (name, "c")):
                    a, b = int(r[key+"0"]), int(r[key+"1"])
                    spans = seen[assembly, c]
                    require(K <= a < b and not conflict(spans, a, b), "overlap or span")
                    insort(spans, (a-K, b+K))
                    lengths.append(b-a)
                d = abs(lengths[0]-lengths[1])
                if cell.startswith("gap"):
                    _, lo, hi = cell.split("_")
                    require(int(lo) <= d <= int(hi), "observed delta")
                elif cell != "mixed":
                    require(d <= 100, "unbalanced control")
                    if cell != "complex":
                        require(int(r["repeat"]) == (cell == "repeat"), "repeat control")
                grouped[cell].append((r, lengths))
        counts = summary["counts"][split]
        require(sum(v for k, v in counts.items() if k != "nominated") == counts["nominated"]
                and sum(map(len, grouped.values())) == counts["selected"], "exclusions")
        for cell in CELLS:
            info = summary["splits"][split][cell]
            rows = grouped[cell]
            require(len(rows) == info["n"] == TARGET[cell]-info["shortfall"], "quota")
            require(sum(a > b for _, (a, b) in rows) == info["b73_longer"]
                    and sum(b > a for _, (a, b) in rows) == info["founder_longer"], "direction")
            if with_data:
                path = DATA / f"{split}-{cell}.tsv"
                require(digest(path) == info["sha256"], path)
                with path.open() as f:
                    bases = list(csv.DictReader(f, delimiter="\t"))
                require(len(bases) == len(rows), "pair count")
                for item, (r, lengths) in zip(bases, rows):
                    require(item["id"] == r["id"], "pair ID")
                    for k, n in zip(("query", "candidate"), lengths):
                        s = item[k]
                        require(len(s) == n and not set(s)-set("ACGT")
                                and sha(s) == r[k+"_sha256"], "bases")
    return summary


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--with-data", action="store_true")
    result = check(p.parse_args().with_data)
    print({k: v["selected"] for k, v in result["counts"].items()})
