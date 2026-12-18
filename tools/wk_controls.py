"""Replay WK20/WK21 JSONL[.gz]; report each session before comparing sessions."""

import argparse
import gzip
import hashlib
import json
import re
from collections import defaultdict
from pathlib import Path
from statistics import median

from wk08 import check


ROOT = Path(__file__).resolve().parents[1] / "docs/handoffs"
EVIDENCE = ROOT / "evidence"
PILOTS = {
    "packed_limits": ("WK20-pilot.jsonl.gz", "ac1c5e20d79674e83eaeda93ca67d6aedf12c35e7acb4dd99f54047df54e6a3e"),
    "metal_variance": ("WK21-pilot.jsonl.gz", "bb464cb8bc7888ca99afdb50cd8c6b7f13fe68d82d847b7950e9b4df07dc5ac0"),
}
STORAGE = {32: 1920, 64: 3712, 128: 7296, 288: 16256}
BASELINE = "two_bit_288"


def load(path):
    with (gzip.open if path.suffix == ".gz" else open)(path, "rt") as f:
        return [json.loads(line) for line in f]


def pilot(mode):
    filename, digest = PILOTS[mode]
    path = EVIDENCE / filename
    check(hashlib.sha256(path.read_bytes()).hexdigest() == digest, "changed pilot")
    return load(path)


def validate_run(h, frozen, variance):
    requested = frozen["requested"]
    budget = h["device_limits"]["max_compute_workgroup_storage_size"]
    supported = [m for m in requested if STORAGE.get(m.get("limit"), 0) <= budget]
    skipped = [dict(method=m, reason="exceeds granted workgroup storage")
               for m in requested if m not in supported]
    storage = {str(m["limit"]): STORAGE[m["limit"]] for m in supported if "limit" in m}
    check(h["schema"] == "wavekernel-controls-v1" and h["type"] == "run"
          and h["mode"] == frozen["mode"] and h["plan"] == frozen["plan"]
          and h["requested"] == requested and h["methods"] == supported
          and h["skipped"] == skipped and storage == h["workgroup_storage_bytes"]
          and (not variance or not skipped) and len(supported) > 1
          and h["lanes"] == 64 and h["pairs_per_workgroup"] == 1
          and h["workers"] == 10 and h["engine_workers"] == dict(single=1, pool=10, metal_recovery=4)
          and h["trials"] == 10 and h["warmups"] == 2 and not h["mock"]
          and h["source"] == "synthetic" and h["timing"] == "paired_host_end_to_end"
          and h["build"]["gpu"] and h["build"]["wfa2"] and h["build"]["profile"] == "release"
          and h["parity_verified"] is True and h["backend"] == "Metal"
          and h["chip"] == h["adapter"] == "Apple M5" and h["host_label"]
          and re.fullmatch("[0-9a-f]{64}", h["binary_sha256"])
          and h["os"] and h["memory_bytes"] > 0 and h["session"] > 0, "invalid configuration")
    cold = h["cold_ns"]
    check(set(cold) == {"single", "pool", "metal"} | {f"metal_{i}" for i in range(2, len(supported))}
          and all(t > 0 for t in cold.values()), "incomplete cold timings")
    if variance:
        check(h["timestamp_period_ns"] is None or h["timestamp_period_ns"] > 0, "timestamp period")


def spread(values):
    xs = sorted(values)
    return dict(min=xs[0], q1=xs[2], median=median(xs), q3=xs[7], max=xs[-1])


def compare(control, candidate):
    ratios = [a / b for a, b in zip(control, candidate)]
    return dict(ratio=spread(ratios), wins=sum(x > 1.05 for x in ratios),
                losses=sum(x < 1 / 1.05 for x in ratios))


def method_name(method):
    if method["engine"] != "metal":
        return method["engine"]
    return f"{method['extension']}_{method['limit']}"


