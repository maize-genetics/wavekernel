"""Verify a complete WK15 JSONL[.gz] and emit one TSV row per tested cell."""

import csv
import gzip
import hashlib
import json
import math
import sys
from collections import Counter, defaultdict
from contextlib import redirect_stdout
from pathlib import Path
from statistics import median

from wk08 import check, read


PLAN = "bf37b31c816a0660a0ec42e8147fe8cdb7c05df22912bb50c73078289241b4c0"
POOLS = [2, 4, 6, 8, 10]


def controls():
    root = Path(__file__).resolve().parents[1] / "docs/poc"
    with redirect_stdout(sys.stderr):
        synthetic = read(root / "synthetic.jsonl", "synthetic", "full")
        maize = read(root / "maize.jsonl", "maize_development", "full")
    return [synthetic[1000, rate, 8192][0] for rate in (1, 5)] + [maize[None, None, 256][0]]


def spread(stats, samples):
    values = sorted(samples)
    expected = (values[2], median(values), values[7])
    check(all(math.isclose(stats[k], v) for k, v in zip(("q1", "median", "q3"), expected)), stats)


def measure(records, cell, phase, seed, frozen=None, control=None):
    first = next(records)
    n = cell["pairs"]
    costs = first["optimal_costs"]
    checksum = first["checksum"]
    check(first["type"] == "workload" and first["workload"] == cell and not first["mock"]
          and first["phase"] == phase and first["seed"] == seed and first["score_limit"] == 288
          and first["frozen_pool"] == frozen and len(bytes.fromhex(checksum)) == 32
          and len(costs) == n and all(isinstance(c, int) and c >= 0 for c in costs), cell)
    if control:
        check(control["workload"] == cell["workload"] and control["optimal_costs"] == costs
              and control["checksum"] == checksum, "WK08 control changed")
    misses = sum(c > 288 for c in costs)
    pools = POOLS if frozen is None else sorted({4, frozen})
    # Index by CPU workers; None denotes Metal with its own recovery pool.
    settings = [1, *pools, None]
    times = {k: [] for k in settings}
    repeats = {}
    recovery = []
    for t in range(10):
        offset = (t // 2) % len(settings)
        order = settings[offset:] + settings[:offset]
        if t % 2:
            order.reverse()
        for pos, k in enumerate(order):
            r = next(records)
            count = r["repeats"]
            ns = r["elapsed_ns"] / count
            gpu = k is None
            engine = "metal" if gpu else "single" if k == 1 else "pool"
            check(r["type"] == "trial" and not r["mock"] and r["checksum"] == checksum
                  and r["phase"] == phase and r["trial"] == t and r["position"] == pos
                  and r["cpu_workers"] == k and r["engine"] == engine
                  and r["recovery_workers"] == (4 if gpu else None)
                  and not r["error"] and not r["disagreements"] and not r["raw_disagreements"]
                  and 1 <= count <= 4096 and repeats.setdefault(k, count) == count
                  and r["gpu_completed"] == (count * (n - misses) if gpu else 0)
                  and r["fallback_count"] == (count * misses if gpu else 0)
                  and 0 <= r["fallback_ns"] <= r["elapsed_ns"]
                  and (r["fallback_ns"] > 0) == bool(gpu and misses)
                  and ns > 0 and math.isclose(r["latency_ns"], ns)
                  and math.isclose(r["pairs_per_second"], n * 1e9 / ns), r)
            times[k].append(ns)
            if gpu:
                recovery.append(r["fallback_ns"] / count)

    result = next(records)
    medians = {k: median(vals) for k, vals in times.items()}
    selected = frozen or min(pools, key=medians.get)
    check(result["type"] == "summary" and result["valid"] and not result["mock"]
          and result["phase"] == phase and result["checksum"] == checksum
          and result["selected_pool"] == selected and result["eligible"] == (misses < n)
          and result["all_fallback"] == (misses == n)
          and len(result["statistics"]) == len(settings), cell)
    outcomes = {}
    ratios = {}
    for k, stats in zip(settings, result["statistics"]):
        check(stats["engine"] == ("metal" if k is None else "single" if k == 1 else "pool")
              and stats["workers"] == (k or 4), stats)
        spread(stats["latency_ns"], times[k])
        spread(stats["pairs_per_second"], (n * 1e9 / ns for ns in times[k]))
        if k is None:
            continue
        paired = [a / b for a, b in zip(times[k], times[None])]
        ratios[k] = median(paired)
        spread(stats["ratio"], paired)
        outcome = "inconclusive"
        if misses < n:
            if sum(r > 1.05 for r in paired) >= 8:
                outcome = "metal"
            elif sum(r < 1 / 1.05 for r in paired) >= 8:
                outcome = "cpu"
        check(stats["outcome"] == outcome and stats["cpu_over_metal"] == paired, stats)
        outcomes[k] = outcome
    return dict(checksum=checksum, selected=selected, ns=medians, outcomes=outcomes, ratios=ratios,
                misses=misses, recovery=median(recovery), trials=10 * len(settings),
                pps={k: median(n * 1e9 / ns for ns in vals) for k, vals in times.items()})


def verify(records):
    run = next(records)
    plan = run["plan"]
    canonical = json.dumps(plan, sort_keys=True, separators=(",", ":")) + "\n"
    check(hashlib.sha256(canonical.encode()).hexdigest() == PLAN, "wrong WK15 plan")
    check(run["schema"] == "wavekernel-crossover-v1" and run["backend"] == "Metal"
          and run["build"]["profile"] == "release" and run["parity_verified"]
          and not run["mock"] and not run["profiling"] and run["encoding"] == "two_bit"
          and run["timing"] == "paired_host_end_to_end" and run["trials"] == 10
          and run["engine_workers"] == dict(single=1, pool=POOLS, metal_recovery=4)
          and run["lanes"] == 64 and run["pairs_per_workgroup"] == 1
          and run["score_limit"] == 288, "ineligible run")
    print(run["adapter"], run["os"], "cold ns", run["cold_ns"], file=sys.stderr)
    references = iter(controls())
    screen, fixed = [], []
    for spec in plan["cells"]:
        cell = spec["workload"]
        if spec["skip"]:
            check(next(records) == dict(type="unavailable", workload=cell, reason=spec["skip"]), cell)
        elif cell["layout"] == "control":
            seed = plan["control_seed"] if cell["workload"]["length"] else None
            fixed.append((cell, measure(records, cell, "control", seed, control=next(references)), None))
        else:
            screen.append((cell, measure(records, cell, "development", plan["development_seed"])))
    rows = []
    for cell, dev in screen:
        fresh = measure(records, cell, "confirmation", plan["confirmation_seed"], dev["selected"])
        check(fresh["checksum"] != dev["checksum"], "reused development input")
        rows.append((cell, dev, fresh))
    check(next(records, None) is None, "trailing records")
    return rows + fixed


def report(rows):
    groups = defaultdict(list)
    historical = defaultdict(list)
    totals = Counter()
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    writer.writerow(["workload", "pairs", "pool", "dev_pool_over_metal", "dev_misses",
                     "phase", "single_us", "four_us", "pool_us", "metal_us", "pool_per_s",
                     "metal_per_s", "pool_over_metal", "four_over_metal", "misses", "recovery_us",
                     "fastest_cpu_workers", "decision", "winning_cpu_workers"])
    for cell, dev, fresh in rows:
        label = cell["layout"]
        if label == "grouped":
            label = f'{cell["length"]}bp_{cell["edit_bps"]}bps'
        if not fresh:
            rate = cell["workload"]["edit_percent"]
            label = f"wk08_1000bp_{rate}pct" if rate else "wk08_maize"
        last = fresh or dev
        pool = dev["selected"]
        cpu = [k for k, v in last["outcomes"].items() if v == dev["outcomes"][k] == "cpu"]
        metal = all(v == "metal" for run in (dev, last) for v in run["outcomes"].values())
        decision = "metal" if metal else "cpu" if cpu else "inconclusive"
        n = cell["pairs"]
        if fresh:
            totals[decision] += 1
            groups[label].append((n, decision))
            if dev["outcomes"][4] == fresh["outcomes"][4] == "metal":
                historical[label].append(n)
        ns = last["ns"]
        writer.writerow([label, n, pool, round(dev["ratios"][pool], 4), dev["misses"],
                         "confirmation" if fresh else "control",
                         *(round(ns[k] / 1000, 3) for k in (1, 4, pool, None)),
                         round(last["pps"][pool]), round(last["pps"][None]),
                         round(last["ratios"][pool], 4), round(last["ratios"][4], 4),
                         last["misses"], round(last["recovery"] / 1000, 3),
                         min(last["outcomes"], key=ns.get), decision,
                         min(cpu, key=ns.get) if cpu else "-"])
    print("paired trial records:", sum(r["trials"] for _, a, b in rows for r in (a, b) if r),
          "confirmed:", dict(totals), file=sys.stderr)
    for label, cells in sorted(groups.items()):
        wins = [n for n, decision in cells if decision == "metal"]
        if wins:
            print(label, "smallest tested Metal win:", min(wins), file=sys.stderr)
    for label, sizes in sorted(historical.items()):
        print(label, "smallest tested Metal win vs four workers:", min(sizes), file=sys.stderr)


if __name__ == "__main__":
    path = Path(sys.argv[1])
    with (gzip.open if path.suffix == ".gz" else open)(path, "rt") as stream:
        report(verify(map(json.loads, stream)))
