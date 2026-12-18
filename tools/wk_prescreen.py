"""Replay long-maize trials. A diagnostic run never authorizes a speed claim."""
import argparse
import csv
import json
import sys
from collections import defaultdict
from pathlib import Path

import wk_adaptive as adaptive
import wk_controls as controls
from check_maize_gaps import locked_summary
from maize_gaps import CELLS, GOLD, sha
from wk_controls import check, load


METHODS = ["single", "pool", "metal", "sketch_route", "length_bypass",
           "unmasked", "masked", "certified_pool", "certified_metal"]
MATCHED = dict(single=1, pool4=4, metal4=4, length_bypass4=4,
               pool=10, metal=10, length_bypass=10)
BASELINES = {"length_bypass4": "metal4", "length_bypass": "metal"}
CPU = ["single", "pool", "certified_pool"]
ORACLES = {
    "development": "b604611ec6e5eefb216e79bd1a72527b7b080a6a7deb12cea31826a03d680d89",
    "evaluation": "68d9079b298ca01a9ced2b5f4d8dd2c281e2859f2cd6ca140acbf050341e82d1",
}


def metadata(split):
    folder = GOLD / "panel"
    summary = locked_summary()
    sizes = defaultdict(list)
    with (folder / f"{split}.tsv").open() as f:
        for r in csv.DictReader(f, delimiter="\t"):
            sizes[r["cell"]].append((int(r["q1"])-int(r["q0"]), int(r["c1"])-int(r["c0"])))
    return summary["splits"][split], sizes


def audit(arms, lengths, costs):
    n = len(costs)
    d = [abs(x-y) for x, y in lengths]
    check(len(d) == n and all(type(c) is int and delta + (delta > 0) <= c <= max(x, y)+1
                              for c, delta, (x, y) in zip(costs, d, lengths)), "invalid oracle")
    misses = sum(c > 288 for c in costs)
    bypass = sum(delta >= 288 for delta in d)
    # Exhaustive scores identify precisely those pairs that admit the d+1 proof.
    certificates = [[i, c] for i, (delta, c) in enumerate(zip(d, costs)) if delta and c == delta+1]
    for m, a in arms.items():
        completed = a["gpu"]-a["recovered"]
        check(0 <= completed <= n-misses and 0 <= a["recovered"] <= misses
              and a["stages"] == ([(288, a["gpu"], a["recovered"])] if a["gpu"] else []),
              "invalid capacity accounting")
        check(a.get("certified", []) == (certificates if m.startswith("certified") else []),
              "invalid certificates")
        if m in CPU or m == "pool4":
            check(a["cpu"] == n, "missing CPU work")
        elif m in ("metal", "metal4"):
            check(a["gpu"] == n and a["recovered"] == misses, "Metal coverage")
        elif m == "sketch_route":
            mid = a["buckets"][2]
            check(sum(a["buckets"]) == n and a["gpu"] == (mid if mid >= 2048 else 0), "WK23")
        elif m in ("length_bypass", "length_bypass4", "certified_metal"):
            small = sum(c <= 288 for _, c in a.get("certified", []))
            check(a["cpu"] == bypass+small and a["recovered"] == misses-bypass, "length rule")
        else:
            s = a["screen"]
            check(s["screened"] == n-bypass and s["query_bases"] ==
                  sum(x for x, y in lengths if abs(x-y) < 288)
                  and 0 <= s["covered_bases"] <= s["query_bases"]
                  and 0 <= s["capped"] <= s["weak"] <= s["screened"]
                  and a["cpu"] == bypass+s["shifted"]+s["low_coverage"]
                  and (m == "masked" or s["masked_seeds"] == 0), "invalid screen")
        if "metal4" in arms and m.startswith(("metal", "length_bypass")):
            check(a.get("gpu_completed") == completed == n-misses, "lost GPU completion")
        a.update(misses_avoided=misses-a["recovered"], diverted=n-misses-completed,
                 gpu_completed=completed, shortcuts=len(a.pop("certified", [])))


