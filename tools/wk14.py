"""Check WK14's depth comparisons and export trial totals and ordered latencies."""

import csv
import hashlib
import json
import math
import sys
from contextlib import redirect_stdout
from pathlib import Path
from statistics import median

from wk08 import check, read


def inputs():
    root = Path(__file__).resolve().parents[1] / "docs/poc"
    synthetic = read(root / "synthetic.jsonl", "synthetic", "full")
    maize = read(root / "maize.jsonl", "maize_development", "full")
    # WK11's cost-289 every 64th pair; remaining costs are exactly 16.
    stress = dict(type="workload", mock=False, score_limit=288,
                  checksum="1f450970aa7bef38add089aac178505c157517f5de5d8b46a7a9809452ddd31a",
                  optimal_costs=([289] + [16] * 63) * 32,
                  workload=dict(source="synthetic", layout="controlled", length=1000,
                                pairs=2048, edit_percent=None, mix=dict(high_cost=289, every=64)))
    # Per-batch upload includes metadata and padded bases, not score readback.
    return [
        ("maize", maize[None, None, 256][0], 302520 - 12 * 256),
        ("recovery", stress, 2020 * 2048),
        ("1pct", synthetic[1000, 1, 8192][0], 16646052 - 12 * 8192),
        ("5pct", synthetic[1000, 5, 8192][0], 16646160 - 12 * 8192),
    ]


def summary(rows, result, count, pairs):
    stats = result["statistics"]
    check(result["type"] == "summary" and result["valid"] and not result["all_fallback"]
          and result["eligible"] == (count > 1) and len(stats["depths"]) == 2, result)
    times = []
    for depth, details in enumerate(stats["depths"], 1):
        records = [r for r in rows if r["depth"] == depth]
        ns = [r["elapsed_ns"] for r in records]
        times.append(ns)
        pps = median(pairs * count * 1e9 / t for t in ns)
        samples = sorted(t for r in records for t in r["stream"]["batch_ns"])
        p95 = samples[math.ceil(.95 * len(samples)) - 1]
        peak = max(r["stream"]["peak_buffer_bytes"] for r in records)
        check(details["depth"] == depth and details["peak_buffer_bytes"] == peak
              and details["elapsed_ns"]["median"] == median(ns)
              and math.isclose(details["pairs_per_second"]["median"], pps)
              and details["batch_ns"] == dict(median=median(samples), p95=p95, max=max(samples)), details)
        print(f"  {count}x d{depth}: {median(ns)/1e6:.3f} ms, {pps:.0f}/s,"
              f" batch p50/p95 {median(samples)/1e6:.3f}/{p95/1e6:.3f} ms,"
              f" buffers {peak}, host pack {records[0]['stream']['packing_bytes']},"
              f" recovery {median(r['fallback_ns'] for r in records)/1e6:.3f} ms")
    ratios = [one / two for one, two in zip(*times)]
    wins = sum(r > 1.05 for r in ratios)
    losses = sum(r < 1 / 1.05 for r in ratios)
    outcome = "inconclusive"
    if count > 1 and wins >= 8:
        outcome = "two"
    elif count > 1 and losses >= 8:
        outcome = "one"
    check(stats["one_over_two"] == ratios and math.isclose(stats["ratio"]["median"], median(ratios))
          and stats["outcome"] == outcome, stats)
    print(f"  {median(ratios):.3f}x {wins}/{losses} {outcome}")


def sweep(path, frozen):
    raw = path.read_bytes()
    run, *records = map(json.loads, raw.splitlines())
    check(run["schema"] == "wavekernel-async-batches-v1" and run["backend"] == "Metal"
          and run["build"]["profile"] == "release" and run["parity_verified"]
          and not run["mock"] and not run["profiling"] and run["workers"] == 4
          and run["score_limit"] == 288 and run["lanes"] == 64 and run["encoding"] == "byte"
          and run["pairs_per_workgroup"] == 1 and run["depths"] == [1, 2]
          and run["batch_counts"] == [1, 8] and run["timing"] == "host_fill_to_drain"
          and run["trials"] == 10 and len(records) == 43 * len(frozen), path)
    print(path.name, run["adapter"], hashlib.sha256(raw).hexdigest(), run["cold_ns"])
    previous = 0
    for cell, expected, upload in frozen:
        first = records.pop(0)
        check(first == expected, f"changed inputs or WFA2 scores: {cell}")
        work = first["workload"]
        n = work["pairs"]
        misses = sum(c > 288 for c in first["optimal_costs"])
        slot = upload + 24 * n  # separate score and readback buffers
        print(cell, first["checksum"], misses, "recoveries per batch")
        for count in (1, 8):
            rows, result = records[:20], records[20]
            del records[:21]
            check(all(r["workload"] == work and r["checksum"] == first["checksum"]
                      and not r["mock"] and r["batches"] == count for r in rows + [result]), cell)
            for i, r in enumerate(rows):
                trial, position = divmod(i, 2)
                depth = 1 + (trial + position) % 2
                peak = min(depth, count)
                s = r["stream"]
                # One batch uses only slot zero. The other slot, if allocated,
                # still retains the preceding workload's high water mark.
                buffers = slot + (depth - 1) * (previous if count == 1 else slot)
                check(r["type"] == "trial" and r["depth"] == depth and r["trial"] == trial
                      and r["position"] == position and r["repeats"] == 1
                      and not r["error"] and not r["raw_disagreements"] and not r["disagreements"]
                      and r["gpu_completed"] == count * (n - misses) > 0
                      and r["fallback_count"] == count * misses
                      and (r["fallback_ns"] > 0) == bool(misses) and r["fallback_ns"] <= r["elapsed_ns"]
                      and s["submissions"] == len(s["batch_ns"]) == count and s["peak_depth"] == peak
                      and s["peak_buffer_bytes"] == buffers and s["peak_upload_bytes"] == peak * upload
                      and s["packing_bytes"] >= upload and min(s["batch_ns"]) > 0
                      and sum(s["batch_ns"]) <= peak * r["elapsed_ns"]
                      and max(s["batch_ns"]) <= r["elapsed_ns"]
                      and math.isclose(r["pairs_per_second"], n * count * 1e9 / r["elapsed_ns"]), r)
                yield [path.stem, cell, count, trial, position, depth, r["elapsed_ns"],
                       r["gpu_completed"], r["fallback_count"], r["fallback_ns"], s["submissions"],
                       peak, buffers, s["peak_upload_bytes"], s["packing_bytes"], ",".join(map(str, s["batch_ns"]))]
            summary(rows, result, count, n)
        previous = slot


if __name__ == "__main__":
    with redirect_stdout(sys.stderr):
        frozen = inputs()
        rows = [r for run in "ab" for r in sweep(Path(sys.argv[1]) / f"stream-{run}.jsonl", frozen)]
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    writer.writerow(["run", "cell", "batches", "trial", "position", "depth", "elapsed_ns",
                     "gpu_completed", "fallback_count", "fallback_ns", "submissions", "peak_depth",
                     "peak_buffer_bytes", "peak_upload_bytes", "packing_bytes", "batch_ns"])
    writer.writerows(rows)
