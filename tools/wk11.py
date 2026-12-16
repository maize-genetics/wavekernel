"""Check the WK11 four-limit Metal sweeps and export integer trial totals."""

import csv
import hashlib
import json
import math
import sys
from contextlib import redirect_stdout
from pathlib import Path
from statistics import median

from wk08 import check, read

LIMITS = [32, 64, 128, 288]
STORAGE = {"32": 1920, "64": 3712, "128": 7296, "288": 16256}
MIXES = [(16, 1)] + [(s + 1, every) for s in LIMITS for every in (64, 2, 1)]


def sweep(path, frozen, inputs):
    raw = path.read_bytes()
    run, *records = map(json.loads, raw.splitlines())
    check(run["schema"] == "wavekernel-score-limits-v1" and run["backend"] == "Metal"
          and run["build"]["profile"] == "release" and run["parity_verified"]
          and not run["mock"] and not run["profiling"] and run["workers"] == 4
          and run["score_limit"] == run["control_limit"] == 288 and run["lanes"] == 64
          and run["pairs_per_workgroup"] == 1 and run["encoding"] == "byte"
          and run["requested_limits"] == run["supported_limits"] == LIMITS
          and run["workgroup_storage_bytes"] == STORAGE
          and run["device_limits"]["max_compute_workgroup_storage_size"] >= max(STORAGE.values())
          and not run["skipped"] and run["trials"] == 10 and len(records) == 15 * 42, path)
    print(path.name, run["adapter"], hashlib.sha256(raw).hexdigest(), run["cold_ns"])
    for i in range(15):
        first, *trials, summary = records[i * 42:(i + 1) * 42]
        work = first["workload"]
        n = work["pairs"]
        costs = first["optimal_costs"]
        if i < 2:
            rate = [1, 5][i]
            cell = f"wk08-{rate}"
            check(first == frozen[1000, rate, 8192][0], f"changed WK08 inputs or costs: {cell}")
        else:
            high, every = MIXES[i - 2]
            cell = f"cost{high}-every{every}"
            check(n == 2048 and work["layout"] == "controlled" and work["length"] == 1000
                  and work["mix"] == {"high_cost": high, "every": every}
                  and costs == [high if j % every == 0 else 16 for j in range(n)], cell)
        check(first["type"] == "workload" and first == inputs.setdefault(cell, first), cell)
        check(all(not r["mock"] and r["checksum"] == first["checksum"] and r["workload"] == work
                  for r in [first, *trials, summary]), cell)
        done = {s: sum(c <= s for c in costs) for s in LIMITS}
        check(summary["type"] == "summary" and summary["valid"]
              and summary["eligible"] == bool(done[288]) and summary["all_fallback"] == (done[288] == 0)
              and [x["score_limit"] for x in summary["statistics"]] == LIMITS, cell)
        repeats = trials[0]["repeats"]
        times = {s: [] for s in LIMITS}
        recovery = {s: [] for s in LIMITS}
        for trial in range(10):
            shift = trial // 2 % 4
            order = LIMITS[shift:] + LIMITS[:shift]
            if trial % 2:
                order.reverse()
            totals = {}
            for pos, s in enumerate(order):
                row = trials[4 * trial + pos]
                check(row["type"] == "trial" and row["trial"] == trial and row["position"] == pos
                      and row["score_limit"] == s and row["repeats"] == repeats > 0
                      and not row["error"] and not row["raw_disagreements"] and not row["disagreements"]
                      and row["gpu_completed"] == done[s] * repeats
                      and row["fallback_count"] == (n - done[s]) * repeats
                      and (row["fallback_ns"] == 0) == (done[s] == n)
                      and 0 <= row["fallback_ns"] <= row["elapsed_ns"]
                      and row["latency_ns"] == row["elapsed_ns"] / repeats > 0, row)
                times[s].append(row["latency_ns"])
                recovery[s].append(row["fallback_ns"] / repeats)
                totals[s] = [row[k] for k in ("elapsed_ns", "gpu_completed", "fallback_count", "fallback_ns")]
            yield [path.stem, cell, trial, repeats, *[v for s in LIMITS for v in totals[s]]]
        print(cell, first["checksum"])
        for stats in summary["statistics"]:
            s = stats["score_limit"]
            ratios = [a / b for a, b in zip(times[288], times[s])]
            wins = sum(r > 1.05 for r in ratios)
            losses = sum(r < 1 / 1.05 for r in ratios)
            outcome = "baseline" if s == 288 else "inconclusive"
            if done[s] and wins >= 8:
                outcome = "variant"
            elif done[s] and losses >= 8:
                outcome = "control"
            pps = median(n * 1e9 / t for t in times[s])
            check(stats["eligible"] == bool(done[s]) and stats["outcome"] == outcome
                  and stats["gpu_completed"] == done[s] and stats["fallback_count"] == n - done[s]
                  and stats["control_over_variant"] == ratios
                  and math.isclose(stats["ratio"]["median"], median(ratios))
                  and math.isclose(stats["latency_ns"]["median"], median(times[s]))
                  and math.isclose(stats["pairs_per_second"]["median"], pps)
                  and math.isclose(stats["fallback_ns"]["median"], median(recovery[s])), stats)
            print(f"  {s}: {median(times[s])/1e6:.3f} ms {pps:.0f}/s {done[s]} GPU"
                  f" {median(recovery[s])/1e6:.3f} ms recovery {median(ratios):.3f}x"
                  f" {wins}/{losses} {outcome}")


def replay(folder):
    frozen = read(Path(__file__).resolve().parents[1] / "docs/poc/synthetic.jsonl", "synthetic", "full")
    inputs = {}
    for name in ("limits-a.jsonl", "limits-b.jsonl"):
        yield from sweep(folder / name, frozen, inputs)


if __name__ == "__main__":
    with redirect_stdout(sys.stderr):
        rows = list(replay(Path(sys.argv[1])))
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    fields = ("elapsed_ns", "gpu_completed", "fallback_count", "fallback_ns")
    writer.writerow(["run", "cell", "trial", "repeats", *[f"s{s}_{k}" for s in LIMITS for k in fields]])
    writer.writerows(rows)
