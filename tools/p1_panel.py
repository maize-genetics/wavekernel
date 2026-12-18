"""Epic 4 P1 v1: reserve disjoint loci without loading scores or timings."""
import argparse
import csv
import json
from bisect import insort
from collections import Counter
from pathlib import Path

import maize_gaps as gaps
import wk29_panel as wk
from maize_panel import K, ROOT, digest, require, write_tsv


PANEL = ROOT / "testdata/golden/p1-gaps"
DATA = ROOT / "data/p1-gaps"
LOCK = "224fb6102a31f8b5766db5102d024a504692c54624f8b6bab5d29108ce85fcb2"
SALT = "wavekernel-epic4-p1-v1"
TARGET = {"mixed": 2048, "gap_2000_3999": 64, "gap_4000_6000": 64}
PINS = dict(salt=SALT, sources=gaps.LOCK, maize_gaps=wk.PRIOR_SHA, wk29=wk.PANEL_SHA)


def fingerprint(row):
    return tuple(sorted((row["query_sha256"], row["candidate_sha256"])))


def exclusions():
    # Includes WK03 primary/challenge, WK16, WK24 development/evaluation and
    # every original gap split. Add WK24 final and WK29 itself, not its priors.
    spans = wk.exclusions()
    for row in gaps.read(gaps.pinned("confirmation.jsonl")):
        for name, seq in row["windows"][-1]["sequences"].items():
            a, b = seq["span"]
            spans[name, row["chrom"]].append((a-K, b+K))
    # WK03/16/24 short windows cannot duplicate a >=3718 bp B73 interior.
    pairs = set()
    for split in gaps.SPLITS:
        with (gaps.GOLD / "panel" / f"{split}.tsv").open() as f:
            pairs.update(map(fingerprint, csv.DictReader(f, delimiter="\t")))
    _, panels = wk.load(wk.PANEL)
    for rows in panels.values():
        for row in rows:
            pairs.add(fingerprint(row))
            for key, a, b in wk.spans(row):
                spans[key].append((a, b))
    for key in spans:
        spans[key] = wk.union(spans[key])
    return spans, pairs


def classify(row):
    if row["cell"] == "mixed":
        return "mixed"
    if row["cell"].startswith("gap_"):
        a, b = wk.lengths(row)
        d = abs(a-b)
        if 2000 <= d <= 3999:
            return "gap_2000_3999"
        if 4000 <= d <= 6000:
            return "gap_4000_6000"


def select(rows, spans, pairs, counts):
    result = {key: [] for key in TARGET}
    for row in sorted(rows, key=lambda r: (r["cell"] != "mixed", r["rank"])):
        cell = classify(row)
        if not cell:
            counts["other"] += 1
            continue
        selected = result[cell]
        for key in wk.BASES[1:]:
            row[key+"_sha256"] = gaps.sha(row[key])
        fp = fingerprint(row)
        if len(selected) >= TARGET[cell]:
            counts["quota"] += 1
        elif fp in pairs:
            counts["duplicate"] += 1
        elif any(gaps.conflict(spans[key], a+K, b-K) for key, a, b in wk.spans(row)):
            counts["overlap"] += 1
        else:
            for key, a, b in wk.spans(row):
                insort(spans[key], (a, b))
            pairs.add(fp)
            selected.append(dict(row, cell=cell, id=len(selected)))
            counts["selected"] += 1
    return result


def generate(cache, panel, data):
    require(not panel.exists() and not data.exists(), "need two new output directories")
    pins, files = gaps.sources(cache, ROOT / "data/wk16",
                               ROOT / "testdata/summarised_AnchorWave_Regions.tar.gz")
    counts = Counter()
    candidates = gaps.collect(files, pins, {"evaluation": counts}, salt=SALT, chroms=wk.CHROMS)
    selected = select([r for c in wk.CHROMS for r in candidates[c]], *exclusions(), counts)
    panel.mkdir(parents=True)
    data.mkdir(parents=True)
    info, manifest = {}, []
    for cell, rows in selected.items():
        path = data / f"{cell}.tsv"
        write_tsv(path, wk.BASES, ([r[k] for k in wk.BASES] for r in rows))
        info[cell] = dict(n=len(rows), shortfall=TARGET[cell]-len(rows), sha256=digest(path))
        manifest.extend([r[k] for k in wk.HEADER] for r in rows)
    write_tsv(panel / "manifest.tsv", wk.HEADER, manifest)
    summary = dict(**PINS, counts=counts, cells=info, manifest=digest(panel / "manifest.tsv"))
    (panel / "summary.json").write_text(json.dumps(summary, indent=2, sort_keys=True)+"\n")
    print("Summary lock:", digest(panel / "summary.json"))
    print(summary)


