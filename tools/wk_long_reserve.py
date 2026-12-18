"""Epic 6 P5: unscored chr1–4 rehearsal. No evaluation or alignment command."""
import argparse
from bisect import bisect_left, bisect_right, insort
from collections import Counter, defaultdict
import csv
import gzip
import json
import os
from pathlib import Path
import tempfile

import wk_long as wk
import wk_long_panel as p6
from wk_long import check, encode, sha


DOC = p6.ROOT / "docs/handoffs/epic-6"
EVIDENCE = DOC / "P5-development-01.jsonl"
LOCK = "7bfec36688a504576fe17103a3ce945624b09f12a1e95706979c7ce70ed38749"
SALT = "wavekernel-epic6-p5-development-v1"
CHROMS = (1, 2, 3, 4)
PREFIX = {100000: 64, 92500: 16}
TARGET = dict(mixed=64, short=8, oversize=4, large=16, repeat=16, opposing=16)
RULES = dict(length_delta=10000, edta_percent=90, opposing_bp=500)
PRIOR = "298e45d18c0b84a2f93b1a39c3f9bb3ba31cdbda0d2931b11afbc7b28857a362"
REASONS = {"prior_b73", "prior_founder", "exterior", "anchor_bases", "anchor_absent",
           "anchor_ambiguous", "non_collinear", "interior_bases"}


def extend(prior, rows):
    """Independent full sweep: no predecessor lookup, including within the new draw."""
    spans, pairs = prior
    merged = defaultdict(list, {key: list(v) for key, v in spans.items()})
    seen = set(pairs)
    for row in rows:
        fp = p6.p1.fingerprint(row)
        check(fp not in seen and tuple(row.get("reverse", ())) not in seen, "duplicate in sweep")
        seen.add(fp)
        for key, start, end in p6.wk.spans(row):
            check(0 <= start < end, "invalid flanked interval")
            merged[key].append((start, end))
    for key, intervals in merged.items():
        intervals.sort()
        check(all(b <= c for (_, b), (c, _) in zip(intervals, intervals[1:])), f"overlap {key}")
        merged[key] = p6.wk.union(intervals)
    return merged, seen


def prior_ledger():
    rows = p6.check()
    check(len(rows) == 28, "missing P6 reservations")
    prior = extend(p6.exclusions(), rows)
    check(p6.ledger(*prior)["sha256"] == PRIOR, "changed prior ledger")
    return prior


def grid(founder, chrom, length, width):
    check(chrom in CHROMS and founder in p6.gaps.FOUNDERS, "development chromosomes only")
    starts = range(5000, length - width - p6.K + 1, 10000)
    return sorted((p6.gaps.sha(f"{SALT}:{founder}:{chrom}:{a}:{a+width}"), a)
                  for a in starts)[:PREFIX[width]]


def nominate(blocks, founder, chrom, width):
    ends = [b[1] for b in blocks]
    for rank, a in grid(founder, chrom, ends[-1], width):
        b = a + width
        i, j = bisect_right(ends, a-p6.K), bisect_right(ends, b+p6.K-1)
        # Only fully internal independent structural blocks, never a scored path.
        largest = [0, 0]
        for x, y, u, v, kind, _ in blocks[i+1:j]:
            delta = (y-x) - (v-u)
            if kind == "structural_insertion_inB73":
                largest[0] = max(largest[0], delta)
            elif kind == "structural_insertion_in" + founder:
                largest[1] = max(largest[1], -delta)
        yield (rank, a, b, blocks[i], blocks[j]), largest


def annotate(path, rows):
    """Union clipped EDTA features; overlapping windows may share query coordinates."""
    masks = {(r["chrom"], r["q0"]): bytearray(100000) for r in rows
             if r.get("cell") == "strict"}
    starts = {f"B73_chr{c}": (c, sorted(a for chrom, a in masks if chrom == c)) for c in CHROMS}
    seen = set()
    with gzip.open(path, "rt") as f:
        for line in f:
            if line.startswith("#"):
                continue
            name, _, kind, start, end, _ = line.split("\t", 5)
            if name not in starts or kind == "target_site_duplication":
                continue
            c, offsets = starts[name]
            seen.add(c)
            lo, hi = int(start)-1, int(end)
            for a in offsets[bisect_right(offsets, lo-100000):bisect_left(offsets, hi)]:
                x, y = max(lo-a, 0), min(hi-a, 100000)
                masks[c, a][x:y] = b"\1" * (y-x)
    check(all(c in seen for c, _ in masks), "missing EDTA chromosome")
    for r in rows:
        if r.get("cell") == "strict":
            r["edta_bp"] = sum(masks[r["chrom"], r["q0"]])


