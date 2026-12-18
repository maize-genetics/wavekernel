"""Replay a WK22, WK23 or WK28 session; never pool trials across launches."""

import argparse
import hashlib
import json
import math
import re
from pathlib import Path
from statistics import median

from wk_controls import EVIDENCE, check, compare, load, spread


PILOTS = {
    "progressive": ("WK22", "c37f97f2d4fb1822721f89db68913adea37617272479ab04f08ffa22ead89bda"),
    "similarity": ("WK23", "1733849b067b723afa2ca7a7d3a2d7ef79e57889d964e914df53215ac1fa4206"),
    "hybrid": ("WK28", "870400fda42496e2881e0c14f0254d571c1a922aa3bb97cf83d6f380f63cb5b3"),
}
CPU = {"single", "pool"}


def pilot(mode):
    name, digest = PILOTS[mode]
    path = EVIDENCE / f"{name}-pilot.jsonl.gz"
    check(hashlib.sha256(path.read_bytes()).hexdigest() == digest, "changed pilot")
    return load(path)


def signature(call):
    stages = [(s["limit"], s["submitted"], s["misses"]) for s in call["stages"]]
    result = dict(cpu=call["cpu_assigned"], gpu=call["gpu_assigned"],
                  recovered=call["recovered"], buckets=call["buckets"], stages=stages)
    for field in ("screen", "certified", "gpu_completed"):
        if field in call:
            result[field] = call[field]
    return result


def cell(rows, methods, expected, frozen, count):
    check(next(rows, None) == expected, "missing or changed input, checksum or WFA2 costs")
    n = len(expected["optimal_costs"])
    times = {m: [] for m in methods}
    calls = {m: [] for m in methods}
    for trial in range(10):
        i = trial // 2 % len(methods)
        order = methods[i:] + methods[:i]
        if trial % 2:
            order.reverse()
        for pos, m in enumerate(order):
            row = next(rows, None)
            check(row and row["type"] == "trial" and row["checksum"] == expected["checksum"]
                  and (row["trial"], row["position"], row["method"]) == (trial, pos, m),
                  "missing or reordered paired trial")
            check(len(row["calls"]) == count and row["elapsed_ns"] >=
                  sum(c["elapsed_ns"] for c in row["calls"]) > 0, "invalid stream")
            for c in row["calls"]:
                check(signature(c) == frozen[m] and c["gpu_assigned"] + c["cpu_assigned"] == n,
                      "changed ownership, buckets, stages or recovery")
                check(c["elapsed_ns"] > 0 and all(0 <= v <= c["elapsed_ns"]
                      for k, v in c.items() if k.endswith("_ns"))
                      and all(0 < s["dispatch_ns"] <= c["elapsed_ns"] for s in c["stages"])
                      and (m == "concurrent" or not c["overlap_ns"])
                      and bool(c["recovery_ns"]) == bool(c["recovered"]), "invalid call phases")
            times[m].append(row["elapsed_ns"] / count)
            calls[m].extend(row["calls"])

    best_fixed = [min(t) for t in zip(*(times[k] for k in ("single", "pool", "metal") if k in times))]
    arms = {}
    for m, ts in times.items():
        latencies = sorted(c["elapsed_ns"] for c in calls[m])
        phases = {k: median(c[k] for c in calls[m]) for k in calls[m][0] if k.endswith("_ns")}
        if "gpu_completed" in frozen[m]:
            phases["dispatch_ns"] = median(sum(s["dispatch_ns"] for s in c["stages"])
                                           for c in calls[m])
        arms[m] = dict(**frozen[m], ns=spread(ts), pairs_per_second=median(n * 1e9 / t for t in ts),
                       p95_ns=latencies[math.ceil(.95 * len(latencies)) - 1], max_ns=latencies[-1],
                       median_call=phases, retries=sum(s[1] for s in frozen[m]["stages"][1:]),
                       vs={k: compare(times[k], ts) for k in methods if k != m})
        if m == "sketch_route":
            arms[m]["regret_ns"] = spread([t - b for t, b in zip(ts, best_fixed)])
    return arms


def report(runs, diagnostic=False):
    h = runs[0][0]
    reference = pilot(h["mode"])
    mutable = {"session", "cold_ns"}
    config = {k: v for k, v in h.items() if k not in mutable}
    check(all({k: v for k, v in rows[0].items() if k not in mutable} == config for rows in runs),
          "mixed binaries, hosts or configurations")
    check(len({r[0]["session"] for r in runs}) == len(runs), "duplicate session")
    check(all(h[k] == v for k, v in reference[0].items() if k not in mutable | {
        "binary_sha256", "host_label", "rested", "versions", "os", "memory_bytes",
        "chip", "adapter", "adapter_limits", "device_limits"
    }) and h["host_label"] and re.fullmatch("[0-9a-f]{64}", h["binary_sha256"]),
          "invalid experiment configuration")
    if not diagnostic:
        check(len(runs) >= 2 and h["rested"] is True, "need independent rested launches")
    workloads = [row for row in reference if row["type"] == "workload"]
    frozen = {(r["checksum"], r["method"]): signature(r["calls"][0]) for r in reference
              if r["type"] == "trial" and r["trial"] == 0}
    sessions = []
    power = set()
    for run in runs:
        rows = iter(run[1:])
        cells = {}
        for point in ("before", "after"):
            obs = next(rows, None)
            check(obs and obs["type"] == "telemetry" and obs["point"] == point, "missing telemetry")
            power.add((obs.get("power_source"), obs.get("power_settings")))
            if point == "before":
                for w in workloads:
                    key = w["checksum"]
                    expected = {m: frozen[key, m] for m in h["methods"]}
                    cells[key] = cell(rows, h["methods"], w, expected, 4 if h["mode"] == "hybrid" else 1)
        check(next(rows, None) is None, "extra records")
        sessions.append(cells)
    stable = len(power) == 1 and all(next(iter(power)))
    decisions = {}
    for key, arms in sessions[0].items():
        for method, arm in arms.items():
            for control in arm["vs"]:
                comparisons = [s[key][method]["vs"][control] for s in sessions]
                eligible = all(k in CPU or arms[k]["gpu"] > arms[k]["recovered"]
                               for k in (method, control))
                if diagnostic or not stable or not eligible:
                    winner = "untested"
                elif all(p["wins"] >= 8 for p in comparisons):
                    winner = method
                elif all(p["losses"] >= 8 for p in comparisons):
                    winner = control
                else:
                    winner = "inconclusive"
                decisions.setdefault(key, {}).setdefault(method, {})[control] = winner
    return dict(mode=h["mode"], stable_power=stable, sessions=sessions, decisions=decisions,
                inputs={w["checksum"]: w["work"] for w in workloads})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", nargs="+", type=Path)
    parser.add_argument("--diagnostic", action="store_true", help="allow one launch; no decisions")
    parser.add_argument("--detail", action="store_true", help="full JSON including per-call metrics")
    args = parser.parse_args()
    result = report([load(path) for path in args.files], args.diagnostic)
    if args.detail or not args.diagnostic:
        print(json.dumps(result, indent=2))
    else:
        for session in result["sessions"]:
            for checksum, arms in session.items():
                print(checksum, "median ms/call", *(f"{m}={a['ns']['median']/1e6:.4f}"
                                                    for m, a in arms.items()))
