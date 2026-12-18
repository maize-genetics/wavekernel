"""Headless audit of the five-block M5 series. No pooled rounds or cross-contract votes."""
import argparse
import json
from collections import defaultdict
from pathlib import Path

import wk29_overlap
import wk29_rank
import wk_controls as controls
import wk_excess as excess
import wk_selective as selective
from wk_controls import check, compare, load
from wk_prescreen import metadata


MODES = ["wk29_rank", "overlap_confirmation", "excess_confirmation",
         "excess_evaluation", "selective_screen_evaluation"]
SHARED = ("session", "binary_sha256", "revision", "modified", "host_label", "chip", "os",
          "adapter", "backend", "adapter_limits", "device_limits", "memory_bytes", "build",
          "versions", "encoding", "lanes", "pairs_per_workgroup", "timing", "trials", "warmups")


def blocks(run, diagnostic=False):
    indices = [i for i, r in enumerate(run) if r["type"] == "run"]
    modes = MODES[:2] if diagnostic else MODES
    check(indices and indices[0] == 0 and [run[i]["mode"] for i in indices] == modes,
          "incomplete or reordered WK29 blocks")
    result = [run[i:j] for i, j in zip(indices, indices[1:]+[len(run)])]
    for block in result:
        h = block[0]
        check(h["wk29"] == ("check" if diagnostic else "confirmation")
              and h["rested"] is (not diagnostic) and h["mock"] is False
              and h["parity_verified"] is True and all(h[k] == run[0][k] for k in SHARED)
              and not any(r["type"] in ("error", "unavailable") or r.get("error") for r in block),
              "mixed session, unverified or failed block")
        for obs, point in ((block[1], "before"), (block[-1], "after")):
            check(obs["type"] == "telemetry" and obs["condition"] == "ordinary"
                  and obs["point"] == point, "missing block telemetry")
    return result


def screens(run):
    """Keep P5 screening and actual GPU eligibility distinct, excluding offline methods."""
    h = run[0]
    check(h["source"] == "maize_gaps_evaluation" and h["mode"] == MODES[-1]
          and h["workers"] == 10 and h["max_pairs"] == 8192 and h["max_bases"] == 40*2**20
          and h["workgroup_storage_bytes"] == {"288": 16256}
          and set(h["cold_ns"]) == {"single", "pool", "recovery", "metal_288"}
          and all(type(t) is int and t > 0 for t in h["cold_ns"].values()), "invalid P5 configuration")
    rows = selective.report(run, paired=True)
    _, lengths = metadata("evaluation")
    times = defaultdict(list)
    misses = {}
    for r in run[2:-1]:
        if r["type"] == "workload":
            cell = r["work"]["gaps"]["cell"]
            eligible = {i for i, ((a, b), c) in enumerate(zip(lengths[cell], r["optimal_costs"]))
                        if abs(a-b) < 288 and c > 288}
            continue
        method = r["method"]
        c, = r["calls"]
        ids = r["raw_miss_ids"]
        key = (cell, method)
        check(r["verified"] is True and not c.get("error") and "intervals" not in c
              and c.get("gpu_completed", c["gpu_assigned"]-c["recovered"]) == c["gpu_assigned"]-c["recovered"]
              and type(r["elapsed_ns"]) is int and r["elapsed_ns"] > 0
              and all(type(i) is int for i in ids)
              and ids == sorted(set(ids)) and set(ids) <= eligible
              and len(ids) == c["recovered"] and misses.setdefault(key, ids) == ids,
              "invalid P5 raw misses or parity")
        times[key].append(r["elapsed_ns"])
    for (cell, method), ids in misses.items():
        if method in selective.REPLAYS:
            check(ids == misses[cell, selective.REPLAYS[method]], "P5 replay changed missed IDs")
    cells = {}
    for row in rows:
        cell, m = row["cell"], row["method"]
        if m in selective.OFFLINE:
            continue
        group = cells.setdefault(cell, dict(arms={}, required={}))
        base = m in ("single", "pool")
        active = m in ("length_bypass", "length_sketch") or bool(row.get("chained"))
        targets = [] if base else ["single", "pool"]
        if not base and m != "length_bypass":
            targets.append("length_bypass")
            if m == "masked" or m.endswith("_masked"):
                targets.append(m.removesuffix("_masked") if m != "masked" else "unmasked")
        if targets:
            group["required"][m] = targets
        group["arms"][m] = dict(
            metrics=row, workers=1 if m == "single" else 10, parity_errors=0,
            eligible=base or bool(active and row["eligible"] and row["gpu_completed"]),
            vs={k: compare(times[cell, k], times[cell, m]) for k in targets})
    return dict(cells=cells, cold_ns=run[0]["cold_ns"], receipts=misses, rows=rows)