def collapse(row, checksum, lengths, costs):
    check(row and row["type"] == "collapse_diagnostic" and row["checksum"] == checksum
          and row["elapsed_ns"] > 0, "missing collapse diagnostic")
    previous = -1
    errors = []
    for index, i, j, dq, dc, bound in row["bounds"]:
        check(previous < index < len(costs), "duplicate or unknown proposal")
        previous = index
        x, y = lengths[index]
        check(0 <= i <= i+dq <= x and 0 <= j <= j+dc <= y and min(dq, dc) == 0
              and max(dq, dc) >= 50 and bound >= max(costs[index], dq+dc+1), "invalid bound")
        errors.append(bound-costs[index])
    check(sum(errors) == row["excess"] and sum(e > 0 for e in errors) == row["disagreements"],
          "collapse error accounting")
    return dict(proposals=len(errors), disagreements=row["disagreements"], excess=sum(errors),
                worst=max(errors, default=0), elapsed_ns=row["elapsed_ns"],
                post_cell_rss_kib=row["post_cell_rss_kib"])


def report(runs, stability=(), diagnostic=False):
    h = runs[0][0]
    matched = h["mode"] in ("length_matched", "length_matched_evaluation")
    methods = list(MATCHED) if matched else METHODS
    if matched:
        check(h["workers"] == [4, 10] and h["revision"], "missing matched run metadata")
    workers = MATCHED if matched else dict(single=1, pool=10, metal_recovery=4, split_shared_pool=10)
    evaluation = h["mode"] in ("prescreen_evaluation", "length_matched_evaluation")
    split = "evaluation" if evaluation else "development"
    info, sizes = metadata(split)
    plan = [{"gaps": {"evaluation": evaluation, "cell": k}} for k in CELLS]
    check(h["schema"] == "wavekernel-adaptive-v1"
          and (matched or h["mode"] in ("prescreen", "prescreen_evaluation"))
          and h["source"] == "maize_gaps_"+split and h["methods"] == methods and h["plan"] == plan
          and h["limits"] == [288] and h["encoding"] == "two_bit" and h["lanes"] == 64
          and h["engine_workers"] == workers
          and h["pairs_per_workgroup"] == 1 and h["warmups"] == 2 and h["trials"] == 10
          and h["timing"] == "paired_host_end_to_end" and not h["mock"] and h["backend"] == "Metal"
          and h["build"]["profile"] == "release" and h["parity_verified"] and h["host_label"],
          "invalid configuration")
    def config(header):
        return {k: v for k, v in header.items() if k not in ("session", "cold_ns")}
    check(all(config(r[0]) == config(h) for r in runs), "mixed configurations")
    check(len({r[0]["session"] for r in runs}) == len(runs), "duplicate session")
    if not diagnostic:
        check(evaluation and len(runs) == 2 and h["rested"] and len(stability) == 3,
              "need two rested evaluations and three stability controls")
        for run in stability:
            check(all(run[0][k] == h[k] for k in ("binary_sha256", "host_label", "chip", "os")),
                  "stability host/build mismatch")
    power = {(r["power_source"], r["power_settings"]) for run in [*runs, *stability]
             for r in run if r["type"] == "telemetry"}
    stable_power = len(power) == 1 and all(next(iter(power)))
    states = controls.report(stability)["stability"] if not diagnostic else {}
    stable = stable_power and bool(states) and set(states.values()) <= {"pool", controls.BASELINE}
    workloads = [r for r in runs[0] if r["type"] == "workload"]
    check(sha(json.dumps(workloads, sort_keys=True, separators=(",", ":"))) == ORACLES[split],
          "changed workload or WFA2 oracle")
    frozen = {(r["checksum"], r["method"]): adaptive.signature(r["calls"][0])
              for r in runs[0] if r["type"] == "trial" and r["trial"] == 0}
    bounds = {}
    sessions = []
    for run in runs:
        rows = iter(run[1:])
        cells = {}
        for point in ("before", "after"):
            obs = next(rows, None)
            check(obs and obs["type"] == "telemetry" and obs["point"] == point, "missing telemetry")
            if point == "after":
                break
            for name, work, w in zip(CELLS, plan, workloads):
                key = info[name]["sha256"]
                costs = w["optimal_costs"]
                check(w["work"] == work and w["checksum"] == key and len(costs) == info[name]["n"],
                      "wrong split or input")
                expected = {m: frozen[key, m] for m in methods}
                arms = adaptive.cell(rows, methods, w, expected, 1)
                audit(arms, sizes[name], costs)
                if matched:
                    # Nearest-rank p95 over ten outer wall timers is the maximum.
                    for a in arms.values():
                        a["p95_ns"] = a["max_ns"] = a["ns"]["max"]
                    cells[name] = dict(n=len(costs), arms=arms)
                    continue
                row = next(rows, None)
                diag = collapse(row, key, sizes[name], costs)
                check(bounds.setdefault(key, row["bounds"]) == row["bounds"], "changed proposals")
                cells[name] = dict(n=len(costs), arms=arms, diagnostic=diag)
        check(next(rows, None) is None, "extra records")
        sessions.append(cells)
    decisions = {}
    for name in CELLS:
        arms = sessions[0][name]["arms"]
        def beats(m, targets):
            return all(s[name]["arms"][m]["vs"][t]["wins"] >= 8 for t in targets for s in sessions)
        if matched:
            decisions[name] = {
                m: dict(beats_metal_first=stable and beats(m, [control]),
                        beats_cpu=stable and arms[m]["gpu_completed"] > 0
                        and beats(m, ["single", "pool4", "pool"]))
                for m, control in BASELINES.items()
            }
            continue
        decisions[name] = dict(
            masking=not diagnostic and stable and arms["masked"]["gpu_completed"] > 0
                    and beats("masked", ["length_bypass", "unmasked"]),
            gpu_wins=[m for m in METHODS if stable and m not in CPU
                      and arms[m]["gpu_completed"] and beats(m, CPU)],
            cpu_shortcut=not diagnostic and stable_power and beats("certified_pool", ["single", "pool"]))
    result = dict(split=split, diagnostic=diagnostic, stable_power=stable_power,
                  stability=states, sessions=sessions, decisions=decisions)
    if matched:
        result["methods"] = methods
    return result


