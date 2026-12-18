"""M5 P3: capture or replay two unrested development processes. No Metal decision."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
from statistics import median
import subprocess
import time

from wk29_overlap import call_metrics, canonical
from wk29_series import patch, power, revision, save, sha
from wk_controls import check, load
from wk_excess import peak_rss
from wk_gap_range import distribution, order, paired, verdict
from wk_overlap import ownership, workloads
from wk_prescreen import metadata


NAMES = ("mixed", "2kb_1pct", "2kb_5pct", "2kb_13pct")
SPLITS = {"concurrent": "sequential", "length_concurrent": "length_bypass",
          "excess_concurrent": "excess_bypass", "crossover_concurrent": "crossover_bypass"}
CPU = ("pool", "excess_pool", "crossover_pool")
METHODS = ["pool", "metal", "sequential", "concurrent", "length_bypass", "length_concurrent",
           "excess_pool", "excess_bypass", "excess_concurrent",
           "crossover_pool", "crossover_bypass", "crossover_concurrent"]
ROUNDS = ("a", "b")


def panels():
    archived = {name: w for name, w, _ in workloads()}
    return {name: archived[name] for name in NAMES}


def routes(name, costs):
    lengths = metadata("development")[1]["mixed"] if name == "mixed" else []
    direct = {i for i, (a, b) in enumerate(lengths) if abs(a-b) >= 288}
    targets = {prefix: sum(low <= abs(a-b) <= 10000 and max(a, b) <= 14000 for a, b in lengths)
               for prefix, low in (("excess", 6001), ("crossover", 2000))}
    if name == "mixed":
        check((len(costs), len(direct), targets["excess"], targets["crossover"]) == (2048, 118, 35, 53)
              and ownership("length_bypass", costs, len(direct)) == (118, 1930, 22),
              "changed mixed development split")
    result = {}
    for method in METHODS:
        prefix, _, suffix = method.partition("_")
        route = method
        if prefix in targets:
            route = "pool" if suffix == "pool" else "length_" + suffix
        counts = ownership(route, costs, len(direct))
        start = counts[0] if route in ("sequential", "concurrent") else 0
        misses = [i for i in range(start, len(costs)) if costs[i] > 288
                  and (not route.startswith("length_") or i not in direct)] if counts[1] else []
        check(len(misses) == counts[2], "unexpected raw miss count")
        result[method] = route, counts, misses, targets.get(prefix)
    return result


def cell(rows, name, panel):
    check(canonical(next(rows)) == canonical(panel), "changed input, checksum or ordered WFA2 costs")
    costs = panel["optimal_costs"]
    expected = routes(name, costs)
    times = {m: [] for m in METHODS}
    metrics = {m: [] for m in METHODS}
    for trial in range(10):
        for pos, m in enumerate(order(trial, METHODS)):
            t = next(rows)
            route, counts, raw, attempts = expected[m]
            check(t["type"] == "trial" and t["verified"] is True and len(t["calls"]) == 1
                  and t["checksum"] == panel["checksum"] and not t.get("error")
                  and type(t["trial"]) is type(t["position"]) is type(t["elapsed_ns"]) is int
                  and (t["trial"], t["position"], t["method"]) == (trial, pos, m)
                  and t["raw_miss_ids"] == raw and all(type(i) is int for i in t["raw_miss_ids"]),
                  "wrong trial, order, parity or raw misses")
            call = t["calls"][0].copy()
            if attempts is not None:
                check(canonical(call.pop("excess_attempts", None))
                      == canonical(dict(excess=attempts, restarts=0)), "wrong excess attempts")
            times[m].append(t["elapsed_ns"])
            metrics[m].append(call_metrics(call, route, counts, t["elapsed_ns"]))
    arms = {}
    for m, ts in times.items():
        _, (direct, submitted, recovered), _, attempts = expected[m]
        phases = {k+"_ms": median(p[k] for p in metrics[m])/1e6 for k in metrics[m][0]}
        arms[m] = dict(**distribution(ts), pairs_s=median(len(costs)*1e9/t for t in ts),
                       direct=direct, submitted=submitted, completed=submitted-recovered,
                       recovered=recovered, excess=attempts or 0, phases=phases)
    for conc, seq in SPLITS.items():
        a = arms[conc]
        ideal = [t-min(p["cpu"], p["dispatch"]) for t, p in zip(times[seq], metrics[seq])]
        a["ideal_sequential_overlap"] = dict(**distribution(ideal), **paired(times[seq], ideal))
        a["eligible"] = bool(a["direct"] and a["completed"])
        a["vs"] = {c: paired(times[c], times[conc]) for c in (seq, *CPU, "metal")}
    return arms


def audit(rows, inputs):
    check(len(rows) == 3 + len(inputs)*(1+10*len(METHODS)), "missing or extra records")
    h, before, *body, after = rows
    fixed = dict(type="run", schema="wavekernel-adaptive-v1", mode="excess_overlap",
                 source="maize_gaps_development_mixed_and_synthetic", mock=False, rested=False,
                 parity_verified=True, methods=METHODS, plan=[w["work"] for w in inputs.values()],
                 workers=10, engine_workers=dict(single=1, pool=10, metal_recovery=10, split_shared_pool=10),
                 warmups=2, trials=10, limits=[288], timing="paired_host_end_to_end",
                 max_pairs=8192, max_bases=40*2**20, lanes=64, pairs_per_workgroup=1, encoding="two_bit",
                 backend="Metal", chip="Apple M5", adapter="Apple M5", workgroup_storage_bytes={"288": 16256})
    check(canonical({k: h.get(k) for k in fixed}) == canonical(fixed)
          and h["host_label"] and h["os"] and h["memory_bytes"] > 0 and h["session"] > 0
          and re.fullmatch("[0-9a-f]{40}", h["revision"]) and re.fullmatch("[0-9a-f]{64}", h["binary_sha256"])
          and h["build"]["profile"] == "release" and all(h["build"][k] for k in ("wfa2", "gpu", "maize"))
          and h["device_limits"]["max_compute_workgroup_storage_size"] >= 16256
          and set(h["cold_ns"]) == {"single", "pool", "recovery", "metal_288"}
          and all(t > 0 for t in h["cold_ns"].values()), "invalid M5 development configuration")
    for obs, point in ((before, "before"), (after, "after")):
        check(obs["type"] == "telemetry" and obs["condition"] == "ordinary" and obs["point"] == point
              and obs["power_source"] and obs["power_settings"], "missing telemetry")
    it = iter(body)
    return {name: cell(it, name, panel) for name, panel in inputs.items()}


def capture(out, exe):
    out.mkdir(parents=True, exist_ok=False)
    binary = out/"wavekernel"
    shutil.copy2(exe, binary)
    source = patch()
    (out/"source.patch").write_bytes(source)
    plan = dict(revision=revision(), binary_sha256=sha(binary), patch_sha256=sha(out/"source.patch"),
                power=power(), inputs={k: w["checksum"] for k, w in panels().items()})
    save(out/"plan.json", plan)
    for name in ROUNDS:
        check(revision() == plan["revision"] and patch() == source and sha(binary) == plan["binary_sha256"]
              and power() == plan["power"], "changed build or power")
        raw, log = out/f"{name}.jsonl", out/f"{name}.log"
        start = time.time_ns()
        with raw.open("xb") as f, log.open("xb") as err:
            subprocess.run(["/usr/bin/time", "-l", str(binary.resolve()), "bench", "--excess-overlap",
                            "--parity-verified"], stdout=f, stderr=err, check=True,
                           env=dict(os.environ, WK_BENCH_HOST="m5-local", WK_RESTED="0"))
        save(out/f"{name}.json", dict(name=name, start_ns=start, end_ns=time.time_ns(),
                                     plan=sha(out/"plan.json"), raw=sha(raw), log=sha(log)))
        check(0 < peak_rss(raw) <= 2**30 and power() == plan["power"], "RSS or power changed")
        print(f"Saved {raw}", flush=True)


def replay(out):
    inputs = panels()
    plan = json.loads((out/"plan.json").read_text())
    check(plan["binary_sha256"] == sha(out/"wavekernel") and plan["patch_sha256"] == sha(out/"source.patch")
          and plan["inputs"] == {k: w["checksum"] for k, w in inputs.items()}, "changed release or inputs")
    rounds, prior, config = {}, 0, None
    for name in ROUNDS:
        raw = out/f"{name}.jsonl"
        receipt = json.loads((out/f"{name}.json").read_text())
        check(receipt["name"] == name and receipt["plan"] == sha(out/"plan.json")
              and receipt["raw"] == sha(raw) and receipt["log"] == sha(out/f"{name}.log"), "changed launch")
        rows, rss = load(raw), peak_rss(raw)
        cells = audit(rows, inputs)
        h = rows[0]
        settings = {k: v for k, v in h.items() if k not in ("session", "cold_ns")}
        if config is None:
            config = settings
        check(config == settings and all(h[k] == plan[k] for k in ("revision", "binary_sha256"))
              and prior < receipt["start_ns"] <= h["session"] < receipt["end_ns"] and 0 < rss <= 2**30
              and all(obs[k] == plan["power"][k] for obs in (rows[1], rows[-1])
                      for k in ("power_source", "power_settings")), "invalid launch, build, RSS or power")
        prior = receipt["end_ns"]
        rounds[name] = dict(session=h["session"], peak_rss_bytes=rss, cold_ns=h["cold_ns"], cells=cells)
    comparisons = {}
    for work in inputs:
        comparisons[work] = {}
        for conc, seq in SPLITS.items():
            arms = [r["cells"][work][conc] for r in rounds.values()]
            comparisons[work][conc] = {
                control: verdict([a["vs"][control] for a in arms]) if all(a["eligible"] for a in arms)
                else "untested" for control in (seq, *CPU, "metal")}
    return dict(plan=plan, config=config, rounds=rounds, development_only=comparisons,
                parity_errors=0, metal_confirmation="untested")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--capture", type=Path, metavar="RELEASE_EXE")
    args = parser.parse_args()
    if args.capture:
        capture(args.out, args.capture)
        save(args.out/"report.json", replay(args.out))
    else:
        print(json.dumps(replay(args.out), indent=2, allow_nan=False))