def check(panel=PANEL, data=None):
    require(digest(panel / "summary.json") == LOCK, "unfrozen or changed P1 summary")
    summary = json.loads((panel / "summary.json").read_text())
    info, counts = summary["cells"], summary["counts"]
    require(all(summary[k] == v for k, v in PINS.items()) and set(info) == set(TARGET)
            and digest(panel / "manifest.tsv") == summary["manifest"], "changed panel or sources")
    require(sum(counts.values()) == 2*counts["nominated"]
            and counts["selected"] == sum(r["n"] for r in info.values()), "accounting")
    spans, pairs = exclusions()
    lengths = {}
    with (panel / "manifest.tsv").open() as f:
        entries = csv.DictReader(f, delimiter="\t")
        require(entries.fieldnames == wk.HEADER, "manifest header")
        for cell, target in TARGET.items():
            n = info[cell]["n"]
            require(0 <= n <= target and info[cell]["shortfall"] == target-n, "quota")
            rows = []
            rank = ""
            for i in range(n):
                r = next(entries, None)
                require(r and r["id"] == str(i) and r["cell"] == classify(r) == cell
                        and r["rank"] > rank and int(r["chrom"]) in wk.CHROMS
                        and r["founder"] in gaps.FOUNDERS, "stratum, order or ID")
                rank = r["rank"]
                a, b = wk.lengths(r)
                require(a >= 3718 and 1000 <= b <= 14000 and all(
                    len(r[k]) == K and not set(r[k])-set("ACGT") for k in ("left", "right")), "size or anchor")
                if cell == "mixed":
                    x, y = int(r["q0"]), int(r["q1"])
                    start = x - (x-5000) % 10000
                    offsets = (0, 47, 94, 141)
                    require(r["event"] == "." and x-start in offsets and start+4000-y in offsets
                            and rank == gaps.sha(f"{SALT}:mixed:{r['founder']}:{r['chrom']}:{start}:{start+4000}"),
                            "mixed nomination")
                else:
                    require(r["event"].startswith("structural_insertion_in"), "enrichment")
                require(fingerprint(r) not in pairs, "duplicate or reversed pair")
                pairs.add(fingerprint(r))
                for key, lo, hi in wk.spans(r):
                    require(lo >= 0, "negative start")
                    spans[key].append((lo, hi))
                rows.append(r)
            lengths[cell] = list(map(wk.lengths, rows))
            require(sum(map(sum, lengths[cell])) <= 40*1024**2, "base budget")
            if data:
                wk.check_data(data / f"{cell}.tsv", info[cell]["sha256"], rows)
        require(next(entries, None) is None, "extra row")
    for key, intervals in spans.items():
        intervals.sort()
        require(all(b <= c for (_, b), (c, _) in zip(intervals, intervals[1:])), f"overlap: {key}")
    return info, lengths


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    commands = p.add_subparsers(dest="command", required=True)
    gen = commands.add_parser("generate")
    gen.add_argument("cache", type=Path)
    verify = commands.add_parser("check")
    verify.add_argument("--with-data", action="store_true")
    for cmd in (gen, verify):
        cmd.add_argument("--panel", type=Path, default=PANEL)
        cmd.add_argument("--data", type=Path, default=DATA)
    args = p.parse_args()
    if args.command == "generate":
        generate(args.cache, args.panel, args.data)
    else:
        print(check(args.panel, args.data if args.with_data else None)[0])
