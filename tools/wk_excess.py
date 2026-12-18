"""Replay WK29 P1C mixed chr5–6 regression. Never authorizes independent confirmation."""
import argparse
import gzip
import hashlib
import json
import re
from pathlib import Path

import wk_adaptive as adaptive
import wk_controls as controls
from wk_controls import check, load
from wk_prescreen import metadata


MODE = "excess_evaluation"
WORK = {"gaps": {"evaluation": True, "cell": "mixed"}}
METHODS = ["single"] + [m + suffix for suffix in ("4", "") for m in
                        ("pool", "metal", "length_bypass", "excess_pool", "excess_bypass")]
WORKERS = {m: 1 if m == "single" else 4 if m.endswith("4") else 10 for m in METHODS}
WFA2 = ["single", "pool4", "pool"]
REQUIRED = {f"excess_pool{s}": WFA2 for s in ("4", "")}
for suffix in ("4", ""):
    REQUIRED["excess_bypass"+suffix] = WFA2 + [
        "excess_pool4", "excess_pool", "metal"+suffix, "length_bypass"+suffix]

# SHA-256 of json.dumps(optimal_costs) from prescreen/eval-a.jsonl.gz, mixed.
ORACLE = "079046c418d6330653ac2fcdcdeff53c05ebf2d8861d115af7b972e0c8eddcba"


def audit(run):
    check(len(run) == 4 + 10*len(METHODS), "incomplete or extra records")
    h, before, panel, *trials, after = run
    check(h["type"] == "run" and h["schema"] == "wavekernel-adaptive-v1"
          and h["mode"] == MODE and h["source"] == "maize_gaps_evaluation"
          and h["mock"] is False and h["parity_verified"] is True
          and h["plan"] == [WORK] and h["methods"] == METHODS and h["workers"] == [4, 10]
          and h["engine_workers"] == WORKERS and h["max_pairs"] == 8192
          and h["max_bases"] == 40*1024*1024 and h["trials"] == 10 and h["warmups"] == 2
          and h["timing"] == "paired_host_end_to_end" and not h.get("diagnostic")
          and h["backend"] == "Metal" and h["chip"] == h["adapter"] == "Apple M5"
          and h["encoding"] == "two_bit" and h["lanes"] == 64 and h["pairs_per_workgroup"] == 1
          and h["limits"] == [288] and h["workgroup_storage_bytes"] == {"288": 16256}
          and h["device_limits"]["max_compute_workgroup_storage_size"] >= 16256
          and h["build"]["profile"] == "release" and h["build"]["gpu"] and h["build"]["wfa2"]
          and h["versions"]["biodiff-wfa2-sys"] == "2.3.5" and h["versions"]["wgpu"]
          and h["versions"]["rustc"] and h["host_label"] and h["memory_bytes"] > 0 and h["os"]
          and re.fullmatch("[0-9a-f]{40}", h["revision"]) and isinstance(h["modified"], str)
          and re.fullmatch("[0-9a-f]{64}", h["binary_sha256"]) and h["session"] > 0
          and set(h["cold_ns"]) == {"single", "pool", "recovery", "metal_288"}
          and all(type(t) is int and t > 0 for t in h["cold_ns"].values()), "invalid configuration")
    for obs, point in ((before, "before"), (after, "after")):
        check(obs["type"] == "telemetry" and obs["point"] == point
              and obs["condition"] == "ordinary", "missing telemetry")

    info, lengths = metadata("evaluation")
    sizes, costs = lengths["mixed"], panel["optimal_costs"]
    target = [i for i, (a, b) in enumerate(sizes) if 6001 <= abs(a-b) <= 10000 and max(a, b) <= 14000]
    check(panel["type"] == "workload" and panel["work"] == WORK and panel["target"] == target
          and panel["checksum"] == info["mixed"]["sha256"] and len(costs) == len(sizes) == 2048
          and hashlib.sha256(json.dumps(costs).encode()).hexdigest() == ORACLE,
          "changed input, target or WFA2 oracle")
    direct = {i for i, (a, b) in enumerate(sizes) if abs(a-b) >= 288}
    misses = [i for i, c in enumerate(costs) if c > 288]
    eligible_misses = [i for i in misses if i not in direct]
    expected, raw = {}, {}
    for m in METHODS:
        gpu = m.startswith("metal") or "bypass" in m
        submitted = len(costs) - len(direct) if "bypass" in m else len(costs) if gpu else 0
        raw[m] = eligible_misses if "bypass" in m else misses if gpu else []
        recovered = len(raw[m])
        expected[m] = dict(cpu=len(costs)-submitted, gpu=submitted, recovered=recovered,
                           stages=[(288, submitted, recovered)] if gpu else [], buckets=[0]*4)
        if gpu:
            check(submitted > recovered, "no real GPU completions")
            expected[m]["gpu_completed"] = submitted-recovered
    arms = adaptive.cell(iter(run[2:]), METHODS, panel, expected, 1)
    for t in trials:
        c, = t["calls"]
        check(t["verified"] is True and t["raw_miss_ids"] == raw[t["method"]]
              and not t.get("error") and not c.get("error") and "tasks" not in t
              and "intervals" not in c, "unverified result, trace or incorrect raw misses")
        phases = [v for k, v in c.items() if k.endswith("_ns") and k != "elapsed_ns"]
        dispatch = sum(s["dispatch_ns"] for s in c["stages"])
        check(type(t["elapsed_ns"]) is type(c["elapsed_ns"]) is type(dispatch) is int
              and all(type(v) is int for v in phases) and sum(phases)+dispatch <= c["elapsed_ns"]
              and c["retry_ns"] == c["drain_ns"] == 0 and (c["cpu_ns"] or not c["cpu_assigned"]),
              "invalid sequential timing")
    for method, arm in arms.items():
        # The primary observation is the outer wall clock, not the inner call.
        arm.update(workers=WORKERS[method], parity_errors=0, p95_ns=arm["ns"]["max"],
                   max_ns=arm["ns"]["max"], bypassed=arm["cpu"] if "bypass" in method else 0,
                   excess_pairs=len(target) if method.startswith("excess") else 0)
        arm["vs"] = {k: arm["vs"][k] for k in REQUIRED.get(method, [])}
    return dict(session=h["session"], cold_ns=h["cold_ns"], arms=arms)


