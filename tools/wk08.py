"""Check the WK07 streams and render the WK08 timing exhibits (stdlib only)."""

import csv
import json
import math
import sys
from collections import defaultdict
from pathlib import Path
from statistics import median

ENGINES = ("single", "pool", "metal")
SIZES = (1, 32, 256, 2048, 8192)
COLORS = ("#596879", "#0069b3", "#b84310")


def check(condition, message):
    if not condition:
        raise ValueError(message)


def margins(path):
    with path.open() as stream:
        parity, *records, decision = map(json.loads, stream)
    check(parity["type"] == "parity" and not parity["disagreements"]
          and not parity["raw_disagreements"] and decision["type"] == "decision", path)
    groups = defaultdict(list)
    for r in records:
        if r["type"] != "comparison":
            continue
        key = (r["class"], r["split"])
        if r["class"] == "primary":
            key += (r["founder"], r["length"])
        check(r["margin"] == r["decoy"] - r["same"], r["locus"])
        groups[key].append(r)
    for key, rows in groups.items():
        values = [r["margin"] for r in rows]
        print(key, len(rows), "margins min/median/max", min(values), median(values), max(values),
              "same/decoy fallback", sum(r["same_fallback"] for r in rows),
              sum(r["decoy_fallback"] for r in rows), "max cost", max(max(r["same"], r["decoy"]) for r in rows))


def read(path, source, mode):
    with path.open() as stream:
        run, *records = map(json.loads, stream)
    check(run["schema"] == "wavekernel-bench-v1" and run["source"] == source
          and run["mode"] == mode and not run["mock"] and run["backend"] == "Metal"
          and run["build"]["profile"] == "release" and run["trials"] == 10
          and run["workers"] == 4 and run["score_limit"] == 288
          and run["parity_verified"] == (mode == "full"), path)
    print(path.name, run["adapter"], "cold ns", run["cold_ns"])
    cells = {}
    skipped = 0
    while records:
        first = records.pop(0)
        work = first["workload"]
        if first["type"] == "unavailable":
            skipped += 1
            continue
        check(first["type"] == "workload" and len(records) >= 31, work)
        trials, summary = records[:30], records[30]
        del records[:31]
        n = work["pairs"]
        key = (work["length"], work["edit_percent"], n)
        check(key not in cells and len(first["optimal_costs"]) == n, work)
        for row in [first, *trials, summary]:
            check(not row["mock"] and row["workload"] == work
                  and row["checksum"] == first["checksum"], work)
        check(summary["type"] == "summary" and summary["valid"]
              and summary["eligible"] == (mode == "full" and not summary["all_fallback"]), work)
        times = {engine: [] for engine in ENGINES}
        for i in range(10):
            triple = trials[i * 3:i * 3 + 3]
            check({t["engine"] for t in triple} == set(ENGINES), work)
            for pos, t in enumerate(triple):
                check(t["type"] == "trial" and t["trial"] == i and t["position"] == pos
                      and not t["error"] and not t["raw_disagreements"] and not t["disagreements"]
                      and t["latency_ns"] > 0 and t["repeats"] > 0, work)
                times[t["engine"]].append(t["elapsed_ns"] / t["repeats"])
                if t["engine"] == "metal":
                    check(t["gpu_completed"] + t["fallback_count"] == n * t["repeats"]
                          and (t["gpu_completed"] or not summary["eligible"]), work)
        stats = summary["statistics"]
        for e in stats["engines"]:
            ns = times[e["engine"]]
            check(math.isclose(median(ns), e["latency_ns"]["median"])
                  and math.isclose(median(n * 1e9 / x for x in ns), e["pairs_per_second"]["median"]), work)
        for c in stats["comparisons"]:
            ratios = [a / b for a, b in zip(times[c["cpu"]], times["metal"])]
            outcome = "inconclusive"
            if summary["eligible"]:
                if sum(r > 1.05 for r in ratios) >= 8:
                    outcome = "metal"
                elif sum(r < 1 / 1.05 for r in ratios) >= 8:
                    outcome = "cpu"
            check(c["outcome"] == outcome and math.isclose(median(ratios), c["ratio"]["median"]), work)
        cells[key] = first, trials, stats
    counts = (24, 1) if source == "synthetic" else (6, 9)
    check((len(cells), skipped) == (counts if mode == "full" else (3, 0)), path)
    return cells