def audit(run, diagnostic=False):
    parts = blocks(run, diagnostic)
    rank, synthetic = parts[:2]
    h = rank[0]
    check(h["schema"] == "wavekernel-wk29-rank-v1"
          and h["source"] == ("wk24_development" if diagnostic else "wk24_confirmation")
          and h["workers"] == [1, 4, 10] and h["engine_workers"] == dict(cpu=[1, 4, 10], metal=1)
          and h["cold_ns"] == rank[2]["setup_ns"], "wrong ranking configuration")
    result = dict(session=h["session"], ranking=wk29_rank.audit(rank[2:-1], not diagnostic),
                  synthetic=wk29_overlap.audit(synthetic, diagnostic=diagnostic))
    if not diagnostic:
        result["independent"] = excess.confirmation(parts[2])
        reg = excess.audit(parts[3])
        result["regression"] = dict(cold_ns=reg["cold_ns"], cells={
            "mixed": dict(arms=reg["arms"], required=excess.REQUIRED)})
        result["selective"] = screens(parts[4])
    return result


def decide(first, second, stable):
    """Each candidate must clear every declared control in both launches."""
    check(first.keys() == second.keys(), "different workloads")
    decisions = {}
    for name, left in first.items():
        right = second[name]
        check(left["required"] == right["required"] and left["arms"].keys() == right["arms"].keys(),
              "different methods or comparators")
        decisions[name] = {}
        for method, targets in left["required"].items():
            verdicts = {}
            for control in targets:
                arms = [block["arms"] for block in (left, right)]
                pairs = [a[method]["vs"][control] for a in arms]
                eligible = stable and all(a[m]["eligible"] for a in arms for m in (method, control))
                if not eligible or not all(p.get("eligible", True) for p in pairs):
                    verdict = "untested"
                elif all(p["wins"] >= 8 for p in pairs):
                    verdict = "win"
                elif all(p["losses"] >= 8 for p in pairs):
                    verdict = "loss"
                else:
                    verdict = "inconclusive"
                verdicts[control] = verdict
            states = set(verdicts.values())
            outcome = ("untested" if "untested" in states else "loss" if "loss" in states
                       else "win" if states == {"win"} else "inconclusive")
            decisions[name][method] = dict(outcome=outcome, vs=verdicts)
    return decisions


def extrema(first, second, verdicts):
    """Use the weaker round for a win and the worst observed median for a loss."""
    wins, losses = [], []
    for cell, methods in verdicts.items():
        for m, result in methods.items():
            for control, verdict in result["vs"].items():
                if verdict not in ("win", "loss"):
                    continue
                ratios = [r[cell]["arms"][m]["vs"][control]["ratio"]["median"]
                          for r in (first, second)]
                item = dict(cell=cell, candidate=m, control=control, paired_medians=ratios)
                if verdict == "loss":
                    losses.append(item)
                elif result["outcome"] == "win":
                    wins.append(item)
    def weakest(items):
        return min(items, key=lambda x: min(x["paired_medians"]), default=None)
    return dict(smallest_repeatable_win=weakest(wins), worst_repeatable_regression=weakest(losses))


def series(stability, evaluations, rss):
    check(len(rss) == 5 and all(type(r) is int and 0 < r <= 2**30 for r in rss),
          "missing or over-budget peak RSS")
    power, stable = controls.series_stability(evaluations, stability, MODES[0])
    starts = [r[0]["session"] for r in [*stability, *evaluations]]
    check(all(b-a >= seconds*10**9 for a, b, seconds in
              zip(starts, starts[1:], [360, 360, 360, 300])), "invalid rested launch order")
    a, b = [dict(audit(run), peak_rss_bytes=peak) for run, peak in zip(evaluations, rss[3:])]
    check(a["ranking"]["oracle_sha256"] == b["ranking"]["oracle_sha256"],
          "ranking oracle changed between launches")
    check(a["selective"].pop("receipts") == b["selective"].pop("receipts"),
          "P5 raw misses changed between launches")
    screening = selective.paired_rows(a["selective"].pop("rows"), b["selective"].pop("rows"),
                                       power, stable)
    verdicts = {key: decide(a[key]["cells"], b[key]["cells"], power and stable)
                for key in ("ranking", "synthetic", "independent", "regression", "selective")}
    extremes = {key: extrema(a[key]["cells"], b[key]["cells"], v) for key, v in verdicts.items()}
    return dict(stable_power=power, stable_controls=stable, control_peak_rss_bytes=rss[:3],
                binary_sha256=evaluations[0][0]["binary_sha256"], rounds=[a, b],
                decisions=verdicts, screening=screening, extrema=extremes)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launch", type=Path, nargs="+")
    parser.add_argument("--stability", type=Path, nargs=3)
    parser.add_argument("--check", action="store_true", help="development + synthetic smoke check")
    args = parser.parse_args()
    if args.check and not args.stability and len(args.launch) == 1:
        path, = args.launch
        peak = excess.peak_rss(path)
        check(0 < peak <= 2**30, "over-budget peak RSS")
        result = dict(audit(load(path), True), diagnostic=True, peak_rss_bytes=peak)
    elif not args.check and args.stability and len(args.launch) == 2:
        result = series(list(map(load, args.stability)), list(map(load, args.launch)),
                        list(map(excess.peak_rss, args.stability + args.launch)))
    else:
        parser.error("provide --check PILOT or A B --stability A B C")
    print(json.dumps(result, allow_nan=False, indent=2))
