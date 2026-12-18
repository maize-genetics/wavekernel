"""Headless audit and reduction of one P1 development pilot (never a speed gate)."""
import argparse
import csv
import hashlib
import json
import math
import re
from collections import defaultdict
from pathlib import Path
from statistics import median

from wk_controls import check, compare, load
from wk_prescreen import metadata


# Ordered inline costs in the length-matched development archive, JSON integer list.
ORACLE = "34275ae1486527cc38e5d299a3e0261e1aa1049dffab5199d33d272b7137a8cd"
BINS = [(288, 999), (1000, 3999), (4000, 6000), (6001, 10000)]
COUNTS = {"long": 35, "isolated": 118, "mixed": 2048}


def plan(diagnostic, excess=False):
    field = "excess" if excess else "descending"
    workloads = COUNTS if excess else ("isolated", "mixed")
    for work in workloads:
        arms = [{"bypass": b, field: d, "traced": t}
                for b in (False, True) if not diagnostic or b == (work == "mixed")
                if not (excess and b and work != "mixed")
                for d in (False, True) for t in (False, True) if diagnostic or not t]
        for workers in (4, 10):
            for trial in range(10):
                k = (trial // 2) % len(arms)
                order = arms[k:] + arms[:k]
                if trial % 2:
                    order.reverse()
                for position, arm in enumerate(order):
                    yield work, workers, trial, position, arm


def timeline(row, sizes, costs, direct):
    tasks, p = row["tasks"], row["workers"]
    check(sorted(t["id"] for t in tasks) == direct, "missing or repeated task")
    busy, finish = [0] * p, [0] * p
    index = {i: i if row["work"] == "mixed" else j for j, i in enumerate(direct)}
    durations = {}
    cpu = row["call"]["cpu_ns"]
    for t in tasks:
        i, w = t["id"], t["worker"]
        q, c = sizes[i]
        a, b = t["start_ns"], t["finish_ns"]
        check(t["input_index"] == index[i] and t["cost"] == costs[i]
              and t["outcome"] == "complete" and t["difference"] == abs(q-c)
              and (t["query_len"], t["candidate_len"]) == (q, c), "wrong traced input or cost")
        check(type(w) is int and 0 <= w < p and type(a) is type(b) is int
              and finish[w] <= a < b <= row["call"]["elapsed_ns"],
              "invalid or overlapping worker interval")
        busy[w] += b-a
        finish[w] = b
        durations[i] = b-a
    check(max(finish) - min(t["start_ns"] for t in tasks) <= cpu, "trace exceeds CPU phase")
    total, longest = sum(busy), max(durations.values())
    ref = max(total / p, longest)
    return durations, list(zip(busy, finish)), dict(
        cpu_ms=cpu/1e6, work_ms=total/1e6, longest_ms=longest/1e6,
        reference_ms=ref/1e6, gap_ms=(cpu-ref)/1e6, busy_pct=100*total/(cpu*p),
        finish_spread_ms=(max(finish)-min(finish))/1e6,
        tail_idle_pct=100*sum(max(finish)-f for f in finish)/(p*cpu))


def audit(run, diagnostic, excess=False):
    schedule = list(plan(diagnostic, excess))
    check(len(run) == len(schedule) + 4, "missing or extra trials")
    h, before, panel, *rows, after = run
    mode = "excess" if excess else "work_order"
    check(h["type"] == "run" and h["schema"] == f"wavekernel-{mode.replace('_', '-')}-v1"
          and h["mode"] == mode and h["diagnostic"] is diagnostic
          and h["parity_verified"] is True and h["mock"] is False
          and h["source"] == "maize_gaps_development_mixed" and h["workers"] == [4, 10]
          and h["engine_workers"] == dict(single=1, pool=[4, 10], length_bypass=[4, 10])
          and h["limits"] == [288] and h["encoding"] == "two_bit" and h["lanes"] == 64
          and h["pairs_per_workgroup"] == 1 and h["adapter"] == h["chip"] == "Apple M5"
          and h["backend"] == "Metal" and h["trials"] == 10 and h["warmups"] == 2
          and h["build"]["profile"] == "release" and h["build"]["gpu"] and h["build"]["wfa2"]
          and h["timing"] == "paired_host_end_to_end" and h["revision"] and h["host_label"]
          and h["max_pairs"] == 8192 and h["max_bases"] == 40*1024*1024
          and h["session"] > 0 and h["memory_bytes"] > 0 and h["os"]
          and h["versions"]["biodiff-wfa2-sys"] == "2.3.5"
          and re.fullmatch("[0-9a-f]{64}", h["binary_sha256"]), "invalid configuration")
    for obs, point in [(before, "before"), (after, "after")]:
        check(obs["type"] == "telemetry" and obs["point"] == point and obs["power_source"]
              and obs["power_settings"], "missing telemetry")
    info, lengths = metadata("development")
    sizes, costs = lengths["mixed"], panel["optimal_costs"]
    direct = [i for i, (q, c) in enumerate(sizes) if abs(q-c) >= 288]
    target = [i for i, (q, c) in enumerate(sizes)
              if 6001 <= abs(q-c) <= 10000 and max(q, c) <= 14000]
    if excess:
        check(panel.get("target") == target and len(target) == 35, "wrong excess subset")
    misses = [i for i, c in enumerate(costs) if c > 288 and i not in direct]
    check(panel["type"] == "workload" and panel["checksum"] == info["mixed"]["sha256"]
          and hashlib.sha256(json.dumps(costs).encode()).hexdigest() == ORACLE
          and panel["direct"] == direct and len(direct) == 118 and len(misses) == 22,
          "changed mixed panel, order or oracle")
    groups = defaultdict(list)
    for r, expected in zip(rows, schedule):
        work, p, _, _, arm = expected
        check(r["type"] == "trial" and r["verified"] is True and r["checksum"] == panel["checksum"]
              and (r["work"], r["workers"], r["trial"], r["position"], r["arm"]) == expected
              and ("tasks" in r) == arm["traced"], "wrong trial, order, input or parity")
        c = r["call"]
        gpu = arm["bypass"] and work == "mixed"
        n = COUNTS[work]
        check(c["cpu_assigned"] == (118 if gpu else n) and c["gpu_assigned"] == (1930 if gpu else 0)
              and c["recovered"] == (22 if gpu else 0) and r["raw_miss_ids"] == (misses if gpu else [])
              and c.get("gpu_completed", 0) == (1908 if gpu else 0) and len(c["stages"]) == int(gpu)
              and (c["recovery_ns"] > 0 if gpu else c["recovery_ns"] == 0),
              "unsupported GPU or recovery counts")
        dispatch = 0
        if gpu:
            s, = c["stages"]
            dispatch = s["dispatch_ns"]
            check((s["limit"], s["submitted"], s["misses"]) == (288, 1930, 22)
                  and dispatch > 0, "wrong Metal stage")
        phases = [c[f"{name}_ns"] for name in ("grouping", "copy", "cpu", "restore", "recovery")]
        check(all(type(x) is int and x >= 0 for x in phases) and c["cpu_ns"] > 0
              and sum(phases)+dispatch <= c["elapsed_ns"] <= r["elapsed_ns"]
              and c["overlap_ns"] == c["drain_ns"] == c["retry_ns"] == 0, "invalid timing")
        key = (work, p, arm["bypass"], arm["excess" if excess else "descending"], arm["traced"])
        ids = target if work == "long" else direct
        trace = timeline(r, sizes, costs, ids) if arm["traced"] else None
        groups[key].append((r["elapsed_ns"], trace))
    return groups, sizes, costs


def distribution(values):
    xs = sorted(values)
    return dict(median_ms=median(xs)/1e6, p95_ms=xs[math.ceil(.95*len(xs))-1]/1e6,
                max_ms=xs[-1]/1e6)


def report(plain, traced, rss, excess=False):
    groups, sizes, costs = audit(plain, False, excess)
    diagnostics, _, _ = audit(traced, True, excess)

    def config(h):
        return {k: v for k, v in h.items() if k not in ("diagnostic", "session", "cold_ns")}

    def label(candidate):
        if excess:
            return dict(scorer="excess" if candidate else "wfa2")
        return dict(order="descending" if candidate else "input")

    check(config(plain[0]) == config(traced[0]) and plain[0]["session"] != traced[0]["session"],
          "different builds or duplicate launches")
    tables = defaultdict(list)
    for (work, p, bypass, candidate, _), samples in groups.items():
        times = [t for t, _ in samples]
        control = [t for t, _ in groups[work, p, bypass, not candidate, False]]
        paired = compare(control, times)
        n = COUNTS[work]
        submitted = 1930 if n == 2048 and bypass else 0
        if excess and bypass:
            pool = [t for t, _ in groups[work, p, False, candidate, False]]
            routes = compare(pool, times)
            tables["routes"].append(dict(work=work, workers=p, **label(candidate),
                                         pool_over_bypass=routes["ratio"]["median"],
                                         bypass_wins=routes["wins"], pool_wins=routes["losses"]))
        tables["timing"].append(dict(
            work=work, workers=p, method="bypass" if bypass else "pool",
            **label(candidate), **distribution(times),
            pairs_s=median(n*1e9/t for t in times), launch_rss_bytes=rss[0],
            parity_errors=0, bypassed=118 if bypass else 0, submitted=submitted,
            completed=1908 if submitted else 0, recovered=22 if submitted else 0,
            other_over_this=paired["ratio"]["median"], wins=paired["wins"], losses=paired["losses"]))
    for (work, p, bypass, candidate, traced_arm), samples in diagnostics.items():
        if not traced_arm:
            continue
        key = dict(work=work, workers=p, **label(candidate))
        baseline = diagnostics[work, p, bypass, candidate, False]
        overhead = median(t / b for (t, _), (b, _) in zip(samples, baseline))
        pairs = defaultdict(list)
        trials = []
        for trial, (_, (durations, workers, metrics)) in enumerate(samples):
            for i, duration in durations.items():
                pairs[i].append(duration)
            trials.append(metrics)
            for w, (busy, end) in enumerate(workers):
                tables["workers"].append(dict(**key, trial=trial, worker=w, busy_ms=busy/1e6,
                                              finish_ms=end/1e6, **metrics))
        total = sum(map(sum, pairs.values()))
        if excess:
            for i in plain[2]["target"]:
                q, c = sizes[i]
                tables["target"].append(dict(**key, id=i, difference=abs(q-c), cost=costs[i],
                                             excess=costs[i]-abs(q-c), **distribution(pairs[i])))
        slow = sorted(pairs, key=lambda i: (-median(pairs[i]), i))[:10]
        tables["phases"].append(dict(**key, **{k: median(t[k] for t in trials) for k in trials[0]},
                                     top10_pct=100*sum(sum(pairs[i]) for i in slow)/total,
                                     trace_delta_pct=100*(overhead-1), launch_rss_bytes=rss[1]))
        for i in slow:
            tables["slow"].append(dict(**key, id=i, difference=abs(sizes[i][0]-sizes[i][1]),
                                       cost=costs[i], **distribution(pairs[i])))
        for lo, hi in BINS:
            xs = [t for i in pairs if lo <= abs(sizes[i][0]-sizes[i][1]) <= hi for t in pairs[i]]
            if not xs:
                continue
            tables["bins"].append(dict(**key, bp=f"{lo}-{hi}", pairs=len(xs)//10,
                                       **distribution(xs), work_pct=100*sum(xs)/total))
    return tables


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("prefix", help="run prefix before .jsonl and -trace.jsonl")
    parser.add_argument("--excess", action="store_true", help="require P1C scorer arms and target panel")
    parser.add_argument("--out", required=True, type=Path, help="new report directory")
    args = parser.parse_args()
    paths = [Path(args.prefix+s) for s in (".jsonl", "-trace.jsonl", ".log", "-trace.log", ".patch")]
    rss = []
    check(paths[4].is_file(), "missing source patch")
    for path in paths[2:4]:
        match = re.search(r"(\d+) +maximum resident set size", path.read_text())
        check(match and 0 < int(match[1]) <= 2**30, "missing RSS or launch over budget")
        rss.append(int(match[1]))
    tables = report(load(paths[0]), load(paths[1]), rss, args.excess)
    args.out.mkdir()
    for name, rows in tables.items():
        with (args.out / f"{name}.tsv").open("x") as f:
            writer = csv.DictWriter(f, fieldnames=rows[0], delimiter="\t", lineterminator="\n")
            writer.writeheader()
            writer.writerows(rows)
    with (args.out / "SHA256SUMS").open("x") as f:
        for path in paths:
            print(hashlib.sha256(path.read_bytes()).hexdigest(), path, sep="  ", file=f)
    print("Verified one development pilot; stability and independent confirmation untested.")


if __name__ == "__main__":
    main()