def collect(folder):
    groups = defaultdict(dict)
    for name, source in (("synthetic", "synthetic"), ("maize", "maize_development")):
        smoke = read(folder / f"{name}-smoke.jsonl", source, "smoke")
        full = read(folder / f"{name}.jsonl", source, "full")
        for key in smoke:
            check(smoke[key][0] == full[key][0], f"smoke/full inputs differ: {key}")
        for (length, rate, n), (first, trials, stats) in full.items():
            label = f"{name} · {length} bp" if length else f"{name} · mixed"
            if rate:
                label += f" · {rate}%"
            gpu = [t for t in trials if t["engine"] == "metal"]
            repeats = sum(t["repeats"] for t in gpu)
            row = {"workload": label, "pairs": n, "max_cost": max(first["optimal_costs"])}
            for e in stats["engines"]:
                row[e["engine"] + "_us"] = round(e["latency_ns"]["median"] / 1000, 3)
                row[e["engine"] + "_pps"] = round(e["pairs_per_second"]["median"])
            for c in stats["comparisons"]:
                row[c["cpu"] + "_over_metal"] = round(c["ratio"]["median"], 5)
                row[c["cpu"] + "_vs_metal"] = c["outcome"]
            row["fallback_per_batch"] = sum(t["fallback_count"] for t in gpu) / repeats
            row["mean_recovery_us"] = round(sum(t["fallback_ns"] for t in gpu) / repeats / 1000, 3)
            groups[label][n] = row
    return groups


def plot(groups):
    # Categorical batch sizes; a missing point is never a zero.
    svg = ['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 880 1050">',
           '<rect width="100%" height="100%" fill="white"/>',
           '<g font-family="sans-serif" font-size="13" fill="#1d3242">']

    def text(x, y, value, anchor="start"):
        svg.append(f'<text x="{x}" y="{y}" text-anchor="{anchor}">{value}</text>')

    text(24, 26, "Median pairs/s (log scale) by batch size · 10 trials")
    for i, (name, color) in enumerate(zip(("WFA2 × 1", "WFA2 × 4", "Metal + recovery"), COLORS)):
        x = 440 + i * 132
        svg.append(f'<circle cx="{x}" cy="21" r="5" fill="{color}"/>')
        text(x + 10, 26, name)
    for index, (label, cells) in enumerate(groups.items()):
        left, bottom = 70 + 440 * (index % 2), 238 + 248 * (index // 2)
        text(left, bottom - 178, label)
        for power in range(3, 9):
            y = bottom - 30 * (power - 3)
            text(left - 14, y + 4, f"1e{power}", "end")
            svg.append(f'<path d="M{left} {y}h340" stroke="#dae0e6"/>')
        for j, size in enumerate(SIZES):
            text(left + 85 * j, bottom + 21, f"{size:,}", "middle")
        for engine, color in zip(ENGINES, COLORS):
            points = []
            for n, row in cells.items():
                x = left + 85 * SIZES.index(n)
                y = bottom - 30 * (math.log10(row[engine + "_pps"]) - 3)
                points.append(f"{x},{y:.2f}")
                svg.append(f'<circle cx="{x}" cy="{y:.2f}" r="3.5" fill="{color}"/>')
            svg.append(f'<polyline points="{" ".join(points)}" fill="none" stroke="{color}" stroke-width="2"/>')
    text(24, 1034, "WK08 · Full runs only. Missing points are unavailable. Lines connect tested sizes only.")
    return "\n".join(svg + ["</g></svg>\n"])


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    margins(folder / "holdout.jsonl")
    groups = collect(folder)
    rows = [row for cells in groups.values() for row in cells.values()]
    with (folder / "timings.tsv").open("w", newline="") as f:
        writer = csv.DictWriter(f, rows[0].keys(), delimiter="\t", lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    (folder / "throughput.svg").write_text(plot(groups))
