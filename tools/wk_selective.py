"""P5 CPU routing and P4 dispatch budget. Audit one launch, never declare a win."""
import argparse
import sys
from pathlib import Path
from statistics import median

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


def report(run):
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


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launch", type=Path)
    args = parser.parse_args()
    write_metrics(report(load(args.launch)), sys.stdout)
