"""P3: audit one sparse-screen launch and emit diagnostic TSV, never a win claim."""
import argparse
import json
import sys
from pathlib import Path
from statistics import median

import wk_adaptive as adaptive
import wk_prescreen as prescreen
from maize_gaps import CELLS, sha
from wk_controls import ROOT, check, load
from wk_reuse import write_metrics


CONTROLS = ["single", "pool", "length_bypass", "sketch_route"]
OFFLINE = ["replay_unmasked", "replay_masked", "oracle_misses"]
SCREENS = [f"{kind}{rate}{mask}" for rate in (32, 64)
           for kind in ("chain", "containment") for mask in ("", "_masked")]
METHODS = CONTROLS + OFFLINE + SCREENS
PHASES = ["allocation_ns", "extraction_ns", "counting_ns", "matching_ns", "chaining_ns"]


def profile(method, calls, eligible, bases, samples):
    """Check the same seeds were used before either masking or chaining."""
    first = calls[0]["sparse"]
    counts = {k: v for k, v in first.items() if not k.endswith("_ns")}
    for call in calls:
        p = call["sparse"]
        check(all(type(v) is int and v >= 0 for v in p.values())
              and counts == {k: v for k, v in p.items() if not k.endswith("_ns")}
              and p["screened"] == eligible == call["gpu_assigned"] + p["routed"]
              and p["routed"] + p["repeat_fallback"] + p["sparse_fallback"] + p["capped"] <= eligible
              and p["excluded_keys"] <= p["query_seeds"]
              and (method.endswith("_masked") or not p["excluded_keys"]),
              "invalid sparse counts")
        check(sum(p[k] for k in PHASES) <= p["scan_ns"] <= call["grouping_ns"]
              and bool(p["scan_ns"]) == bool(eligible)
              and (method.startswith("chain") or not (p["chaining_ns"] or p["capped"])),
              "invalid sparse timings")
    rate = 32 if "32" in method else 64
    seeds = counts["query_seeds"], counts["candidate_seeds"]
    check(samples.setdefault(rate, seeds) == seeds
          and all(s <= b for s, b in zip(seeds, bases)), "different sparse samples")
    result = {k: median(c["sparse"][k] for c in calls) for k in PHASES + ["scan_ns"]}
    result.update(counts, scan_ns_per_eligible=round(result["scan_ns"]/eligible, 2) if eligible else "NA")
    for side, s, b in zip(("query", "candidate"), seeds, bases):
        result[side+"_seeds_per_kb"] = round(1000*s/b, 2) if b else "NA"
    return result


def summarize(cell, sizes, arms, calls, reference, key, offline=OFFLINE):
    base = arms["length_bypass"]
    eligible = base["gpu"]
    bases = [sum(p[i] for p in sizes if abs(p[0]-p[1]) < 288) for i in (0, 1)]
    possible = eligible - base["recovered"]
    samples = {}
    for method, a in arms.items():
        completed = a["gpu"] - a["recovered"]
        caught = base["recovered"] - a["recovered"]
        diverted = possible - completed
        check(0 <= completed <= possible and 0 <= caught <= base["recovered"]
              and a["stages"] == ([(288, a["gpu"], a["recovered"])] if a["gpu"] else []),
              "invalid eligibility or recovery")
        if method == "oracle_misses":
            check(not a["recovered"] and not diverted, "wrong offline labels")
        elif method in OFFLINE or method == "sketch_route":
            old = reference[key, method.removeprefix("replay_")]
            check(all(a[k] == old[k] for k in ("cpu", "gpu", "recovered", "buckets", "stages")),
                  "routing differs from frozen prescreen")
        phase = a["median_call"]
        row = dict(cell=cell, method=method, offline=int(method in offline), pairs=len(sizes),
                   median_ns=a["ns"]["median"], p95_ns=a["ns"]["max"],
                   pairs_s=round(a["pairs_per_second"], 2), eligible=eligible,
                   eligible_misses=base["recovered"], gpu_completed=completed,
                   recovered=a["recovered"], caught=caught, diverted=diverted,
                   grouping_ns=phase["grouping_ns"], copy_ns=phase["copy_ns"],
                   cpu_ns=phase["cpu_ns"], recovery_ns=phase["recovery_ns"],
                   restore_ns=phase["restore_ns"],
                   dispatch_ns=median(sum(s["dispatch_ns"] for s in c["stages"])
                                      for c in calls[method]))
        if method in SCREENS:
            row.update(profile(method, calls[method], eligible, bases, samples))
        unmasked = {"replay_masked": "replay_unmasked", "masked": "unmasked"}.get(
            method, method.removesuffix("_masked"))
        for label, control in [("length", "length_bypass"), ("pool", "pool"),
                               ("single", "single"), ("unmasked", unmasked)]:
            vs = a["vs"].get(control, {})
            row[label+"_wins"] = vs.get("wins", "NA")
        yield row