def cell(records, h, expected, missing, condition):
    row = next(records, None)
    check(row == expected, "missing or changed workload, input checksum or WFA2 costs")
    costs = row["optimal_costs"]
    n = row["control"]["cell"]["pairs"]
    check(not row["mock"] and len(costs) == n, "invalid oracle")
    methods = h["methods"]
    miss_counts = {limit: sum(c > limit for c in costs) for limit in STORAGE}
    times = defaultdict(list)
    recovery = defaultdict(list)
    completed = {}
    compute = []
    for t in range(10):
        i = (t // 2) % len(methods)
        order = methods[i:] + methods[:i]
        if t % 2:
            order.reverse()
        for pos, method in enumerate(order):
            trial = next(records, None)
            check(trial and trial["type"] == "trial" and trial["method"] == method
                  and trial["checksum"] == row["checksum"]
                  and (trial["trial"], trial["position"]) == (t, pos), f"missing or mixed trial {t}/{pos}")
            name = method_name(method)
            m = trial["metrics"]
            gpu = name != "pool"
            misses = miss_counts[method.get("limit", 288)] if gpu else 0
            check(m["error"] is None and m["disagreements"] == m["raw_disagreements"] == 0
                  and m["repeats"] == 1 and type(m["elapsed_ns"]) is int and m["elapsed_ns"] > 0
                  and m["gpu_completed"] == (n - misses if gpu else 0)
                  and m["fallback_count"] == misses and 0 <= m["fallback_ns"] <= m["elapsed_ns"]
                  and bool(m["fallback_ns"]) == bool(misses), f"invalid metrics {t}/{pos}")
            times[name].append(m["elapsed_ns"])
            completed[name] = m["gpu_completed"]
            recovery[name].append(m["fallback_ns"])
            phases = trial["phases"]
            if name == "profiled":
                ns = phases["gpu_compute_ns"]
                invalid = phases["invalid_timestamp_count"]
                check(phases["dispatches"] == 1 and invalid in (0, 1)
                      and (ns is None) == (h["timestamp_period_ns"] is None or invalid > 0)
                      and (ns is None or 0 < ns <= m["elapsed_ns"]), "invalid device timing")
                if ns is None:
                    missing.append(f"{condition}:{row['checksum']}:trial{t}:gpu_compute_ns")
                else:
                    compute.append(ns)
            else:
                check(phases is None, "instrumented ordinary trial")
    arms = {}
    for method in methods:
        name = method_name(method)
        arm = arms[name] = dict(ns=spread(times[name]))
        if name == "pool":
            continue
        arm.update(completed=completed[name], recovered=n - completed[name],
                   recovery_ns=spread(recovery[name]))
        if name == "profiled":
            arm["compute_ns"] = spread(compute) if len(compute) == 10 else None
            arm["overhead_pct"] = spread([100 * (p / o - 1) for p, o in zip(times[name], times[BASELINE])])
            continue
        controls = ["pool", "byte_288", BASELINE, f"byte_{method['limit']}"]
        arm["vs"] = {k: compare(times[k], times[name]) for k in controls if k in times and k != name}
    return arms


def session(rows, reference):
    h = rows[0]
    variance = h["mode"] == "metal_variance"
    validate_run(h, reference[0], variance)
    records = iter(rows[1:])
    workloads = [r for r in reference if r["type"] == "workload"][:len(h["plan"])]
    result = dict(session=h["session"], cold_ns=h["cold_ns"], rested=h["rested"],
                  skipped=h["skipped"], missing=[], telemetry=[], conditions={})
    for condition in (["initial", "sustained"] if variance else ["ordinary"]):
        if condition == "sustained":
            load_row = next(records, None)
            check(load_row and load_row["type"] == "conditioning" and load_row["calls"] > 0
                  and load_row["elapsed_ns"] >= 60_000_000_000
                  and load_row["checksum"] == workloads[1]["checksum"], "missing load")
        for point in ["before", "after"]:
            obs = next(records, None)
            check(obs and obs["type"] == "telemetry" and obs["condition"] == condition
                  and obs["point"] == point, "missing telemetry record")
            result["telemetry"].append(obs)
            for field in ["power_source", "power_settings", "thermal", "memory_pressure"]:
                if not obs.get(field):
                    result["missing"].append(f"{condition}:{point}:{field}")
            if point == "before":
                result["conditions"][condition] = {
                    w["checksum"]: cell(records, h, w, result["missing"], condition) for w in workloads
                }
    check(next(records, None) is None, "extra records")
    return result


def report(runs, diagnostic=False):
    first = runs[0][0]
    variance = first["mode"] == "metal_variance"
    reference = pilot(first["mode"])
    def config(h):
        return {k: v for k, v in h.items() if k not in ("session", "cold_ns")}

    check(all(config(rows[0]) == config(first) for rows in runs), "mixed configurations or binaries")
    check(len({rows[0]["session"] for rows in runs}) == len(runs), "duplicate sessions")
    if not diagnostic:
        check(len(runs) >= (3 if variance else 2), "insufficient independent launches")
        check(not variance or first["rested"] is True, "rest protocol not attested")
    sessions = [session(rows, reference) for rows in runs]
    power = {(obs.get("power_source"), obs.get("power_settings"))
             for s in sessions for obs in s["telemetry"]}
    stable_power = len(power) == 1 and all(next(iter(power)))
    summary = []
    for condition, cells in sessions[0]["conditions"].items():
        for checksum, arms in cells.items():
            trials = [s["conditions"][condition][checksum] for s in sessions]
            for name, arm in arms.items():
                medians = [a[name]["ns"]["median"] for a in trials]
                decisions = {}
                for control in arm.get("vs", {}):
                    pairs = [a[name]["vs"][control] for a in trials]
                    eligible = all(a[name]["completed"] and (control == "pool" or a[control]["completed"])
                                   for a in trials)
                    if diagnostic or not eligible or not stable_power:
                        decision = "untested"
                    elif all(p["wins"] >= 8 for p in pairs):
                        decision = name
                    elif all(p["losses"] >= 8 for p in pairs):
                        decision = control
                    else:
                        decision = "inconclusive"
                    decisions[control] = decision
                summary.append(dict(condition=condition, checksum=checksum, method=name,
                                    session_medians_ns=medians, range_ns=max(medians)-min(medians),
                                    decisions=decisions))
    inputs = {r["checksum"]: r["control"] for r in reference if r["type"] == "workload"}
    stability = {}
    if variance:
        for checksum in inputs:
            results = [r["decisions"]["pool"] for r in summary
                       if r["method"] == BASELINE and r["checksum"] == checksum]
            if "untested" in results:
                stability[checksum] = "untested"
            elif results[0] == results[1] and results[0] in ("pool", BASELINE):
                stability[checksum] = results[0]
            else:
                stability[checksum] = "unstable"
    return dict(mode=first["mode"], diagnostic=diagnostic, inputs=inputs,
                storage_bytes=first["workgroup_storage_bytes"], stable_power=stable_power,
                sessions=sessions, summary=summary, stability=stability)


def series_stability(runs, stability, mode):
    """Check the common five-launch envelope, not the evaluation's method semantics."""
    check(len(runs) == 2 and len(stability) == 3, "need two evaluations and three WK21 controls")
    headers = [run[0] for run in [*runs, *stability]]
    h = headers[0]
    check(h["mode"] == mode and h["rested"] is True, f"need rested {mode} launches")
    check(all(c["mode"] == "metal_variance" for c in headers[2:]), "expected WK21 controls")
    check(len({c["session"] for c in headers}) == 5 and all(c["session"] > 0 for c in headers),
          "duplicate or invalid session")

    def config(header):
        return {k: v for k, v in header.items() if k not in ("session", "cold_ns")}

    check(config(h) == config(headers[1]), "mixed evaluation configurations")
    shared = ("binary_sha256", "host_label", "chip", "adapter", "backend", "os",
              "memory_bytes", "build", "versions", "adapter_limits", "device_limits")
    check(all(c[k] == h[k] for c in headers[2:] for k in shared), "WK21 host/build mismatch")
    states = report(stability)["stability"]
    power = {(r.get("power_source"), r.get("power_settings")) for run in [*runs, *stability]
             for r in run if r["type"] == "telemetry"}
    return (len(power) == 1 and all(next(iter(power))),
            bool(states) and set(states.values()) <= {"pool", BASELINE})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", type=Path, nargs="+")
    parser.add_argument("--diagnostic", action="store_true", help="allow one launch; no decisions")
    args = parser.parse_args()
    print(json.dumps(report([load(path) for path in args.files], args.diagnostic), indent=2))
