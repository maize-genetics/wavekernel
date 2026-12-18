"""Generate or verify the unscored WK29 block 3 inputs from local files."""
import argparse
import csv
import json
from collections import Counter, defaultdict
from pathlib import Path

import maize_gaps as gaps
from check_maize_gaps import PANEL_SHA as PRIOR_SHA, locked_summary
from maize_panel import K, ROOT, digest, require, write_tsv


PANEL = ROOT / "testdata/golden/wk29-gaps/panel"
PANEL_SHA = "fdf2ec11c2cdd67c533640a68fd65121e04fb54723563028ac7be7f2e45ba1dd"
DATA = ROOT / "data/wk29-gaps"
SALT = "wk29-gap-v1"
CHROMS = (5, 6)
CELLS = ("mixed", "gap_6001_10000")
HEADER = [key for key in gaps.HEADER if key != "repeat"] + ["rank"]
BASES = ["id", "query", "candidate"]


def spans(row):
    chrom = int(row["chrom"])
    for name, key in (("B73", "q"), (row["founder"], "c")):
        yield (name, chrom), int(row[key+"0"])-K, int(row[key+"1"])+K


def union(intervals):
    # WK16's nested windows would otherwise hide the end of the outer window
    # from the predecessor lookup in maize_gaps.conflict.
    merged = []
    for a, b in sorted(intervals):
        if merged and a <= merged[-1][1]:
            merged[-1] = (merged[-1][0], max(b, merged[-1][1]))
        else:
            merged.append((a, b))
    return merged


def exclusions():
    locked_summary()
    seen = gaps.exclusions()
    for split in gaps.SPLITS:
        with (gaps.GOLD / "panel" / f"{split}.tsv").open() as f:
            for row in csv.DictReader(f, delimiter="\t"):
                for key, a, b in spans(row):
                    seen[key].append((a, b))
    for key in seen:
        seen[key] = union(seen[key])
    return seen


def generate(args):
    for folder in (args.out, args.data):
        require(not folder.exists() or not any(folder.iterdir()), f"need empty output: {folder}")
    seen = exclusions()
    pins, files = gaps.sources(args.cache, args.extra, args.archive)
    stats = defaultdict(Counter)
    candidates = gaps.collect(files, pins, stats, salt=SALT, chroms=CHROMS)
    counts = stats["evaluation"]
    # Keep all insertion nomination bins until rebinning by observed difference.
    rows = [r for c in CHROMS for r in candidates[c] if r["cell"] in CELLS]
    counts["other_cell"] = sum(map(len, candidates.values())) - len(rows)
    selected = gaps.select(rows, seen, counts)
    require(len(selected["mixed"]) == 2048, "mixed shortfall")
    args.out.mkdir(parents=True, exist_ok=True)
    args.data.mkdir(parents=True, exist_ok=True)
    info, manifest = {}, []
    for cell in CELLS:
        path = args.data / f"{cell}.tsv"
        rows = selected[cell]
        write_tsv(path, BASES, ((r["id"], r["query"], r["candidate"]) for r in rows))
        info[cell] = dict(n=len(rows), sha256=digest(path))
        for row in rows:
            for k in BASES[1:]:
                row[k+"_sha256"] = gaps.sha(row[k])
            manifest.append([row[k] for k in HEADER])
    write_tsv(args.out / "manifest.tsv", HEADER, manifest)
    summary = dict(salt=SALT, source_lock=gaps.LOCK, maize_gaps_lock=PRIOR_SHA,
                   counts=counts, cells=info)
    (args.out / "summary.json").write_text(json.dumps(summary, indent=2, sort_keys=True)+"\n")
    sums = "".join(f"{digest(args.out / name)}  {name}\n" for name in ("manifest.tsv", "summary.json"))
    (args.out / "SHA256SUMS").write_text(sums)
    print("Panel lock:", digest(args.out / "SHA256SUMS"))


