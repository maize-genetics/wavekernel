"""Validate WK19 JSONL[.gz] and report paired batch and whole-mix latencies."""

import csv
import gzip
import json
import sys
from statistics import median

from wk08 import check


METHODS = ("single", "pool", "metal", "policy")
CASES = (
    (1, 150, 500), (32, 150, 500), (256, 150, 10),
    (256, "fallback_heavy", None), (8192, "mixed", None),
    (8192, 1000, 500), (32768, 1000, 500), (2048, 2000, 500),
    (8192, 2000, 500), (8192, 2000, 100), (8192, 2000, 1300),
)


def evaluation(round_id, i):
    n, length, rate = CASES[i]
    work = dict(layout=length, pairs=n) if rate is None else dict(
        layout="grouped", pairs=n, length=length, edit_bps=rate)
    return dict(round=round_id, seed=0x1900 + round_id * 256 + i, workload=work)


def measure(records, expected, seen):
    row = next(records)
    work = expected["workload"]
    n = work["pairs"]
    length = work.get("length")
    route, reason = "pool", "outside_m5_window"
    if n == 1:
        route, reason = "single", "no_parallel_work"
    elif (length == 2000 and n >= 8192) or (length == 1000 and n >= 32768):
        route, reason = "metal", "m5_large_uniform"
    checksum = row["checksum"]
    costs = row["optimal_costs"]
    check(row["type"] == "workload" and row["evaluation"] == expected and not row["mock"]
          and (row["route"], row["reason"]) == (route, reason)
          and len(bytes.fromhex(checksum)) == 32 and checksum not in seen
          and len(costs) == n and all(type(c) is int and c >= 0 for c in costs), expected)
    seen.add(checksum)
    misses = sum(c > 288 for c in costs)
    check(misses < n, "all-fallback batch: no qualifying Metal comparison")
    times = {m: [] for m in METHODS}
    repeats = {}
    recovery = []
    for t in range(10):
        offset = (t // 2) % 4
        order = METHODS[offset:] + METHODS[:offset]
        if t % 2:
            order = order[::-1]
        for pos, method in enumerate(order):
            trial = next(records)
            engine = route if method == "policy" else method
            gpu = engine == "metal"
            m = trial["metrics"]
            count = m["repeats"]
            check(trial["type"] == "trial" and trial["checksum"] == checksum
                  and (trial["trial"], trial["position"]) == (t, pos)
                  and (trial["method"], trial["engine"]) == (method, engine)
                  and m["error"] is None and m["disagreements"] == m["raw_disagreements"] == 0
                  and 1 <= count <= 4096 and repeats.setdefault(method, count) == count
                  and m["gpu_completed"] == (count * (n - misses) if gpu else 0)
                  and m["fallback_count"] == (count * misses if gpu else 0)
                  and 0 <= m["fallback_ns"] <= m["elapsed_ns"] and m["elapsed_ns"] > 0
                  and (m["fallback_ns"] > 0) == bool(gpu and misses), trial)
            times[method].append(m["elapsed_ns"] / count)
            if method == "policy":
                recovery.append(m["fallback_ns"] / count)
    label = f"{length}bp_{work['edit_bps']}bps" if length else work["layout"]
    return (label, n, route, reason), times, misses, misses if route == "metal" else 0, recovery


def summary(round_id, label, times, misses, routed, recovery):
    medians = {k: median(v) for k, v in times.items()}
    best = min(METHODS[:3], key=medians.get)
    ratios = {m: sorted(a / b for a, b in zip(times[m], times["policy"])) for m in METHODS[:3]}
    wins = [sum(r > 1.05 for r in ratios[m]) for m in METHODS[:3]]
    losses = sum(r < 1 / 1.05 for r in ratios[best])
    paired = ratios[best]
    pool_over_metal = [p / g for p, g in zip(times["pool"], times["metal"])]
    gpu_wins = sum(r > 1.05 for r in pool_over_metal)
    pool_wins = sum(r < 1 / 1.05 for r in pool_over_metal)
    result = "policy" if min(wins) >= 8 else best if losses >= 8 else "inconclusive"
    return [round_id, *label, *(round(ns / 1000, 3) for ns in medians.values()),
            misses, routed, round(median(recovery) / 1000, 3), best,
            *(round(x, 4) for x in (paired[2], median(paired), paired[7])),
            *wins, losses, result, gpu_wins, pool_wins]


def report(records):
    h = next(records)
    plan = [evaluation(r, i) for r in range(2) for i in range(len(CASES))]
    check(h["type"] == "run" and h["schema"] == "wavekernel-selection-v1"
          and h["mode"] == "selection" and h["plan"] == plan and h["source"] == "synthetic"
          and h["build"]["profile"] == "release" and h["build"]["gpu"] and h["build"]["wfa2"]
          and h["parity_verified"] and not h["mock"] and not h["profiling"]
          and h["timing"] == "paired_host_end_to_end" and h["trials"] == 10
          and h["chip"] == h["adapter"] == "Apple M5" and h["backend"] == "Metal"
          and h["encoding"] == "two_bit" and h["pairs_per_workgroup"] == 1
          and h["lanes"] == 64 and h["score_limit"] == 288 and h["workers"] == 10
          and h["engine_workers"] == dict(single=1, pool=10, metal_recovery=4), "invalid run")
    seen = set()
    rows = []
    for r in range(2):
        total = {m: [0] * 10 for m in METHODS}
        recovery = [0] * 10
        misses = routed = 0
        for i in range(len(CASES)):
            cell = measure(records, evaluation(r, i), seen)
            rows.append(summary(r, *cell))
            _, times, gpu_count, policy_count, ns = cell
            for m in METHODS:
                total[m] = [a + b for a, b in zip(total[m], times[m])]
            recovery = [a + b for a, b in zip(recovery, ns)]
            misses += gpu_count
            routed += policy_count
        label = ("whole_mix", sum(c[0] for c in CASES), "-", "-")
        rows.append(summary(r, label, total, misses, routed, recovery))
    check(not any(True for _ in records), "unexpected trailing records")
    return rows


if __name__ == "__main__":
    path = sys.argv[1]
    with (gzip.open if path.endswith(".gz") else open)(path, "rt") as stream:
        results = report(map(json.loads, stream))
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    writer.writerow("round workload pairs route reason single_us pool_us metal_us policy_us "
                    "metal_misses policy_misses policy_recovery_us best_fixed "
                    "best_over_policy_q1 median q3 wins_vs_single wins_vs_pool wins_vs_metal "
                    "losses_vs_best decision metal_wins_vs_pool pool_wins_vs_metal".split())
    writer.writerows(results)
