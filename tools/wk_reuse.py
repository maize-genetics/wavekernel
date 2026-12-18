"""P2: exact-content census, or diagnostic reuse curves for one release launch."""
import argparse
import csv
import json
import math
import sys
from collections import Counter, defaultdict
from pathlib import Path
from statistics import median

import wk_adaptive as adaptive
import wk_prescreen as prescreen
from check_maize_gaps import GOLD, locked_summary
from check_wk24 import LOCK, PANEL, digest, read, require
from maize_gaps import CELLS, sha
from wk_controls import check, load


METHODS = ["single", "pool", "length_bypass", "unmasked", "masked",
           "cold_unmasked", "cold_masked", "warm_unmasked", "warm_masked"]
PHASES = ["build_ns", "lookup_ns", "candidate_ns", "chain_ns"]
# Ordered work descriptions, input hashes and inline WFA2 costs for WK24
# development prefixes, full groups and synthetic groups (no evaluation).
GROUP_ORACLE = "94534662bb407423240d3a13f5e59922a4db1582d07d2fe4ce280dd374060b91"


def census():
    locked_summary()
    for split in ("development", "evaluation"):
        cells = defaultdict(list)
        with (GOLD / "panel" / f"{split}.tsv").open() as f:
            for row in csv.DictReader(f, delimiter="\t"):
                cells[row["cell"]].append((row["query_sha256"], row["candidate_sha256"]))
        for cell, pairs in cells.items():
            yield f"{split}-{cell}", pairs
        yield f"{split}-all-content", [p for rows in cells.values() for p in rows]

    # Only WK24 development. Resolve partner links in manifest order.
    require(digest(PANEL / "SHA256SUMS") == LOCK, "changed WK24 lock")
    path = PANEL / "development.jsonl"
    sums = [s.split() for s in (PANEL / "SHA256SUMS").read_text().splitlines()]
    require([digest(path), path.name] in sums, "changed WK24 development")
    groups = {r["query"]: r for r in read(path)}
    for i, bp in enumerate((150, 1000)):
        pairs = []
        eight = []
        for group in groups.values():
            q = group["windows"][i]["sequences"]["B73"]["sha256"]
            candidates = []
            for candidate in group["candidates"]:
                name, locus = candidate["id"].split("@")
                c = groups[locus]["windows"][i]["sequences"][name]["sha256"]
                candidates.append((q, c))
            pairs.extend(candidates)
            if len(candidates) == 8:
                eight.append(candidates)
        yield f"wk24-dev-{bp}", pairs
        for n in (1, 2, 4, 8):
            yield f"wk24-dev-{bp}-x{n}", [p for group in eight for p in group[:n]]


def report_census():
    print("cell\tpairs\tqueries\tcandidates\tdistinct_pairs\tquery_fanout\tcandidate_fanout")
    for cell, pairs in census():
        q, c = map(Counter, zip(*pairs))
        print(cell, len(pairs), len(q), len(c), len(set(pairs)),
              dict(sorted(Counter(q.values()).items())),
              dict(sorted(Counter(c.values()).items())), sep="\t")


def break_even(build, windows, uncached, warm, screened):
    """Compare per-window construction with per-screen savings before build."""
    if not windows or not screened or uncached <= warm:
        return None
    return math.ceil((build / windows) / ((uncached - warm) / screened))


def name(work):
    if "gaps" in work:
        return work["gaps"]["cell"]
    if "development" in work:
        return f'wk24-{work["development"]}-all'
    if "founder_prefix" in work:
        prefix = work["founder_prefix"]
        return f'wk24-{prefix["bp"]}-x{prefix["comparisons"]}'
    return f'synthetic-4000-x{work["synthetic_reuse"]}'


