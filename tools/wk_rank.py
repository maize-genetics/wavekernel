"""Replay one WK25/26 pilot. No scoring, timing decisions or confirmation reader."""
import argparse
from collections import Counter, defaultdict
import gzip
from hashlib import sha256
import json
from math import ceil
from pathlib import Path
from statistics import median

from check_wk24 import LOCK, ORACLE, ORACLE_SHA, PANEL, digest, read, require

PILOT = Path("docs/handoffs/evidence/WK25-26-pilot.jsonl.gz")
SHA = "db69e0e016c5b36ca52f52ad282002f948ee9a123d5aa477f6b0ac81e5173630"
EVALUATION = "97032ddee496b328092fb0bf43b79c7da64e79fd0a164f9b771734829c017276"
SYNTHETIC = {"boundary": [65, 65, 64, 63, 63], "all_miss": [70, 69, 65, 66, 65],
             "zero": [0, 65, 0, 1], "length": [2, 2, 3, 4]}
PHASES = ("short_ns", "full_ns", "materialize_ns", "assemble_ns", "elapsed_ns")


def load(path=PILOT):
    if path == PILOT:
        require(digest(path) == SHA, "changed pilot")
    with (gzip.open if path.suffix == ".gz" else open)(path, "rt") as f:
        return [json.loads(line) for line in f]


def panel(split):
    require(split in ("development", "evaluation"), "unexpected split")
    locks = PANEL / "SHA256SUMS"
    require(digest(locks) == LOCK, "WK24 lock")
    path = PANEL / f"{split}.jsonl"
    require(f"{digest(path)}  {path.name}" in locks.read_text().splitlines(), split)
    rows = read(path)
    index = {r["query"]: r["windows"][1]["sequences"] for r in rows}
    for row in rows:
        query = row["query"]
        ids = [c["id"] for c in row["candidates"]]
        labels = sorted(row["windows"][1]["annotations"])
        lengths = []
        for cid in ids:
            name, locus = cid.split("@")
            lengths.append(abs(index[query]["B73"]["length"] - index[locus][name]["length"]))
        yield query, ids, lengths, labels


def winners(ids, costs):
    best = min(costs)
    return [i for i, c in zip(ids, costs) if c == best]


def expected(row, lengths, method):
    ids, costs = row["ids"], row["full"]
    short = method in ("short", "refine")
    use_short = short and (method == "short" or len(winners(ids, row["short"])) == 1)
    work = None
    if method in ("running", "fixed", "metal"):
        best = costs[0]
        skips = attempts = misses = 0
        for cost, d in zip(costs[1:], lengths[1:]):
            if d and d + 1 > best:
                skips += 1
                continue
            attempts += 1
            misses += cost > (best if method == "running" else 64)
            if method == "running":
                best = min(best, cost)
        work = dict(length_skips=skips, attempts=attempts, misses=misses,
                    recovered=misses if method != "running" and min(costs) > 64 else 0)
    return dict(short=short, full_cost=None if use_short else min(costs),
                winners=winners(ids, row["short"] if use_short else costs), work=work)


def comparison(row, out):
    truth = set(winners(row["ids"], row["full"]))
    pred = set(out["winners"])
    n = len(row["ids"])
    full = out["full_cost"] is not None
    return dict(groups=1, agree=pred == truth, unresolved=not pred,
                reversal=bool(pred) and not pred & truth, tied=len(pred) > 1,
                missed_tie=len(truth) > 1 and bool(truth - pred),
                spurious_tie=len(pred) > 1 and bool(pred - truth),
                omitted=len(truth - pred), extra=len(pred - truth),
                escalated=out["short"] and full, short_pairs=n * out["short"],
                avoided_full=n * (not full), **(out["work"] or {}))