def report(runs, stability, rss, diagnostic=False):
    check(len(runs) == (1 if diagnostic else 2) and len(stability) == (0 if diagnostic else 3),
          "need one pilot or two evaluations with three WK21 controls")
    check(len(rss) == len(runs)+len(stability) and all(0 < r <= 2**30 for r in rss),
          "missing RSS or over 1 GiB")
    rounds = [dict(audit(r), peak_rss_bytes=peak) for r, peak in zip(runs, rss)]
    power = stable = None
    if not diagnostic:
        power, stable = controls.series_stability(runs, stability, MODE)
        starts = [r[0]["session"] for r in [*stability, *runs]]
        # Necessary, not sufficient: only the operator can attest awake idle time.
        check(all(b-a >= seconds*10**9 for a, b, seconds in
                  zip(starts, starts[1:], [360, 360, 360, 300])), "impossible rested launch order")
    decisions = {}
    for m, required in REQUIRED.items():
        verdicts = {}
        for control in required:
            pairs = [r["arms"][m]["vs"][control] for r in rounds]
            if not (power and stable):
                verdict = "untested"
            elif all(p["wins"] >= 8 for p in pairs):
                verdict = "win"
            elif all(p["losses"] >= 8 for p in pairs):
                verdict = "loss"
            else:
                verdict = "inconclusive"
            verdicts[control] = verdict
        states = set(verdicts.values())
        decision = ("untested" if "untested" in states else "loss" if "loss" in states
                    else "win" if states == {"win"} else "inconclusive")
        decisions[m] = dict(regression=decision, vs=verdicts)
    return dict(work=WORK, diagnostic=diagnostic, stable_power=power, stable_controls=stable,
                checksum=runs[0][2]["checksum"], binary_sha256=runs[0][0]["binary_sha256"],
                control_peak_rss_bytes=rss[len(runs):], rounds=rounds, decisions=decisions)


def peak_rss(path):
    if path.suffix == ".gz":
        with gzip.open(path.with_suffix("").with_suffix(".log.gz"), "rt") as log:
            text = log.read()
    else:
        text = path.with_suffix(".log").read_text()
    matches = re.findall(r"(\d+) +maximum resident set size", text)
    check(len(matches) == 1, "missing or ambiguous peak RSS")
    return int(matches[0])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launch", type=Path, nargs="+", help="JSONL with adjacent .log from time -l")
    parser.add_argument("--diagnostic", action="store_true", help="single pilot, no decisions")
    parser.add_argument("--stability", type=Path, nargs=3, default=[])
    args = parser.parse_args()
    rss = [peak_rss(p) for p in args.launch + args.stability]
    result = report(list(map(load, args.launch)), list(map(load, args.stability)), rss, args.diagnostic)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
