"""Replay both Experiment 3 launches; emit one CSV row per workload and round."""
import argparse
import csv
import hashlib
import sys
from pathlib import Path
from statistics import median

from wk08 import check
from wk_controls import load

METHODS = ["cpu", "gpu", "pre_cpu", "pre_gpu"]
SIZES = [0, 10, 50, 100, 200, 300, 500]
# From Experiment 2 primary-{1,2}.jsonl.gz, in recorded workload order.
# Per cell: 32-byte input hash, then 50,000 little-endian u32 WFA2 costs.
EXPERIMENT_2 = {
    1: "2e8d0ac9ad1752dfeebdfaca632551fa1bada2405131faa71f4845c1a6e6b0cd",
    2: "58e3c3b4e8ec40973b1f484d8e1194eec942d205083e32d3fdb6beb65d56f177",
}


def plan(mode):
    n = 50000 if mode == "primary" else 5000
    cells = [(size, 1, n) for size in SIZES]
    if mode == "pilot":
        cells += [(None, 1, n), (-200, 1, n), (-500, 1, n), (500, 0, n),
                  (5000, 0, 8), (-5000, 1, 8)]
    return [dict(gap=g, background_pct=b, pairs=p) for g, b, p in cells]


def observations(records, workload):
    costs = workload["optimal_costs"]
    n = workload["cell"]["pairs"]
    check(len(costs) == n and all(isinstance(c, int) and c >= 0 for c in costs), "oracle")
    over = sum(c > 288 for c in costs)
    times = {name: [] for name in METHODS}
    prep = {name: [] for name in METHODS[2:]}
    counts = {}
    for trial in range(10):
        start = (trial // 2) % 4
        order = METHODS[start:] + METHODS[:start]
        if trial % 2:
            order.reverse()
        for position, name in enumerate(order):
            r = next(records)
            m = r["metrics"]
            check(r["type"] == "trial" and r["method"] == name and r["trial"] == trial
                  and r["position"] == position and r["checksum"] == workload["checksum"]
                  and m["repeats"] == 1 and m["elapsed_ns"] > 0 and m["error"] is None
                  and m["raw_disagreements"] == m["disagreements"] == 0, "invalid trial")
            times[name].append(m["elapsed_ns"])
            direct, cert, sent = (r[k] for k in ("direct", "certified", "submitted"))
            done, missed = m["gpu_completed"], m["fallback_count"]
            check(min(direct, cert, sent, done, missed) >= 0 and direct + cert + sent == n
                  and done + missed == (sent if name.endswith("gpu") else 0)
                  and 0 <= m["fallback_ns"] <= m["elapsed_ns"]
                  and (missed or not m["fallback_ns"]), "invalid routing")
            if name in prep:
                check(0 < r["preprocess_ns"] <= m["elapsed_ns"], "missing preprocessing")
                prep[name].append(r["preprocess_ns"])
            else:
                check(sent == n and r["preprocess_ns"] == 0, "baseline changed")
            route = direct, cert, sent, done, missed
            check(counts.setdefault(name, route) == route, "inconsistent counts")
    direct, cert, sent, done, missed = counts["pre_gpu"]
    check(counts["pre_cpu"][:3] == (direct, cert, sent) and counts["gpu"][4] == over
          and missed <= over and done <= n - over, "inconsistent dispatch")
    row = dict(direct=direct, certified=cert, submitted=sent, gpu_fallback=over,
               pre_gpu_completed=done, pre_gpu_fallback=missed)
    for name, values in times.items():
        row[name + "_ms"] = round(median(values) / 1e6, 6)
    for name, values in prep.items():
        row[name + "_scan_ms"] = round(median(values) / 1e6, 6)
    for i, base in enumerate(METHODS):
        for other in METHODS[i+1:]:
            ratios = [a / b for a, b in zip(times[base], times[other])]
            key = f"{other}_vs_{base}"
            row[key + "_speedup"] = round(median(ratios), 5)
            row[key + "_wins"] = sum(r > 1.05 for r in ratios)
            row[key + "_losses"] = sum(r < 1 / 1.05 for r in ratios)
    return row


def replay(records, number):
    header = records[0]
    mode = header["mode"]
    expected = plan(mode)
    if number == 2:
        expected.reverse()
    check(header["schema"] == "wavekernel-preprocess-v1" and mode in ("primary", "pilot")
          and header["round"] == number and header["seed"] == 0x3200 + number
          and header["plan"] == expected and header["methods"] == METHODS
          and header["warmups"] == 2 and header["trials"] == 10 and header["backbone"] == 2000
          and header["parity_verified"] and not header["mock"] and header["backend"] == "Metal"
          and header["build"]["profile"] == "release" and header["encoding"] == "two_bit"
          and header["engine_workers"] == dict(single=1, pool=10, metal_recovery=4, preprocess=10)
          and header["score_limit"] == 288, "unexpected experiment configuration")
    check(len(records) == 3 + 41 * len(expected), "incomplete run")
    for item, point in [(records[1], "before"), (records[-1], "after")]:
        check(item["type"] == "telemetry" and item["point"] == point, "missing telemetry")
    it = iter(records[2:-1])
    result = {}
    digest = hashlib.sha256()
    for cell in expected:
        w = next(it)
        check(w["type"] == "workload" and not w["mock"] and w["cell"] == cell, "wrong workload")
        key = cell["gap"], cell["background_pct"]
        result[key] = dict(round=number, **cell, checksum=w["checksum"], **observations(it, w))
        if mode == "primary":
            digest.update(bytes.fromhex(w["checksum"]))
            digest.update(b"".join(c.to_bytes(4, "little") for c in w["optimal_costs"]))
    if mode == "primary":
        check(digest.hexdigest() == EXPERIMENT_2[number], "Experiment 2 input or oracle drift")
    return result


def winner(rows):
    if all(r["submitted"] == 0 for r in rows):
        return "shortcut_only"
    wins = {name: 0 for name in METHODS}
    for i, base in enumerate(METHODS):
        for other in METHODS[i+1:]:
            key = f"{other}_vs_{base}"
            if all(r[key + "_wins"] >= 8 for r in rows):
                wins[other] += 1
            elif all(r[key + "_losses"] >= 8 for r in rows):
                wins[base] += 1
    return next((k for k, v in wins.items() if v == 3), "inconclusive")


def summarize(first, second):
    a, b = first[0], second[0]
    check(all(a[k] == b[k] for k in ("mode", "adapter", "binary_sha256", "os"))
          and a["session"] != b["session"], "unpaired launches")
    left, right = replay(first, 1), replay(second, 2)
    rows = []
    for key, one in left.items():
        two = right[key]
        check(one["checksum"] != two["checksum"], "rounds reused inputs")
        decision = winner([one, two])
        rows.extend(dict(**r, fastest=decision) for r in (one, two))
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rounds", nargs=2, type=Path)
    rows = summarize(*(load(path) for path in parser.parse_args().rounds))
    writer = csv.DictWriter(sys.stdout, fieldnames=list(rows[0]), lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)
