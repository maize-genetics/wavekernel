"""Replay one P2 development launch. No stability or adoption decisions."""
import argparse
import csv
import hashlib
import re
from pathlib import Path
from statistics import median

from wk_adaptive import pilot
from wk_controls import EVIDENCE, check, compare, load
from wk_prescreen import metadata


CONTROLS = ["single", "pool", "metal"]
SPLITS = {"static": ("sequential", "concurrent"),
          "length": ("length_bypass", "length_concurrent")}
METHODS = CONTROLS + [m for pair in SPLITS.values() for m in pair]
NAMES = ["singleton", "small", "2kb_1pct", "2kb_5pct", "2kb_13pct", "synthetic_mixed",
         "fallback_heavy", "repeats", "wk24_150", "wk24_1000", "synthetic_gaps", "mixed"]


def workloads():
    # The ten original WK28 cells have no differences >= 288.
    cells = [r for r in pilot("hybrid") if r["type"] == "workload"]
    costs = cells[3]["optimal_costs"].copy()
    costs[::16] = [449] * 512
    cells.append(dict(type="workload", work="synthetic_gaps", optimal_costs=costs,
                      checksum="5dd9514a8f89a538c1e18ea3986841a89937c17c3cfd816e555b7f0d92609849"))
    path = EVIDENCE / "length-matched-dev.jsonl.gz"
    check(hashlib.sha256(path.read_bytes()).hexdigest() ==
          "dffb61c8056b96f7daf74bb725294b246b080b4aaf0fcaab3e5fa1f97506217c", "changed oracle")
    mixed, = [r for r in load(path) if r.get("work") == {"gaps": {"cell": "mixed", "evaluation": False}}
              and r["type"] == "workload"]
    info, lengths = metadata("development")
    check(mixed["checksum"] == info["mixed"]["sha256"], "changed mixed input")
    cells.append(mixed)
    bypass = [0]*10 + [512, sum(abs(q-c) >= 288 for q, c in lengths["mixed"])]
    return list(zip(NAMES, cells, bypass))


def ownership(method, costs, bypass):
    n = len(costs)
    if method in ("single", "pool"):
        return n, 0, 0
    if method in SPLITS["static"]:
        mid = (n+1)//2
        return mid, n-mid, sum(c > 288 for c in costs[mid:])
    direct = 0 if method == "metal" else bypass
    return direct, n-direct, sum(c > 288 for c in costs)-direct


def phases(c, method, expected, elapsed):
    direct, submitted, recovered = expected
    check((c["cpu_assigned"], c["gpu_assigned"], c["recovered"]) == expected
          and c.get("gpu_completed", submitted-recovered) == submitted-recovered
          and len(c["stages"]) == int(submitted > 0), "invalid GPU ownership or recovery")
    gpu = 0
    if submitted:
        s, = c["stages"]
        gpu = s["dispatch_ns"]
        check((s["limit"], s["submitted"], s["misses"]) == (288, submitted, recovered)
              and gpu > 0, "wrong dispatch")
    wall = c["elapsed_ns"]
    check(0 < wall <= elapsed and c["retry_ns"] == 0
          and (c["recovery_ns"] > 0) == bool(recovered)
          and all(type(v) is int and 0 <= v <= wall for k, v in c.items() if k.endswith("_ns")),
          "invalid timing")
    concurrent = method in ("concurrent", "length_concurrent") and direct and submitted

    def interval(key, active):
        span = c["intervals"][key]
        if not active:
            check(span is None, "unexpected owner or thread")
            return 0, 0
        check(span and len(span) == 2 and all(type(x) is int for x in span)
              and 0 <= span[0] < span[1] <= wall, "invalid host interval")
        return span

    a, b = interval("cpu", direct)
    x, y = interval("dispatch", submitted)
    start, end = interval("scope", concurrent)
    overlap = max(0, min(b, y)-max(a, x))
    drain = abs(b-y) if direct and submitted else 0
    check(b-a == c["cpu_ns"] and y-x == gpu and overlap == c["overlap_ns"]
          and drain == c["drain_ns"], "inconsistent intervals")
    union = b-a + gpu - overlap
    if concurrent:
        check(start <= min(a, x) and max(b, y) <= end, "owners outside thread scope")
    elif direct and submitted:
        check(b <= x, "nonsequential control")
    overhead = end-start-union if concurrent else 0
    check(union + overhead + sum(c[k+"_ns"] for k in ("grouping", "copy", "recovery", "restore"))
          <= wall, "phases exceed wall time")
    return dict(cpu=b-a, dispatch=gpu, overlap=overlap, drain=drain, exposed_thread=overhead,
                recovery=c["recovery_ns"], restore=c["restore_ns"])