def replay(rows, detail=False):
    meta, *data = rows
    require(meta["limit"] == 64 and meta["workers"] == 10 and meta["setup_ns"] > 0
            and type(meta["metal"]) is bool and type(meta["evaluation"]) is bool, "setup")
    require(digest(ORACLE) == ORACLE_SHA, "development oracle")
    development = read(ORACLE)
    stream = iter(data)
    result = {"setup_ns": meta["setup_ns"]}
    for split in ["synthetic", "development"] + (["evaluation"] if meta["evaluation"] else []):
        methods = ["full", "pool", "running", "fixed"] + (["metal"] if meta["metal"] else [])
        if split == "synthetic":
            inputs = [(q, list(map(str, range(len(c)))),
                       [0, 1, 2, 3] if q == "length" else [0] * len(c), [])
                      for q, c in SYNTHETIC.items()]
        else:
            inputs = list(panel(split))
            methods += ["short", "refine"]
        refs = []
        for j, (query, ids, lengths, _) in enumerate(inputs):
            row = next(stream, {})
            require(row.get("split") == split and row["query"] == query and row["ids"] == ids,
                    "locus or candidate order")
            if split == "synthetic":
                require(row["short"] is None and row["full"] == SYNTHETIC[query], query)
            else:
                for i, key in enumerate(("short", "full")):
                    costs = row[key]
                    require(len(costs) == len(ids) and all(type(c) is int and c >= 0 for c in costs),
                            "invalid costs")
                    if split == "development":
                        oracle = development[2*j+i]
                        require(oracle["query"] == query and oracle["ids"] == ids
                                and costs == oracle["costs"], "WK24 costs")
            require(all(c >= d + bool(d) for c, d in zip(row["full"], lengths)), "length bound")
            refs.append(row)
        if split == "evaluation":
            require(sha256(json.dumps(refs, sort_keys=True).encode()).hexdigest() == EVALUATION,
                    "changed evaluation oracle")
        totals = defaultdict(Counter)
        timing = defaultdict(list)
        tails = defaultdict(list)
        strata = defaultdict(lambda: defaultdict(Counter))
        loci = defaultdict(dict)
        for trial in range(10):
            shift = trial // 2 % len(methods)
            order = methods[shift:] + methods[:shift]
            if trial % 2:
                order.reverse()
            for pos, method in enumerate(order):
                record = next(stream, {})
                require(record.get("split") == split and record["trial"] == trial
                        and record["position"] == pos and record["method"] == method
                        and len(record["calls"]) == len(inputs), "paired coverage")
                phases = Counter()
                for ref, info, (out, times) in zip(refs, inputs, record["calls"]):
                    query, ids, lengths, labels = info
                    require(out == expected(ref, lengths, method), f"outcome: {method} {query}")
                    require(set(times) == set(PHASES) and times["elapsed_ns"] > 0
                            and all(type(t) is int and t >= 0 for t in times.values())
                            and (out["short"] or not times["short_ns"])
                            and (out["full_cost"] is not None or not times["full_ns"]), "timing")
                    phases.update(times)
                    tails[method].append(times["elapsed_ns"])
                    if trial == 0:
                        counts = comparison(ref, out)
                        totals[method].update(counts)
                        if detail:
                            loci[query][method] = dict(counts, winners=out["winners"])
                            for key in [f"n={len(ids)}", "full+short" if ref["short"] else "full",
                                        *(labels or ["unlabelled"])]:
                                strata[key][method].update(counts)
                timing[method].append(phases)
        for method, samples in timing.items():
            totals[method].update({p: median(s[p] for s in samples) for p in PHASES})
            t = sorted(tails[method])
            totals[method]["group_p95_ns"] = t[ceil(.95 * len(t)) - 1]
        result[split] = dict(totals)
        if detail:
            result[split].update(strata=strata, loci=loci)
    require(not list(stream), "unexpected extra rows")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=Path, nargs="?", default=PILOT)
    parser.add_argument("--detail", action="store_true")
    args = parser.parse_args()
    print(json.dumps(replay(load(args.path), args.detail), indent=2))
