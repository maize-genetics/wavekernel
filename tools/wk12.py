"""Verify WK12 Metal sweeps and export paired, unrounded trial totals."""

import csv
import hashlib
import json
import math
import sys
from contextlib import redirect_stdout
from pathlib import Path
from statistics import median

from wk08 import check, read
from wk09 import HOST

VARIANTS = ["byte", "word", "two_bit"]


def pair(run, off, on, payload, n):
    p, copies = on["phases"], on["transfers"]
    reps = on["repeats"]
    check(off["phases"] is None and off["transfers"] is None and p["dispatches"] == reps, on)
    host = {k + "_ns": p[k + "_ns"] for k in HOST}
    check(min(host.values()) >= 0 and sum(host.values()) <= on["elapsed_ns"], on)
    device, invalid = p["gpu_compute_ns"], p["invalid_timestamp_count"]
    supported = run["timestamp_period_ns"] is not None
    check(0 <= invalid <= reps, on)
    if not supported or invalid:
        check(device is None, on)
    else:
        check(0 < device <= p["submission_ns"] + p["waiting_ns"], on)
    bases = (payload + 15) // 16 * 4 if on["extension"] == "two_bit" else payload
    check(copies == dict(input_bytes=20*n*reps, base_bytes=bases*reps,
                         score_bytes=12*n*reps, timestamp_bytes=16*reps if supported else 0), on)
    return dict(trial=on["trial"], extension=on["extension"], repeats=reps,
                ordinary_ns=off["elapsed_ns"], profiled_ns=on["elapsed_ns"],
                **copies, **host, gpu_compute_ns=device, invalid_timestamps=invalid)


def summarize(rows, stats, n):
    def series(variant, key):
        return [r[key] / r["repeats"] for r in rows if r["extension"] == variant]

    check([s["extension"] for s in stats] == VARIANTS, stats)
    for s in stats:
        variant = s["extension"]
        times = series(variant, "ordinary_ns")
        ratios = [a / b for a, b in zip(series("byte", "ordinary_ns"), times)]
        wins = sum(r > 1.05 for r in ratios)
        losses = sum(r < 1 / 1.05 for r in ratios)
        outcome = "baseline" if variant == "byte" else "inconclusive"
        if wins >= 8:
            outcome = "variant"
        elif losses >= 8:
            outcome = "control"
        packing = median(series(variant, "packing_ns"))
        check(s["outcome"] == outcome and s["control_over_variant"] == ratios
              and math.isclose(median(ratios), s["ratio"]["median"])
              and math.isclose(median(times), s["latency_ns"]["median"])
              and math.isclose(median(n * 1e9 / t for t in times), s["pairs_per_second"]["median"])
              and math.isclose(packing, s["packing_ns"]["median"]), s)
        group = [r for r in rows if r["extension"] == variant]
        device = None
        if all(r["gpu_compute_ns"] is not None for r in group):
            device = median(series(variant, "gpu_compute_ns"))
            check(math.isclose(device, s["gpu_compute_ns"]["median"]), s)
        else:
            check(s["gpu_compute_ns"] is None, s)
        print(variant, "ordinary/packing/device us", round(median(times)/1000, 2),
              round(packing/1000, 2), None if device is None else round(device/1000, 2),
              "invalid", sum(r["invalid_timestamps"] for r in group),
              "bytes", int(median(series(variant, "base_bytes"))) + 32*n,
              f"{median(ratios):.3f}x {wins}/{losses} {outcome}")


def sweep(path, frozen):
    raw = path.read_bytes()
    run, *records = map(json.loads, raw.splitlines())
    check(run["schema"] == "wavekernel-extensions-v1" and run["backend"] == "Metal"
          and run["build"]["profile"] == "release" and run["parity_verified"]
          and not run["mock"] and run["workers"] == 4 and run["score_limit"] == 288
          and run["extensions"] == VARIANTS and run["lanes"] == 64
          and run["pairs_per_workgroup"] == 1 and run["workgroup_storage_bytes"] == 16256
          and run["trials"] == 10 and len(records) == 4 * 62, path)
    print(path.name, run["adapter"], hashlib.sha256(raw).hexdigest(), run["cold_ns"])
    for i, cell in enumerate(["identical", "1%", "5%", "maize"]):
        first, *trials, summary = records[i*62:(i+1)*62]
        work = first["workload"]
        n = work["pairs"]
        if i == 0:
            check(n == 8192 and work["layout"] == "identical" and work["length"] == 1000
                  and first["optimal_costs"] == [0] * n
                  and first["checksum"] == "61fdd0c9c8b3a03a1d77a05f37c14df36417ebffcc79d70fe82dc62625afc55f", cell)
        else:
            check(first == frozen[i - 1], f"WK08 workload, checksum or costs changed: {cell}")
        check(first["type"] == "workload" and summary["type"] == "summary" and summary["valid"]
              and summary["eligible"] and not summary["all_fallback"], cell)
        reps = trials[0]["repeats"]
        payload = trials[1]["transfers"]["base_bytes"] // reps
        check(payload > 0 and payload % 4 == 0 and (i or payload == n * 2000), cell)
        print(cell, first["checksum"], "repeats", reps)
        rows = []
        for trial in range(10):
            shift = trial // 2 % 3
            order = VARIANTS[shift:] + VARIANTS[:shift]
            if trial % 2:
                order.reverse()
            for j, variant in enumerate(order):
                start = 6*trial + 2*j
                block = trials[start:start+2]
                for slot, row in enumerate(block):
                    check(row["type"] == "trial" and row["trial"] == trial and row["position"] == 2*j+slot
                          and row["workload"] == work and row["checksum"] == first["checksum"]
                          and row["extension"] == variant and row["profiling"] == bool((trial+slot) % 2)
                          and not row["mock"] and not row["error"] and row["repeats"] == reps > 0
                          and not row["raw_disagreements"] and not row["disagreements"]
                          and row["fallback_count"] == row["fallback_ns"] == 0
                          and row["gpu_completed"] == n * reps
                          and row["latency_ns"] == row["elapsed_ns"] / reps > 0, row)
                off, on = sorted(block, key=lambda r: r["profiling"])
                rows.append(dict(run=path.stem, cell=cell, **pair(run, off, on, payload, n)))
        summarize(rows, summary["statistics"], n)
        yield from rows


def replay(folder):
    root = Path(__file__).resolve().parents[1] / "docs/poc"
    synthetic = read(root / "synthetic.jsonl", "synthetic", "full")
    maize = read(root / "maize.jsonl", "maize_development", "full")
    frozen = [synthetic[1000, rate, 8192][0] for rate in (1, 5)] + [maize[None, None, 256][0]]
    for name in ("extensions-a.jsonl", "extensions-b.jsonl"):
        yield from sweep(folder / name, frozen)


if __name__ == "__main__":
    with redirect_stdout(sys.stderr):
        rows = list(replay(Path(sys.argv[1])))
    writer = csv.DictWriter(sys.stdout, fieldnames=list(rows[0]), delimiter="\t", lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)
