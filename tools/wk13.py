"""Validate WK13's paired Metal runs and retain per-batch tail evidence."""

import csv
import hashlib
import json
import math
import sys
from contextlib import redirect_stdout
from pathlib import Path
from statistics import median

from wk08 import check, read

PAIRS = [1, 2, 4]
STORAGE = {"1": 1920, "2": 3776, "4": 7520}
ALTERNATING = "23af5ac236148b4b0d1b2d25a96afc6d18a0b6cc8b04bf2a07d8b4588764ad19"


def inputs():
    root = Path(__file__).resolve().parents[1] / "docs/poc"
    synthetic = read(root / "synthetic.jsonl", "synthetic", "full")
    maize = read(root / "maize.jsonl", "maize_development", "full")
    return {
        "150-1": synthetic[150, 1, 8192][0],
        "150-5": synthetic[150, 5, 8192][0],
        "alternating": dict(type="workload", mock=False, checksum=ALTERNATING,
                            optimal_costs=[0, 33] * 1024,
                            workload=dict(source="synthetic", length=150, edit_percent=None,
                                          pairs=2048, layout="alternating")),
        "mixed": synthetic[None, None, 2048][0],
        "maize": maize[None, None, 256][0],
    }


def summarize(stats, rows, control, n, done):
    times = [r["latency_ns"] for r in rows]
    samples = sorted(t for r in rows for t in r["batch_ns"])
    p95 = samples[math.ceil(len(samples) * .95) - 1]
    ratios = [c["latency_ns"] / t for c, t in zip(control, times)]
    wins = sum(r > 1.05 for r in ratios)
    losses = sum(r < 1 / 1.05 for r in ratios)
    outcome = "baseline" if rows is control else "inconclusive"
    if wins >= 8:
        outcome = "variant"
    elif losses >= 8:
        outcome = "control"
    pps = median(n * 1e9 / t for t in times)
    group = median(r["grouping_ns"] / r["repeats"] for r in rows)
    recovery = median(r["fallback_ns"] / r["repeats"] for r in rows)
    check(stats["eligible"] and stats["outcome"] == outcome
          and stats["gpu_completed"] == done and stats["fallback_count"] == n - done
          and stats["p95_batch_ns"] == p95 and stats["control_over_variant"] == ratios
          and math.isclose(stats["ratio"]["median"], median(ratios))
          and math.isclose(stats["latency_ns"]["median"], median(times))
          and math.isclose(stats["pairs_per_second"]["median"], pps)
          and math.isclose(stats["grouping_ns"]["median"], group)
          and math.isclose(stats["fallback_ns"]["median"], recovery), stats)
    print(f"  {stats['pairs_per_group']}{'G' if stats['grouped'] else ' '}"
          f" {median(times)/1000:.2f} us, p95 {p95/1000:.2f} us, {pps:.0f}/s,"
          f" grouping {group/1000:.2f} us, recovery {recovery/1000:.2f} us,"
          f" {median(ratios):.3f}x {wins}/{losses} {outcome}")


def sweep(path, frozen):
    raw = path.read_bytes()
    run, *records = map(json.loads, raw.splitlines())
    check(run["schema"] == "wavekernel-pairs-per-group-v1" and run["backend"] == "Metal"
          and run["build"]["profile"] == "release" and run["parity_verified"]
          and not run["mock"] and not run["profiling"] and run["workers"] == 4
          and run["score_limit"] == 32 and run["lanes"] == 64 and run["encoding"] == "byte"
          and run["requested_pairs_per_group"] == run["supported_pairs_per_group"] == PAIRS
          and run["workgroup_storage_bytes"] == STORAGE and not run["skipped"]
          and run["device_limits"]["max_compute_workgroup_storage_size"] >= max(STORAGE.values())
          and run["trials"] == 10, path)
    print(path.name, run["adapter"], hashlib.sha256(raw).hexdigest(), run["cold_ns"])
    for cell, expected in frozen.items():
        first = records.pop(0)
        check(first == dict(expected, score_limit=32), f"changed input or WFA2 costs: {cell}")
        work = first["workload"]
        n = work["pairs"]
        done = sum(c <= 32 for c in first["optimal_costs"])
        print(cell, first["checksum"], n - done, "recoveries/batch")
        orders = [False] if work["layout"] == "grouped" else [False, True]
        settings = [(p, g) for g in orders for p in PAIRS]
        by_setting = {k: [] for k in settings}
        repeats = records[0]["repeats"]
        for trial in range(10):
            shift = trial // 2 % len(settings)
            order = settings[shift:] + settings[:shift]
            if trial % 2:
                order.reverse()
            for position, (pairs, grouped) in enumerate(order):
                row = records.pop(0)
                check(row["type"] == "trial" and row["trial"] == trial and row["position"] == position
                      and row["workload"] == work and row["checksum"] == first["checksum"]
                      and (row["pairs_per_group"], row["grouped"]) == (pairs, grouped)
                      and not row["mock"] and not row["error"]
                      and not row["raw_disagreements"] and not row["disagreements"]
                      and row["gpu_completed"] == done * repeats > 0
                      and row["fallback_count"] == (n - done) * repeats
                      and (row["fallback_ns"] > 0) == (done != n)
                      and (row["grouping_ns"] > 0) == grouped
                      and row["grouping_ns"] + row["fallback_ns"] <= row["elapsed_ns"]
                      and len(row["batch_ns"]) == row["repeats"] == repeats >= 10
                      and min(row["batch_ns"]) > 0 and sum(row["batch_ns"]) == row["elapsed_ns"]
                      and row["latency_ns"] == row["elapsed_ns"] / repeats, row)
                by_setting[pairs, grouped].append(row)
                yield [path.stem, cell, trial, position, pairs, int(grouped), repeats,
                       row["elapsed_ns"], row["gpu_completed"], row["fallback_count"],
                       row["fallback_ns"], row["grouping_ns"], ",".join(map(str, row["batch_ns"]))]
        summary = records.pop(0)
        check(summary["type"] == "summary" and summary["eligible"] and summary["valid"]
              and not summary["mock"] and not summary["all_fallback"]
              and summary["workload"] == work and summary["checksum"] == first["checksum"]
              and [(s["pairs_per_group"], s["grouped"]) for s in summary["statistics"]] == settings, cell)
        for stats, key in zip(summary["statistics"], settings):
            summarize(stats, by_setting[key], by_setting[1, False], n, done)
    check(not records, "unexpected trailing records")


if __name__ == "__main__":
    with redirect_stdout(sys.stderr):
        frozen = inputs()
        rows = [r for run in "ab" for r in sweep(Path(sys.argv[1]) / f"groups-{run}.jsonl", frozen)]
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    writer.writerow(["run", "cell", "trial", "position", "pairs_per_group", "grouped", "repeats",
                     "elapsed_ns", "gpu_completed", "fallback_count", "fallback_ns", "grouping_ns", "batch_ns"])
    writer.writerows(rows)
