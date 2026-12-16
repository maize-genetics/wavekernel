"""Verify the two WK10 Metal sweeps and export paired integer ns totals."""

import csv
import hashlib
import json
import math
import sys
from contextlib import redirect_stdout
from pathlib import Path
from statistics import median

from wk08 import check, read

WIDTHS = [16, 32, 64, 128]


def sweep(path, baseline):
    raw = path.read_bytes()
    run, *records = map(json.loads, raw.splitlines())
    check(run["schema"] == "wavekernel-workgroup-sizes-v1" and run["backend"] == "Metal"
          and run["build"]["profile"] == "release" and run["parity_verified"]
          and not run["mock"] and not run["profiling"] and run["workers"] == 4
          and run["score_limit"] == 288 and run["encoding"] == "byte"
          and run["pairs_per_workgroup"] == 1 and run["control_lanes"] == 64
          and run["requested_lanes"] == run["supported_lanes"] == WIDTHS
          and not run["skipped"] and run["trials"] == 10 and len(records) == 210, path)
    print(path.name, run["adapter"], hashlib.sha256(raw).hexdigest(), run["cold_ns"])
    for i, (cell, original) in enumerate(baseline.items()):
        first, *trials, summary = records[i * 42:(i + 1) * 42]
        check(first == original, f"WK08 inputs, limit or costs changed: {cell}")
        check(summary["type"] == "summary" and summary["valid"] and summary["eligible"]
              and not summary["all_fallback"], cell)
        repeats = trials[0]["repeats"]
        times = {width: [] for width in WIDTHS}
        for trial in range(10):
            shift = trial // 2 % 4
            order = WIDTHS[shift:] + WIDTHS[:shift]
            if trial % 2:
                order.reverse()
            totals = {}
            for pos, width in enumerate(order):
                row = trials[trial * 4 + pos]
                check(row["type"] == "trial" and row["trial"] == trial and row["position"] == pos
                      and row["lanes"] == width and not row["mock"] and not row["error"]
                      and row["workload"] == first["workload"] and row["checksum"] == first["checksum"]
                      and not row["raw_disagreements"] and not row["disagreements"]
                      and row["repeats"] == repeats > 0 and row["fallback_count"] == row["fallback_ns"] == 0
                      and row["gpu_completed"] == first["workload"]["pairs"] * repeats
                      and row["latency_ns"] == row["elapsed_ns"] / repeats > 0, row)
                totals[width] = row["elapsed_ns"]
                times[width].append(row["latency_ns"])
            yield [path.stem, cell, trial, repeats, *[totals[w] for w in WIDTHS]]
        check([s["lanes"] for s in summary["statistics"]] == WIDTHS, cell)
        print(cell, first["checksum"], "repeats", repeats)
        for stats in summary["statistics"]:
            width = stats["lanes"]
            ns = times[width]
            ratios = [a / b for a, b in zip(times[64], ns)]
            wins = sum(r > 1.05 for r in ratios)
            losses = sum(r < 1 / 1.05 for r in ratios)
            outcome = "baseline" if width == 64 else "inconclusive"
            if wins >= 8:
                outcome = "variant"
            elif losses >= 8:
                outcome = "control"
            check(stats["outcome"] == outcome and stats["control_over_variant"] == ratios
                  and math.isclose(stats["latency_ns"]["median"], median(ns))
                  and math.isclose(stats["ratio"]["median"], median(ratios)), stats)
            print(f"  {width}: {median(ns) / 1000:.2f} us  {median(ratios):.3f}x"
                  f"  wins/losses {wins}/{losses}  {outcome}")


def replay(folder):
    frozen = Path(__file__).resolve().parents[1] / "docs" / "poc"
    read(folder / "smoke.jsonl", "synthetic", "smoke")
    synthetic = read(frozen / "synthetic.jsonl", "synthetic", "full")
    maize = read(frozen / "maize.jsonl", "maize_development", "full")
    baseline = {
        "150-1": synthetic[150, 1, 8192][0], "150-5": synthetic[150, 5, 8192][0],
        "1000-5": synthetic[1000, 5, 8192][0], "maize-150": maize[150, None, 32][0],
        "maize-mixed": maize[None, None, 256][0],
    }
    for name in ("widths-a.jsonl", "widths-b.jsonl"):
        yield from sweep(folder / name, baseline)


if __name__ == "__main__":
    with redirect_stdout(sys.stderr):
        rows = list(replay(Path(sys.argv[1])))
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    writer.writerow(["run", "cell", "trial", "repeats", *[f"lanes_{w}_ns" for w in WIDTHS]])
    writer.writerows(rows)