def launch_cells(run, mode, methods, offline, controls):
    """Shared validation for the worker-matched P3 and selective launches."""
    h = run[0]
    evaluation = h["mode"] == mode+"_evaluation"
    split = "evaluation" if evaluation else "development"
    check(h["mode"] in (mode, mode+"_evaluation")
          and h["schema"] == "wavekernel-adaptive-v1" and h["source"] == "maize_gaps_"+split
          and h["methods"] == methods and h["offline_only"] == offline
          and h["limits"] == [288] and h["encoding"] == "two_bit" and h["backend"] == "Metal"
          and h["lanes"] == 64 and h["pairs_per_workgroup"] == 1
          and h["build"]["profile"] == "release" and h["parity_verified"] and not h["mock"]
          and h["timing"] == "paired_host_end_to_end" and h["warmups"] == 2 and h["trials"] == 10
          and h["revision"] and h["binary_sha256"] and h["host_label"]
          and h["engine_workers"] == dict(single=1, pool=10, metal_recovery=10, split_shared_pool=10),
          f"invalid {mode} configuration")
    workloads = [r for r in run if r["type"] == "workload"]
    check(sha(json.dumps(workloads, sort_keys=True, separators=(",", ":"))) == prescreen.ORACLES[split]
          and h["plan"] == [w["work"] for w in workloads], "wrong input or WFA2 oracle")
    check(len(run) == 3 + len(CELLS)*(1 + len(methods)*10), "incomplete launch")
    check(all(r["type"] == "telemetry" and r["point"] == point
              for r, point in [(run[1], "before"), (run[-1], "after")]), "missing telemetry")
    archive = ROOT / "prescreen" / ("eval-a.jsonl.gz" if evaluation else "dev.jsonl.gz")
    reference = {(r["checksum"], r["method"]): adaptive.signature(r["calls"][0])
                 for r in load(archive) if r["type"] == "trial" and r["trial"] == 0}
    _, sizes = prescreen.metadata(split)
    rows = iter(run[2:-1])
    for w in workloads:
        cell = w["work"]["gaps"]["cell"]
        trials = [next(rows) for _ in range(1 + len(methods)*10)]
        calls = {m: [r["calls"][0] for r in trials[1:] if r["method"] == m] for m in methods}
        check(all(len(c) == 10 for c in calls.values()), "wrong trial counts")
        frozen = {m: adaptive.signature(c[0]) for m, c in calls.items()}
        arms = adaptive.cell(iter(trials), methods, w, frozen, 1)
        prescreen.audit({m: arms[m] for m in controls}, sizes[cell], w["optimal_costs"])
        yield cell, sizes[cell], arms, calls, reference, w["checksum"], trials[1:]


def report(run):
    cells = launch_cells(run, "sparse_screen", METHODS, OFFLINE, CONTROLS)
    return [row for *args, _ in cells for row in summarize(*args)]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launch", type=Path)
    args = parser.parse_args()
    write_metrics(report(load(args.launch)), sys.stdout)
