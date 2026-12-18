"""Epic 6 P1. Compact audit, or full path/window/plot export from the original P6 run."""
import argparse
from collections import Counter, defaultdict
import csv
import gzip
import json
from pathlib import Path
import re
import sys
import time

import wk_long as wk
import wk_long_dots as dots
import wk_long_maize as maize
import wk_long_maize_compare as compare
import wk_long_panel as panel
from wk_long import check, sha
from wk_paths import check_cigar


PILOT = panel.DOC / "P6-maize.jsonl"
MATCHED = panel.DOC / "P6-comparison.jsonl"
RAW = panel.ROOT / "runs/p6-dev-cpu-01"
FOCUS = (6, 9, 10, 11, 12)
BINS = (50, 500, 5000)


def compact():
    check(panel.digest(PILOT) == "b0710a3fd0d3b36e6602a908ad6f769f827a174205da3d54b2d70c9e8f2348f2"
          and panel.digest(MATCHED) == "27b35cb2daf9f4e987b2e5936d06483ae57a47d7bff107c1fb216d3be7075605",
          "changed P6 evidence")
    rows = maize.replay(PILOT)
    matched = compare.replay(MATCHED)
    for cell, size in panel.TARGET.items():
        group = [r for r in rows if r["cell"] == cell]
        check(len(group) == size, "stratum")
        total = sum(r["score_ms"] for r in group)
        print(cell, size, "score s", round(total/1000, 9),
              "path s", round(sum(r["path_ms"] for r in group)/1000, 9))
        if cell == "strict":
            slow = sorted(group, key=lambda r: -r["score_ms"])[:4]
            eligible = [r for r in group if 2000 <= abs(r["q"]-r["c"]) <= 10000]
            for name, subset in [("slow", slow), ("length", eligible),
                                 ("within cap", [r for r in eligible if r["excess"] <= 640])]:
                print(name, [r["id"] for r in subset],
                      round(100*sum(r["score_ms"] for r in subset)/total, 4), "%")
            print("indivisible ceiling", total / slow[0]["score_ms"])
            print("matched plain/unmasked", matched[cell]["comparisons"]["plain/unmasked"])
    return rows


def annotations(cache, loci):
    """Check the actual P6 B73 slices and union overlapping GFF records once."""
    with panel.gaps.pinned("sources.tsv").open() as f:
        pins = {r["id"]: r for r in csv.DictReader(f, delimiter="\t")}

    def source(name):
        path = cache / pins[name]["url"].split("/")[-1]
        check(panel.digest(path) == pins[name]["sha256"], f"changed {name}")
        return path

    by_chrom = defaultdict(list)
    masks = {}
    buf = bytearray(320_000_000)
    stream = panel.chromosomes(source("B73"), buf)
    for chrom in panel.CHROMS:
        size = panel.take(stream, chrom)
        for r in loci:
            if int(r["chrom"]) == chrom:
                a, b = int(r["q0"]), int(r["q1"])
                check(b <= size and sha(buf[a:b]) == r["query_sha256"], "assembly mismatch")
                mask = masks[r["id"]] = bytearray(b-a)
                by_chrom[f"B73_chr{chrom}"].append((a, b, mask))
    stream.close()
    del buf
    seen = set()
    with gzip.open(source("EDTA"), "rt") as f:
        for line in f:
            if line.startswith("#"):
                continue
            name, _, kind, start, end, _ = line.split("\t", 5)
            if name not in by_chrom or kind == "target_site_duplication":
                continue
            seen.add(name)
            left, right = int(start)-1, int(end)
            for a, b, mask in by_chrom[name]:
                if left < b and right > a:
                    lo, hi = max(left, a)-a, min(right, b)-a
                    mask[lo:hi] = b"\1" * (hi-lo)
    check(seen == set(by_chrom) and len(masks) == len(loci), "missing annotations or B73 chromosome")
    return masks


def windows_for(query, ident, start, mask):
    windows = []
    for lo in range(0, len(query), 1000):
        hi = min(lo+1000, len(query))
        w = Counter(id=ident, q0=start+lo, q1=start+hi, exact=0, X=0, I=0, D=0,
                    seeds=0, shared=0, multi=0, hits=0, low2=0, edta_bp=sum(mask[lo:hi]))
        for i in range(lo, min(hi, len(query)-dots.K+1)):
            w["low2"] += len(set(query[i:i+dots.K])) <= 2
        windows.append(w)
    return windows


