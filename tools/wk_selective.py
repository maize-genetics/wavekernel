"""Audit a P5 pilot or compare two rested regressions with three WK21 controls."""
import argparse
import sys
from pathlib import Path
from statistics import median

import wk_controls as controls
import wk_sparse as sparse
from wk_controls import check, load
from wk_reuse import write_metrics


BASE = ["single", "pool", "length_bypass"]
FULL = ["unmasked", "masked"]
BUDGETS = {"length_sketch": 0, **{
    f"select{pct}{mask}": pct for pct in (1, 5, 10, 25) for mask in ("", "_masked")}}
REPLAYS = {"replay_unmasked": "unmasked", "replay_masked": "masked",
           "replay_sketch": "length_sketch", "replay_select10": "select10",
           "replay_select10_masked": "select10_masked"}
OFFLINE = sparse.OFFLINE + [m for m in REPLAYS if m not in sparse.OFFLINE]
METHODS = BASE + list(BUDGETS) + FULL + OFFLINE
TIMERS = ("sketch_ns", "selection_ns", "chain_ns")


def dispatch_budget(length, replay):
    """Largest integer extra ns per call retaining >1.05 in eight paired trials.

    Negative means even free routing fell short. This is a diagnostic on
    measured replays, not a model of device overhead or resource contention.
    """
    check(len(length) == len(replay) == 10, "need ten paired trials")
    margins = [(20 * a - 21 * b - 1) // 21 for a, b in zip(length, replay)]
    return sorted(margins)[-8]


def selective_profile(row, calls, sketch, sketch_counts):
    method = row["method"]
    eligible = row["eligible"]
    budget = eligible * BUDGETS[method] // 100
    weak, direct, uncertain, easy = sketch_counts
    selected = min(budget, uncertain)
    for call in calls:
        p, s = call["selective"], call["screen"]
        check(all(type(v) is int and v >= 0 for v in (*p.values(), *s.values()))
              and (p["weak"], p["sketch_cpu"], p["uncertain"], p["easy"]) == sketch_counts
              and p["eligible"] == eligible == sum(sketch_counts)
              and p["budget"] == budget and s["screened"] == selected
              and s["covered_bases"] <= s["query_bases"]
              and s["capped"] <= s["weak"] <= selected
              and s["shifted"] + s["low_coverage"] + s["weak"] <= selected
              and direct + s["shifted"] + s["low_coverage"] == eligible - call["gpu_assigned"]
              and (method.endswith("_masked") or not s["masked_seeds"]),
              "invalid selective counts")
        check(sum(p[k] for k in TIMERS) <= call["grouping_ns"]
              and bool(p["chain_ns"]) == bool(selected)
              and (selected or not p["selection_ns"]), "invalid selective timings")
    extra = row["caught"] - sketch["caught"]
    lost = row["diverted"] - sketch["diverted"]
    check(min(extra, lost) >= 0 and extra + lost <= selected, "invalid chain increment")
    s = calls[0]["screen"]
    row.update(sketch_weak=weak, sketch_cpu=direct, uncertain=uncertain, easy=easy,
               sketch_caught=sketch["caught"], sketch_diverted=sketch["diverted"],
               budget=budget, chained=selected, chain_weak=s["weak"], capped=s["capped"],
               chain_caught=extra, chain_diverted=lost)
    row.update({k: median(c["selective"][k] for c in calls) for k in TIMERS})


def report(run, *, paired=False):
    output = []
    cells = sparse.launch_cells(run, "selective_screen", METHODS, OFFLINE, BASE + FULL)
    for cell, sizes, arms, calls, reference, key, trials in cells:
        rows = {r["method"]: r for r in sparse.summarize(
            cell, sizes, arms, calls, reference, key, OFFLINE)}
        times = {m: [t["elapsed_ns"] for t in trials if t["method"] == m] for m in METHODS}
        for method, group in calls.items():
            check(all(("selective" in c) == (method in BUDGETS) for c in group),
                  "unexpected selective profile")
        p = calls["length_sketch"][0]["selective"]
        counts = (p["weak"], p["sketch_cpu"], p["uncertain"], p["easy"])
        for method, row in rows.items():
            if method in BUDGETS:
                selective_profile(row, calls[method], rows["length_sketch"], counts)
                if paired and BUDGETS[method]:
                    row["sketch_wins"] = arms[method]["vs"]["length_sketch"]["wins"]
            if method in FULL:
                s = arms[method]["screen"]
                row.update(chained=s["screened"], chain_weak=s["weak"], capped=s["capped"],
                           chain_caught=row["caught"], chain_diverted=row["diverted"])
            if method in REPLAYS:
                live = rows[REPLAYS[method]]
                check((row["caught"], row["diverted"]) == (live["caught"], live["diverted"]),
                      "replay differs from live route")
            if method in OFFLINE:
                row["budget_8of10_ns"] = dispatch_budget(times["length_bypass"], times[method])
            output.append(row)
    return output


def series_stability(runs, stability):
    check(len(runs) == 2 and len(stability) == 3, "need two evaluations and three WK21 controls")
    headers = [run[0] for run in [*runs, *stability]]
    h = headers[0]
    check(h["mode"] == "selective_screen_evaluation" and h["rested"] is True,
          "need rested selective evaluations")
    check(all(c["mode"] == "metal_variance" for c in headers[2:]), "expected WK21 controls")
    check(len({c["session"] for c in headers}) == 5 and all(c["session"] > 0 for c in headers),
          "duplicate or invalid session")

    def config(header):
        return {k: v for k, v in header.items() if k not in ("session", "cold_ns")}

    check(config(h) == config(headers[1]), "mixed evaluation configurations")
    shared = ("binary_sha256", "host_label", "chip", "adapter", "backend", "os",
              "memory_bytes", "build", "versions")
    check(all(c[k] == h[k] for c in headers[2:] for k in shared), "WK21 host/build mismatch")
    states = controls.report(stability)["stability"]
    power = {(r.get("power_source"), r.get("power_settings")) for run in [*runs, *stability]
             for r in run if r["type"] == "telemetry"}
    return (len(power) == 1 and all(next(iter(power))),
            bool(states) and set(states.values()) <= {"pool", controls.BASELINE})


def paired_rows(first, second, stable_power, stable_controls):
    """Keep both sets of timings; never pool the two sets of ten wins."""
    check(len(first) == len(second), "incomplete comparison")
    counts = ("cell", "method", "eligible", "gpu_completed", "recovered", "sketch_weak",
              "sketch_cpu", "easy", "uncertain", "chained", "chain_weak", "capped")
    output = []
    for a, b in zip(first, second):
        check(all(a.get(k) == b.get(k) for k in counts), "routing changed between evaluations")
        method = a["method"]
        screen = gpu = "untested"
        if stable_power and stable_controls and a["eligible"] and method not in OFFLINE:
            if method == "length_sketch" or a.get("chained"):
                targets = ["length_wins"]
                if method == "masked" or method.endswith("_masked"):
                    targets.append("unmasked_wins")
                screen = "pass" if all(r[k] >= 8 for r in (a, b) for k in targets) else "fail"
            if a["gpu_completed"] and (method == "length_bypass" or screen == "pass"):
                gpu = "pass" if all(min(r["pool_wins"], r["single_wins"]) >= 8
                                    for r in (a, b)) else "fail"
        for launch, row in zip("ab", (a, b)):
            output.append(dict(launch=launch, **row, stable_power=stable_power,
                               stable_controls=stable_controls, screen_gate=screen, gpu_gate=gpu))
    return output


def regression(runs, stability):
    power, controls_ok = series_stability(runs, stability)
    return paired_rows(report(runs[0], paired=True), report(runs[1], paired=True),
                       power, controls_ok)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launch", type=Path, nargs="+")
    parser.add_argument("--stability", type=Path, nargs=3)
    args = parser.parse_args()
    if len(args.launch) == 1 and not args.stability:
        rows = report(load(args.launch[0]))
    elif len(args.launch) == 2 and args.stability:
        rows = regression(list(map(load, args.launch)), list(map(load, args.stability)))
    else:
        parser.error("provide one launch or two evaluations with --stability A B C")
    write_metrics(rows, sys.stdout)