def metrics(result, stream):
    writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
    if result.get("methods") == list(MATCHED):
        phases = "grouping_ns copy_ns cpu_ns dispatch_ns recovery_ns restore_ns".split()
        writer.writerow("round cell n method workers median_ns p95_ns pairs_per_second bypassed "
                        "submitted gpu_completed recovered median_ratio wins losses".split() + phases)
        for i, cells in enumerate(result["sessions"], 1):
            for name, cell in cells.items():
                for m, a in cell["arms"].items():
                    control = BASELINES.get(m)
                    vs = a["vs"].get(control)
                    paired = [vs["ratio"]["median"], vs["wins"], vs["losses"]] if vs else [""]*3
                    writer.writerow([i, name, cell["n"], m, MATCHED[m], a["ns"]["median"],
                                     a["p95_ns"], round(a["pairs_per_second"], 2),
                                     a["cpu"] if control else 0, a["gpu"], a["gpu_completed"],
                                     a["recovered"], *paired, *(a["median_call"].get(p, 0) for p in phases)])
        return
    writer.writerow("round cell n method median_ns p95_ns pairs_per_second grouping_ns "
                    "gpu_completed recovered misses_avoided diverted certified post_cell_rss_kib".split())
    for i, cells in enumerate(result["sessions"], 1):
        for name, cell in cells.items():
            for method, a in cell["arms"].items():
                writer.writerow([i, name, cell["n"], method, a["ns"]["median"], a["p95_ns"],
                                 round(a["pairs_per_second"], 2), a["median_call"]["grouping_ns"],
                                 a["gpu_completed"], a["recovered"], a["misses_avoided"],
                                 a["diverted"], a["shortcuts"], cell["diagnostic"]["post_cell_rss_kib"]])


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("runs", type=Path, nargs="+")
    p.add_argument("--stability", type=Path, nargs=3, default=[])
    p.add_argument("--diagnostic", action="store_true")
    output = p.add_mutually_exclusive_group()
    output.add_argument("--detail", action="store_true")
    output.add_argument("--metrics", action="store_true")
    args = p.parse_args()
    result = report(list(map(load, args.runs)), list(map(load, args.stability)), args.diagnostic)
    if args.metrics:
        metrics(result, sys.stdout)
    elif args.detail:
        print(json.dumps(result, indent=2))
    else:
        print("Median ms in order:", *result.get("methods", METHODS))
        for session in result["sessions"]:
            for name, cell in session.items():
                print(name, *(round(a["ns"]["median"]/1e6, 3) for a in cell["arms"].values()),
                      cell.get("diagnostic", ""))
        print({k: v for k, v in result.items() if k != "sessions"})