def report(run, rss):
    cells = workloads()
    check(len(run) == 3 + len(cells)*(1+10*len(METHODS)), "missing or extra records")
    h, before, *body, after = run
    check(h["type"] == "run" and h["schema"] == "wavekernel-adaptive-v1" and h["mode"] == "overlap"
          and h["source"] == "maize_gaps_and_wk24_development_and_synthetic"
          and h["plan"] == [w["work"] for _, w, _ in cells] and h["methods"] == METHODS
          and h["parity_verified"] is True and h["mock"] is False and h["workers"] == 10
          and h["engine_workers"] == dict(single=1, pool=10, metal_recovery=10, split_shared_pool=10)
          and h["trials"] == 10 and h["warmups"] == 2 and h["timing"] == "paired_host_end_to_end"
          and h["limits"] == [288] and h["encoding"] == "two_bit" and h["lanes"] == 64
          and h["pairs_per_workgroup"] == 1 and h["max_pairs"] == 8192 and h["max_bases"] == 40*2**20
          and h["build"]["profile"] == "release" and h["build"]["gpu"] and h["build"]["wfa2"]
          and h["adapter"] == h["chip"] == "Apple M5" and h["backend"] == "Metal"
          and h["revision"] and h["host_label"] and h["memory_bytes"] > 0 and h["os"]
          and h["session"] > 0 and re.fullmatch("[0-9a-f]{64}", h["binary_sha256"])
          and 0 < rss <= 2**30, "invalid configuration or RSS")
    for obs, point in [(before, "before"), (after, "after")]:
        check(obs["type"] == "telemetry" and obs["point"] == point and obs["power_source"]
              and obs["power_settings"], "missing telemetry")
    rows = iter(body)
    timing, splits = [], []
    for name, w, bypass in cells:
        check(next(rows) == w, "changed input, checksum or ordered costs")
        costs = w["optimal_costs"]
        counts = {m: ownership(m, costs, bypass) for m in METHODS}
        times = {m: [] for m in METHODS}
        metrics = {m: [] for m in METHODS}
        for trial in range(10):
            i = trial//2
            order = METHODS[i:] + METHODS[:i]
            if trial % 2:
                order.reverse()
            for pos, m in enumerate(order):
                r = next(rows)
                check(r["type"] == "trial" and r["checksum"] == w["checksum"] and r["verified"] is True
                      and (r["trial"], r["position"], r["method"]) == (trial, pos, m)
                      and len(r["calls"]) == 1, "wrong trial, order, input or parity")
                times[m].append(r["elapsed_ns"])
                metrics[m].append(phases(r["calls"][0], m, counts[m], r["elapsed_ns"]))
        for m, ts in times.items():
            direct, submitted, recovered = counts[m]
            timing.append(dict(work=name, method=m, workers=1 if m == "single" else 10,
                               median_ms=median(ts)/1e6, p95_ms=max(ts)/1e6,
                               pairs_s=median(len(costs)*1e9/t for t in ts), launch_rss_bytes=rss,
                               parity_errors=0, direct=direct, submitted=submitted,
                               completed=submitted-recovered, recovered=recovered,
                               **{k+"_ms": median(p[k] for p in metrics[m])/1e6 for k in metrics[m][0]},
                               **{"wins_vs_"+k: compare(times[k], ts)["wins"] for k in CONTROLS}))
        for split, (seq, conc) in SPLITS.items():
            a, b = times[seq], times[conc]
            saved = [min(p["cpu"], p["dispatch"]) for p in metrics[seq]]
            predicted = compare(a, [t-s for t, s in zip(a, saved)])
            actual = compare(a, b)
            direct, submitted, recovered = counts[conc]
            splits.append(dict(work=name, split=split, two_owners=bool(direct and submitted),
                               completed=submitted-recovered, sequential_ms=median(a)/1e6,
                               concurrent_ms=median(b)/1e6, predicted_saved_ms=median(saved)/1e6,
                               measured_saved_ms=median(x-y for x, y in zip(a, b))/1e6,
                               predicted_ratio=predicted["ratio"]["median"], predicted_wins=predicted["wins"],
                               measured_ratio=actual["ratio"]["median"], wins=actual["wins"],
                               losses=actual["losses"], **{"wins_vs_"+k: compare(times[k], b)["wins"]
                                                          for k in CONTROLS}))
    return {"timing": timing, "splits": splits}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("prefix", help="common prefix of .jsonl, .log and .patch")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    paths = [Path(args.prefix+s) for s in (".jsonl", ".log", ".patch")]
    match = re.search(r"(\d+) +maximum resident set size", paths[1].read_text())
    check(match and paths[2].is_file(), "missing RSS or patch")
    tables = report(load(paths[0]), int(match[1]))
    args.out.mkdir()
    for name, rows in tables.items():
        with (args.out / f"{name}.tsv").open("x") as f:
            writer = csv.DictWriter(f, fieldnames=rows[0], delimiter="\t", lineterminator="\n")
            writer.writeheader()
            writer.writerows(rows)
    with (args.out / "SHA256SUMS").open("x") as f:
        for path in paths:
            print(hashlib.sha256(path.read_bytes()).hexdigest(), path, sep="  ", file=f)
    print("Verified one development pilot. Independent confirmation untested.")