def identities(row):
    i, d, x, g = (row[k] for k in ("I", "D", "X", "G"))
    check(row["q"]-row["c"] == i-d and row["cost"] == x+i+d+g
          and row["excess"] == x+2*min(i, d)+g and row["opposing"] == 2*min(i, d)
          and row["q"] == row["exact"]+x+i, "path decomposition")


def decompose(cigar, query, candidate, windows, mask):
    ops = [(int(n), op) for n, op in re.findall(r"(\d+)([=XID])", cigar)]
    q = c = 0
    points = [(0, 0)]
    stats = Counter(exact=0, X=0, I=0, D=0, G=0, max_I=0, max_D=0, max_exact=0,
                    slide_left=0, slide_right=0, shiftable=0, edta_I=0, edta_bp=sum(mask))
    for k in BINS:
        stats[f"ge{k}"] = 0
    for j, (n, op) in enumerate(ops):
        key = "exact" if op == "=" else op
        stats[key] += n
        if op in "ID":
            stats["G"] += 1
            for k in BINS:
                stats[f"ge{k}"] += n >= k
            seq, pos = (query, q) if op == "I" else (candidate, c)
            left = j > 0 and ops[j-1][1] == "=" and seq[pos-1] == seq[pos+n-1]
            right = j+1 < len(ops) and ops[j+1][1] == "=" and seq[pos] == seq[pos+n]
            stats["slide_left"] += left
            stats["slide_right"] += right
            stats["shiftable"] += left or right
            if op == "I":
                stats["edta_I"] += sum(mask[q:q+n])
        if op != "X":
            stats["max_"+key] = max(n, stats["max_"+key])
        if op == "D":
            # Right-hand window at an internal edge; terminal D stays in the last window.
            windows[min(q//1000, len(windows)-1)][key] += n
        else:
            end = q+n
            while q < end:
                stop = min(end, (q//1000+1)*1000)
                windows[q//1000][key] += stop-q
                q = stop
        if op != "I":
            c += n
        points.append((q, c))
    stats["opposing"] = 2*min(stats["I"], stats["D"])
    check((q, c) == (len(query), len(candidate)), "path endpoints")
    check(all(sum(w[k] for w in windows) == stats[k] for k in ("exact", "X", "I", "D", "edta_bp")),
          "window sums")
    return stats, points


def table(path, rows):
    with path.open("x", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(rows[0]), delimiter="\t", lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def forced_gaps(anchors, q, c):
    """Necessary gap charges ONLY for paths containing every specified exact anchor."""
    u = v = bases = runs = 0
    for x, y in anchors + [(q, c)]:
        check(u <= x and v <= y, "crossed or overlapping anchors")
        delta = abs((x-u)-(y-v))
        bases += delta
        runs += int(delta != 0)
        u, v = x+dots.K, y+dots.K
    return bases, runs


def chains(rows):
    check((RAW / "evidence.jsonl").read_bytes() == PILOT.read_bytes()
          and maize.replay(RAW) == rows, "original run mismatch")
    pairs = (panel.DATA / "pairs.tsv").read_bytes().splitlines()[1:]
    result = []
    for r in rows:
        if r["cell"] != "strict":
            continue
        i = r["id"]
        _, q, c = pairs[i].split(b"\t")
        windows = [Counter() for _ in range((len(q)+999)//1000)]
        _, _, (_, _, anchors) = dots.seeds(q, c, windows)
        bases, runs = forced_gaps(anchors, len(q), len(c))
        # A disagreement with one tied traceback alone cannot disprove optimality.
        cigar = json.loads((RAW / f"maize-dev-{i}.jsonl").read_bytes())["path"]["cigar"]
        u = v = on_path = j = 0
        for length, op in re.findall(r"(\d+)([=XID])", cigar):
            end = u + (int(length) if op != "D" else 0)
            while j < len(anchors) and anchors[j][0] < end:
                x, y = anchors[j]
                on_path += op == "=" and x+dots.K <= end and x-u == y-v
                j += 1
            u = end
            if op != "I":
                v += int(length)
        result.append(dict(id=i, anchors=len(anchors), on_path=on_path, min_gap_bp=bases,
                           min_runs=runs, forced_floor=bases+runs, optimum=r["cost"],
                           ruled_out=int(bases+runs > r["cost"]), anchors_sha256=sha(wk.encode(anchors))))
    return result


def full(out, cache, rows):
    from run_gap_range import output, source_patch
    check((RAW / "evidence.jsonl").read_bytes() == PILOT.read_bytes()
          and maize.replay(RAW) == rows, "original run mismatch")
    loci = panel.check(data=panel.DATA)
    masks = annotations(cache, loci)
    pairs = (panel.DATA / "pairs.tsv").read_bytes().splitlines()[1:]
    out.mkdir(exist_ok=False)
    stages, all_windows = [], []
    for row, loc, pair in zip(rows, loci, pairs):
        i = row["id"]
        ident, query, candidate = pair.split(b"\t")
        check(int(ident) == i, "ID mismatch")
        path = json.loads((RAW / f"maize-dev-{i}.jsonl").read_bytes())["path"]
        cigar = path["cigar"]
        start = time.perf_counter_ns()
        check_cigar(cigar, query, candidate, row["cost"], path["runs"])
        validate_ns = time.perf_counter_ns()-start
        mask = masks[str(i)]
        windows = windows_for(query, i, int(loc["q0"]), mask)
        stats, points = decompose(cigar, query, candidate, windows, mask)
        seeds, times, layers = dots.seeds(query, candidate, windows)
        stages.append(dict(id=i, validate_ns=validate_ns, **times))
        all_windows.extend(windows)
        gap = row.pop("longest")
        row.update({k: loc[k] for k in ("chrom", "strand", "q0", "q1", "c0", "c1")})
        row.update(difference=abs(len(query)-len(candidate)), **stats, **seeds)
        identities(row)
        check(max(stats["max_I"], stats["max_D"]) == (gap["bp"] if gap else 0), "longest gap")
        if i == 9:
            check(stats["max_D"] == 4172 and stats["I"] >= 5371, "ID 9 lower bound")
        if i in FOCUS:
            (out / f"locus-{i}.svg").write_text(dots.plot(row, gap, points, layers), encoding="utf8")
    for cell in panel.TARGET:
        table(out / f"{cell}.tsv", [r for r in rows if r["cell"] == cell])
    table(out / "windows.tsv", all_windows)
    meta = dict(run_id=out.name, command=sys.argv, python=sys.version, revision=output("git", "rev-parse", "HEAD"),
                patch_sha256=sha(source_patch(["tools/wk_long_loci.py", "tools/wk_long_dots.py"])),
                panel=panel.LOCK, pilot_sha256=panel.digest(PILOT), pairs_sha256=panel.digest(panel.DATA / "pairs.tsv"),
                files={f.name: panel.digest(f) for f in sorted(out.iterdir())}, stages=stages)
    (out / "evidence.json").write_text(json.dumps(meta, indent=2)+"\n")


def replay(out, rows):
    meta = json.loads((out / "evidence.json").read_text())
    names = {f"{c}.tsv" for c in panel.TARGET} | {"windows.tsv"} | {f"locus-{i}.svg" for i in FOCUS}
    check(meta["panel"] == panel.LOCK and meta["pilot_sha256"] == panel.digest(PILOT)
          and meta["files"] == {name: panel.digest(out / name) for name in names}, "changed export")
    check([s["id"] for s in meta["stages"]] == list(range(len(rows))) and
          all(wk.positive(s[k+"_ns"]) for s in meta["stages"] for k in ("index", "match", "chain", "validate")),
          "diagnostic clocks")
    for cell in panel.TARGET:
        with (out / f"{cell}.tsv").open() as f:
            actual = list(csv.DictReader(f, delimiter="\t"))
        group = [r for r in rows if r["cell"] == cell]
        check(len(actual) == len(group), "missing locus")
        for saved, old in zip(actual, group):
            check(all(saved[k] == str(v) for k, v in old.items() if k != "longest"), "pilot mismatch")
            identities({k: int(v) for k, v in saved.items() if v.isdecimal()})
    print("Verified exports and decompositions; no base replay")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="mode", required=True)
    sub.add_parser("compact")
    sub.add_parser("replay").add_argument("out", type=Path)
    sub.add_parser("chains").add_argument("out", type=Path)
    export = sub.add_parser("full")
    export.add_argument("out", type=Path)
    export.add_argument("--cache", type=Path, required=True)
    args = parser.parse_args()
    baseline = compact()
    if args.mode == "full":
        full(args.out, args.cache, baseline)
    elif args.mode == "chains":
        table(args.out, chains(baseline))
    elif args.mode == "replay":
        replay(args.out, baseline)