def load(panel):
    require(digest(panel / "SHA256SUMS") == PANEL_SHA, "changed WK29 panel lock")
    for line in (panel / "SHA256SUMS").read_text().splitlines():
        expected, name = line.split()
        require(digest(panel / name) == expected, name)
    summary = json.loads((panel / "summary.json").read_text())
    require(summary["salt"] == SALT and summary["source_lock"] == gaps.LOCK
            and summary["maize_gaps_lock"] == PRIOR_SHA, "source locks or salt")
    info = summary["cells"]
    require(set(info) == set(CELLS) and info["mixed"]["n"] == 2048
            and 0 <= info["gap_6001_10000"]["n"] <= 64, "cell quotas")
    counts = summary["counts"]
    require(sum(v for k, v in counts.items() if k != "nominated") == counts["nominated"]
            and counts["selected"] == sum(v["n"] for v in info.values()), "selection counts")
    grouped = {cell: [] for cell in CELLS}
    with (panel / "manifest.tsv").open() as f:
        rows = csv.DictReader(f, delimiter="\t")
        require(rows.fieldnames == HEADER, "manifest header")
        for cell in CELLS:
            for i in range(info[cell]["n"]):
                row = next(rows, None)
                require(row and row["cell"] == cell and row["id"] == str(i), "manifest order")
                grouped[cell].append(row)
        require(next(rows, None) is None, "extra manifest row")
    return {cell: info[cell] for cell in CELLS}, grouped


def lengths(row):
    return int(row["q1"])-int(row["q0"]), int(row["c1"])-int(row["c0"])


def metadata():
    info, grouped = load(PANEL)
    return info, {cell: list(map(lengths, rows)) for cell, rows in grouped.items()}


def check_rows(grouped, seen):
    for cell, rows in grouped.items():
        rank = ""
        for r in rows:
            require(int(r["chrom"]) in CHROMS and r["founder"] in gaps.FOUNDERS, "stratum")
            require(r["rank"] > rank, "rank order")
            rank = r["rank"]
            for key in ("left", "right"):
                require(len(r[key]) == K and not set(r[key])-set("ACGT"), "anchor")
            q, c = lengths(r)
            require(q > 0 and 1000 <= c <= 14000, "size")
            if cell == "mixed":
                a, b = int(r["q0"]), int(r["q1"])
                start = a - (a-5000) % 10000
                end = start + 4000
                offsets = (0, 47, 94, 141)
                require(r["event"] == "." and a-start in offsets and end-b in offsets
                        and rank == gaps.sha(f"{SALT}:mixed:{r['founder']}:{r['chrom']}:{start}:{end}"),
                        "mixed nomination")
            else:
                require(r["event"].startswith("structural_insertion_in")
                        and 6001 <= abs(q-c) <= 10000, "enriched difference")
            for key, a, b in spans(r):
                require(a >= 0, "negative start")
                seen[key].append((a, b))
        require(sum(sum(lengths(r)) for r in rows) <= 40 * 1024**2, "base limit")
    # Independent sweep over prior and new spans, including both exterior anchors.
    for key, intervals in seen.items():
        intervals.sort()
        require(all(b <= c for (_, b), (c, _) in zip(intervals, intervals[1:])),
                f"overlap in {key}")


def check_data(path, expected, rows):
    require(digest(path) == expected, f"changed input: {path}")
    with path.open() as f:
        pairs = csv.DictReader(f, delimiter="\t")
        require(pairs.fieldnames == BASES, "input header")
        for r in rows:
            pair = next(pairs, None)
            require(pair and pair["id"] == r["id"], "pair ID")
            for key, n in zip(BASES[1:], lengths(r)):
                s = pair[key]
                require(len(s) == n and not set(s)-set("ACGT")
                        and gaps.sha(s) == r[key+"_sha256"], "bases")
        require(next(pairs, None) is None, "extra input row")


def check(with_data=False, panel=PANEL, data=DATA):
    info, grouped = load(panel)
    check_rows(grouped, exclusions())
    if with_data:
        for cell, rows in grouped.items():
            check_data(data / f"{cell}.tsv", info[cell]["sha256"], rows)
    return info


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    commands = p.add_subparsers(dest="command", required=True)
    gen = commands.add_parser("generate")
    gen.add_argument("cache", type=Path)
    gen.add_argument("--extra", type=Path, default=ROOT / "data/wk16")
    gen.add_argument("--archive", type=Path, default=ROOT / "testdata/summarised_AnchorWave_Regions.tar.gz")
    gen.add_argument("--out", type=Path, required=True)
    verify = commands.add_parser("check")
    verify.add_argument("--with-data", action="store_true")
    verify.add_argument("--panel", type=Path, default=PANEL)
    for cmd in (gen, verify):
        cmd.add_argument("--data", type=Path, default=DATA)
    args = p.parse_args()
    if args.command == "generate":
        generate(args)
        print(check(True, args.out, args.data))
    else:
        print(check(args.with_data, args.panel, args.data))