def collect(cache, spans):
    pins, files = p6.gaps.sources(cache, p6.ROOT / "data/wk16",
                                  p6.ROOT / "testdata/summarised_AnchorWave_Regions.tar.gz")
    jobs, _ = p6.summaries(pins, files["Dryad"], nominate=nominate, inventory_chroms=CHROMS)
    # Reuse P6's two chromosome buffers. Discard raw interiors immediately after hashing.
    q, c = (bytearray(max(j[i] for j in jobs.values())) for i in (0, 1))
    queries = p6.chromosomes(files["B73"], q)
    streams = {f: p6.chromosomes(files[f], c) for f in p6.gaps.FOUNDERS}
    sizes, rows = {}, []
    for chrom in CHROMS:
        nq = p6.take(queries, chrom)
        for founder, stream in streams.items():
            nc = p6.take(stream, chrom)
            x, y, tasks = jobs.pop((founder, chrom))
            check((x, y) == (nq, nc), "block vs FASTA lengths")
            sizes[f"{founder}:{chrom}"] = [nq, nc]
            for task, largest in tasks:
                r, reason = p6.extract(q, c, founder, chrom, task, spans)
                if reason:
                    rows.append(dict(founder=founder, chrom=chrom, q0=task[1], q1=task[2], reject=reason))
                    continue
                r["reverse"] = list(p6.reverse_pair(r))
                for side in ("query", "candidate"):
                    r[side+"_sha256"] = p6.gaps.sha(r.pop(side))
                r["blocks_bp"] = largest
                rows.append(r)
        print("Development chr", chrom, len(rows), "nominations so far", flush=True)
    check(not jobs, "unvisited source")
    queries.close()
    for stream in streams.values():
        stream.close()
    del q, c
    annotate(files["EDTA"], rows)
    return sizes, rows


def validate(sizes, rows):
    keys = {f"{f}:{c}" for f in p6.gaps.FOUNDERS for c in CHROMS}
    check(set(sizes) == keys and p6.CHROMS == CHROMS, "development inventory")
    order = iter(rows)
    for c in CHROMS:
        for f in p6.gaps.FOUNDERS:
            nq, nc = sizes[f"{f}:{c}"]
            for width in PREFIX:
                for rank, a in grid(f, c, nq, width):
                    r = next(order, None)
                    check(r and (r["founder"], r["chrom"], r["q0"], r["q1"]) ==
                          (f, c, a, a+width), "missing or reordered nomination")
                    if "reject" in r:
                        check(r["reject"] in REASONS and len(r) == 5, "extraction reason")
                        continue
                    diff = r["c1"]-r["c0"]
                    cell = "strict" if width == 100000 else "short"
                    if diff > 100000:
                        cell = "oversize" if width == 100000 and diff <= 110000 else None
                    check(r["rank"] == rank and r["strand"] == "+" and cell == r["cell"]
                          and p6.K <= r["c0"] < r["c1"] <= nc-p6.K, "rank or endpoints")
                    check(all(len(r[k]) == p6.K and not set(r[k])-set("ACGT") and r[k+"_block"]
                              for k in ("left", "right")), "exterior anchors")
                    check(len(r["reverse"]) == 2 and r["reverse"] == sorted(r["reverse"])
                          and all(map(wk.digest, (*p6.p1.fingerprint(r), *r["reverse"]))), "pair hashes")
                    check(len(r["blocks_bp"]) == 2 and all(type(x) is int and x >= 0 for x in r["blocks_bp"])
                          and (cell != "strict" or 0 <= r["edta_bp"] <= width), "challenge evidence")
    check(next(order, None) is None, "extra nomination")


def eligible(r):
    if r["cell"] != "strict":
        return [r["cell"]] if r["cell"] else []
    cells = ["mixed"]
    q, c = p6.wk.lengths(r)
    if abs(q-c) >= RULES["length_delta"]:
        cells.append("large")
    if r["edta_bp"] * 100 >= q * RULES["edta_percent"]:
        cells.append("repeat")
    if min(r["blocks_bp"]) >= RULES["opposing_bp"]:
        cells.append("opposing")
    return cells


