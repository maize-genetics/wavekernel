"""Validate WK16 score/timing streams, emit per-window evaluation TSV and summarize to stderr."""

import csv
import hashlib
import json
import sys
from collections import Counter
from pathlib import Path
from statistics import median

from check_wk16 import check
from maize_panel import digest, require
from wk16_panel import FOLDER, FOUNDERS, LENGTHS

LIMIT = 288
LABELS = (*FOUNDERS, *(f"{f}:decoy" for f in FOUNDERS))
COST_HASH = "22a2ba73a9f461f592168fefc981ff378684bfff2f01152654664cb39dac7847"


def read(path, workers):
    with path.open() as stream:
        header, *records = map(json.loads, stream)
    require(header["schema"] == "wk16-v1" and header["type"] == "run"
            and header["manifest"] == digest(FOLDER / "manifest.jsonl")
            and header["profile"] == "release" and header["parity_verified"]
            and not header["profiling"] and header["backend"] == "Metal"
            and header["encoding"] == "two_bit" and header["score_limit"] == LIMIT
            and header["recovery_workers"] == 4 and header["cpu_workers"] == workers, path)
    return header["adapter"], records


def verify(parity, windows):
    costs = parity["costs"]
    require(parity["type"] == "parity" and not parity["disagreements"]
            and not parity["raw_disagreements"]
            and parity["checks"] == ["forward", "reverse_order", "reverse_complement"]
            and len(costs) == 4 * len(windows)
            and all(type(c) is int and c >= 0 for c in costs)
            and parity["fallback"] == sum(c > LIMIT for c in costs), "incomplete parity")
    canonical = json.dumps(costs, separators=(",", ":")).encode()
    require(hashlib.sha256(canonical).hexdigest() == COST_HASH, "ordered costs differ from frozen DP")
    return costs


def minima(values):
    best = min(values)
    return ",".join(label for label, value in zip(LABELS, values) if value == best)


def ranking(window, costs):
    same = costs[:2]
    fields = dict(locus=window["locus"], decoy=window["decoy"], bp=window["length"],
                  labels=",".join(sorted(window["annotations"])) or "-")
    for i, f in enumerate(FOUNDERS):
        fields[f] = same[i]
        fields[f + "_decoy"] = costs[i+2]
        fields[f + "_margin"] = costs[i+2] - same[i]
    identical = len({window["sequences"][f]["bases"] for f in FOUNDERS}) == 1
    fields.update(identical_founder_bases=identical,
                  founder_gap=abs(same[0]-same[1]), founder_minima=minima(same),
                  all_minima=minima(costs), recovered=",".join(
                      label for label, c in zip(LABELS, costs) if c > LIMIT) or "-")
    return fields


def describe(rows):
    ties = {}
    for n in LENGTHS:
        group = [r for r in rows if r["bp"] == n]
        ties[n] = {r["locus"] for r in group if not r["founder_gap"]}
        print(n, "identical founder sequences", sum(r["identical_founder_bases"] for r in group),
              file=sys.stderr)
        for label in ("all", "repeat_rich", "te_boundary", "both", "-"):
            subset = [r for r in group if label == "all" or label in r["labels"].split(",")
                      or (label == "both" and "," in r["labels"])]
            if not subset:
                print(n, label, "unavailable", file=sys.stderr)
                continue
            print(n, label, len({r["locus"] for r in subset}), "loci; minima",
                  dict(Counter(r["founder_minima"] for r in subset)), "gap median/max",
                  median(r["founder_gap"] for r in subset), max(r["founder_gap"] for r in subset),
                  file=sys.stderr)
            for f in FOUNDERS:
                margins = [r[f + "_margin"] for r in subset]
                print(" ", f, "W/T/L", sum(m > 0 for m in margins), margins.count(0),
                      sum(m < 0 for m in margins), "margin min/median/max",
                      min(margins), median(margins), max(margins), "same/decoy misses",
                      sum(r[f] > LIMIT for r in subset), sum(r[f+"_decoy"] > LIMIT for r in subset),
                      file=sys.stderr)
    print("ties both/short only/long only/neither:", len(ties[150] & ties[1000]),
          len(ties[150] - ties[1000]), len(ties[1000] - ties[150]),
          len({r["locus"] for r in rows} - ties[150] - ties[1000]), file=sys.stderr)
    print("verified duplicates: unavailable", file=sys.stderr)


def timings(records, windows, costs):
    require(len(records) == 3, "incomplete mixture run")
    for record, length in zip(records, (*LENGTHS, None)):
        ids = [4*i+j for i, w in enumerate(windows) if w["split"] == "performance"
               and length in (None, w["length"]) for j in range(4)]
        n = len(ids)
        misses = sum(costs[i] > LIMIT for i in ids)
        trials = record["trials"]
        require(record["type"] == "mixture" and record["length"] == length
                and record["ids"] == ids and len(trials) == 10, "bad mixture membership")
        ratios = []
        for i, t in enumerate(trials):
            require(t["trial"] == i and t["cpu_first"] == (i % 2 == 0)
                    and t["cpu_ns"] > 0 and t["metal_ns"] > 0
                    and t["gpu_completed"] == n-misses and t["fallback_count"] == misses
                    and 0 <= t["fallback_ns"] <= t["metal_ns"]
                    and bool(t["fallback_ns"]) == bool(misses), t)
            ratios.append(t["cpu_ns"] / t["metal_ns"])
        outcome = "inconclusive"
        if misses < n:
            if sum(r > 1.05 for r in ratios) >= 8:
                outcome = "metal"
            elif sum(r < 1/1.05 for r in ratios) >= 8:
                outcome = "cpu"
        print(length or "mixed", n, "pairs", misses, "misses", outcome, "CPU/Metal/recovery us",
              *(median(t[k] for t in trials)/1000 for k in ("cpu_ns", "metal_ns", "fallback_ns")),
              "CPU/Metal pairs/s", *(round(median(n*1e9/t[k] for t in trials))
                                    for k in ("cpu_ns", "metal_ns")), file=sys.stderr)


def report(scores, mixtures):
    windows = check()
    adapter, (parity,) = read(scores, 1)
    device, records = read(mixtures, 10)
    require(device == adapter, "different adapters")
    costs = verify(parity, windows)
    timings(records, windows, costs)
    rows = [ranking(w, costs[4*i:4*i+4]) for i, w in enumerate(windows) if w["split"] == "evaluation"]
    describe(rows)
    writer = csv.DictWriter(sys.stdout, fieldnames=list(rows[0]), delimiter="\t", lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)


if __name__ == "__main__":
    report(*map(Path, sys.argv[1:]))