def metrics(work, arms, calls, method):
    a = arms[method]
    n = a["cpu"] + a["gpu"]
    phase = a["median_call"]
    result = dict(cell=name(work), method=method, pairs=n, median_ns=a["ns"]["median"],
                  p95_ns=a["ns"]["max"], pairs_s=round(a["pairs_per_second"], 2),
                  gpu_completed=a["gpu"]-a["recovered"], recovered=a["recovered"],
                  grouping_ns=phase["grouping_ns"], cpu_ns=phase["cpu_ns"],
                  dispatch_ns=median(sum(s["dispatch_ns"] for s in c["stages"]) for c in calls),
                  recovery_ns=phase["recovery_ns"], restore_ns=phase["restore_ns"])
    base = method.split("_", 1)[-1] if method.startswith(("cold_", "warm_")) else method
    unmasked = method.replace("masked", "unmasked") if base == "masked" else method
    for label, control in [("length", "length_bypass"), ("uncached", base),
                           ("unmasked", unmasked)]:
        vs = a["vs"].get(control, {})
        result[label+"_wins"] = vs.get("wins", "NA")
    if method.startswith(("cold_", "warm_")):
        profiles = [c["index"] for c in calls]
        windows, size = profiles[0]["windows"], profiles[0]["index_bytes"]
        screened = a["screen"]["screened"]
        expected = (screened if "gaps" in work else 48 if "development" in work
                    else 12 if "founder_prefix" in work else 32)
        check(windows == expected <= screened and bool(windows) == bool(size),
              "invalid index size")
        for c, p in zip(calls, profiles):
            check((windows, size) == (p["windows"], p["index_bytes"])
                  and all(p[k] >= 0 for k in PHASES)
                  and sum(p[k] for k in PHASES) <= c["grouping_ns"]
                  and (method.startswith("cold_") or not p["build_ns"]), "invalid index phases")
        result.update(screened=screened, windows=windows,
                      bytes_per_window=round(size/windows, 1) if windows else "NA")
        result.update({k: median(p[k] for p in profiles) for k in PHASES})
        if method.startswith("cold_") and screened:
            uncached = arms[base]["median_call"]["grouping_ns"]
            warm = arms["warm_"+base]["median_call"]["grouping_ns"]
            estimate = break_even(result["build_ns"], windows, uncached, warm, screened)
            result["estimated_comparisons"] = "none" if estimate is None else estimate
    return result


def report(run):
    header = run[0]
    evaluation = header["mode"] == "index_reuse_evaluation"
    split = "evaluation" if evaluation else "development"
    check(header["mode"] in ("index_reuse", "index_reuse_evaluation")
          and header["methods"] == METHODS and header["limits"] == [288]
          and header["encoding"] == "two_bit" and header["backend"] == "Metal"
          and header["build"]["profile"] == "release" and header["parity_verified"]
          and not header["mock"] and header["warmups"] == 2 and header["trials"] == 10
          and header["engine_workers"] ==
          dict(single=1, pool=10, metal_recovery=10, split_shared_pool=10),
          "wrong study or configuration")
    workloads = [r for r in run if r["type"] == "workload"]
    gaps = workloads[:len(CELLS)]
    check(sha(json.dumps(gaps, sort_keys=True, separators=(",", ":"))) == prescreen.ORACLES[split],
          "changed maize-gaps inputs or WFA2 costs")
    if not evaluation:
        grouped = workloads[len(CELLS):]
        check(sha(json.dumps(grouped, sort_keys=True, separators=(",", ":"))) == GROUP_ORACLE,
              "changed grouped inputs or WFA2 costs")
    check([w["work"] for w in workloads] == header["plan"]
          and len(workloads) == (9 if evaluation else 25), "incomplete plan")
    _, lengths = prescreen.metadata(split)
    check(len(run) == 3 + len(workloads)*(1 + len(METHODS)*10), "incomplete trial stream")
    rows = iter(run[1:])
    before = next(rows)
    output = []
    for w in workloads:
        trials = [next(rows) for _ in range(1 + len(METHODS)*10)]
        calls = {m: [r["calls"][0] for r in trials[1:] if r["method"] == m] for m in METHODS}
        check(all(len(c) == 10 for c in calls.values()), "wrong trial counts")
        frozen = {m: adaptive.signature(c[0]) for m, c in calls.items()}
        for m in ("masked", "unmasked"):
            check(frozen[m] == frozen["cold_"+m] == frozen["warm_"+m], "changed routing")
        arms = adaptive.cell(iter(trials), METHODS, w, frozen, 1)
        work = w["work"]
        if "gaps" in work:
            prescreen.audit({m: arms[m] for m in METHODS[:5]}, lengths[name(work)], w["optimal_costs"])
        output.extend(metrics(work, arms, calls[m], m) for m in METHODS)
    after = next(rows)
    check(before["type"] == after["type"] == "telemetry"
          and before["point"] == "before" and after["point"] == "after"
          and next(rows, None) is None, "missing telemetry or extra records")
    return output


def write_metrics(data, stream):
    fields = list(dict.fromkeys(k for row in data for k in row))
    writer = csv.DictWriter(stream, fields, delimiter="\t", lineterminator="\n", restval="NA")
    writer.writeheader()
    writer.writerows(data)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launch", nargs="?", type=Path)
    args = parser.parse_args()
    if args.launch:
        write_metrics(report(load(args.launch)), sys.stdout)
    else:
        report_census()