def select(rows, prior, targets=TARGET):
    spans = defaultdict(list, {k: list(v) for k, v in prior[0].items()})
    pairs = set(prior[1])
    pools = defaultdict(list)
    decisions, selected, totals = [], [], Counter()
    for i, r in enumerate(rows):
        if "reject" in r:
            decisions.append(r["reject"])
            continue
        cells = eligible(r)
        decisions.append("quota" if cells else "out_of_range")
        for cell in cells:
            pools[cell].append((r["rank"], i))
    for cell, quota in targets.items():
        for _, i in sorted(pools[cell]):
            if totals[cell] >= quota:
                break
            if decisions[i] != "quota":
                continue
            r = rows[i]
            fp = p6.p1.fingerprint(r)
            if fp in pairs or tuple(r["reverse"]) in pairs:
                decisions[i] = "duplicate"
            elif any(p6.gaps.conflict(spans[key], a+p6.K, b-p6.K) for key, a, b in p6.wk.spans(r)):
                decisions[i] = "overlap"
            else:
                for key, a, b in p6.wk.spans(r):
                    insort(spans[key], (a, b))
                pairs.add(fp)
                decisions[i] = "selected_" + cell
                selected.append(i)
                totals[cell] += 1
    after = extend(prior, [rows[i] for i in selected])
    counts = Counter(decisions)
    check(sum(counts.values()) == len(rows) and len(selected) == sum(totals.values()), "accounting")
    return dict(counts=counts, order=selected, shortfall={c: n-totals[c] for c, n in targets.items()},
                after=p6.ledger(*after)), decisions, after


def config():
    with p6.gaps.pinned("sources.tsv").open() as f:
        sources = {r["id"]: r["sha256"] for r in csv.DictReader(f, delimiter="\t")
                   if r["id"] in ("Dryad", "EDTA", "B73", *p6.gaps.FOUNDERS)
                   or r["id"].endswith(tuple(f":chr{c}" for c in CHROMS))}
    return dict(schema="wk-p5-development-1", salt=SALT, prefix=list(map(list, PREFIX.items())),
                targets=TARGET, rules=RULES, sources=sources, prior=PRIOR, p6=p6.LOCK,
                evaluation="unlaunched", scored=0)


def publish(path, records):
    # Interruptions cannot publish a prefix or replace a previously completed ledger.
    with tempfile.NamedTemporaryFile(dir=path.parent, prefix=".p5-") as tmp:
        for row in records:
            tmp.write(encode(row) + b"\n")
        tmp.flush()
        tmp.write(encode(dict(sha256=p6.digest(Path(tmp.name)))) + b"\n")
        tmp.flush()
        os.fsync(tmp.fileno())
        os.link(tmp.name, path)


def generate(cache, path):
    check(path.resolve().parent == DOC and not path.exists(), "use a fresh Epic 6 filename")
    prior = prior_ledger()
    sizes, rows = collect(cache, prior[0])
    validate(sizes, rows)
    audit, reasons, _ = select(rows, prior)
    publish(path, [dict(config(), sizes=sizes), *[dict(r, decision=d) for r, d in zip(rows, reasons)], audit])


def replay(path=EVIDENCE):
    raw = path.read_bytes()
    *body, seal = raw.splitlines(keepends=True)
    check(json.loads(seal) == dict(sha256=sha(b"".join(body))), "ledger seal")
    meta, *rows, audit = map(json.loads, body)
    sizes = meta.pop("sizes")
    check(meta == config(), "changed draw configuration")
    reasons = [r.pop("decision") for r in rows]
    validate(sizes, rows)
    actual, decisions, after = select(rows, prior_ledger())
    check(actual == audit and reasons == decisions, "selection or ledger mismatch")
    check(sha(raw) == LOCK, "changed development ledger; inspect sources or algorithm")
    intact = [r for r in rows if "reject" not in r and r["q1"]-r["q0"] == 100000]
    print("Development only; no scoring. Confirmation unlaunched.")
    print("100 kb intact", len(intact), "above cap", sum(r["c1"]-r["c0"] > 100000 for r in intact))
    print("Nominations", len(rows), audit["counts"], "shortfall", audit["shortfall"])
    for cell in TARGET:
        print(cell, dict(Counter(r["founder"] for r, d in zip(rows, decisions) if d == "selected_"+cell)))
    print("After", audit["after"]["sha256"], sum(audit["after"]["merged"].values()), "merged",
          audit["after"]["pairs"], "fingerprints")
    return after


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    draw = commands.add_parser("generate")
    draw.add_argument("cache", type=Path)
    draw.add_argument("path", type=Path)
    commands.add_parser("replay").add_argument("path", type=Path, nargs="?", default=EVIDENCE)
    args = parser.parse_args()
    if args.command == "generate":
        generate(args.cache, args.path)
    replay(args.path)
