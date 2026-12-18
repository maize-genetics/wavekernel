"""Offline audit of the Epic 4 P3 development profile and paired CPU trials."""
import hashlib
import json
import re
from statistics import median

from maize_panel import ROOT, digest, require
from p1_replay import conditions, vector_hash, workloads
from wk_excess import peak_rss
from wk_gap_range import order, paired, trace, verdict
from wk_tiled import read_test
from wk_work_order import ORACLE, distribution


ARMS = ["baseline", "reuse", "active", "tight", "reuse_tight", "active_tight", "fresh"]
WORK = ["targets", "mixed"]
WORKERS = [10, 4]


def protocol(schema="wavekernel-p3-v2"):
    require(schema in ("wavekernel-p3-v1", "wavekernel-p3-v2"), "unknown protocol")
    arms = ARMS[:-1] if schema == "wavekernel-p3-v1" else ARMS
    specs, sizes = workloads("development")
    mixed = specs[0]
    ids = mixed["routes"]["candidate"]
    require(mixed["work"] == "mixed" and len(ids) == 53, "changed development targets")
    plan = dict(schema=schema, mode="development", unit="ns",
                rounds=["trace", "a", "b"], workers=WORKERS, work=WORK, targets=ids,
                sha256=mixed["sha256"], oracle=ORACLE, cargo_lock=digest(ROOT/"Cargo.lock"),
                warmups=2, trials=10, arms=arms, order=[order(i, arms) for i in range(12)])
    return plan, sizes["mixed"]


def take(rows, kind):
    row = next(rows, None)
    require(row and row["type"] == kind and "error" not in row, f"missing or invalid {kind}")
    return row


def profile(rows, workers, lengths, costs, targets):
    routing = take(rows, "routing")
    ns = routing["elapsed_ns"]
    require(type(ns) is int and ns > 0 and routing == dict(
        type="routing", workers=workers, passes=1000, elapsed_ns=ns), "routing sample")
    metrics = []
    panel = lengths, costs, list(range(len(costs))), []
    for repeat in range(12):
        row = take(rows, "trace")
        require(row["workers"] == workers and row["repeat"] == repeat
                and type(row["elapsed_ns"]) is int, "trace order")
        times, sample = trace(row, panel)
        finishes = [0]*workers
        for t in row["tasks"]:
            finishes[t["worker"]] = t["finish_ns"]
        if repeat >= 2:
            sample.update(last_finish_ms=max(finishes)/1e6, idle_pct=100-sample["busy_pct"],
                          target_ms=sum(times[i] for i in targets)/1e6)
            metrics.append(sample)
    counters = take(rows, "profile")
    jobs = counters["jobs"]
    require(counters["workers"] == workers and [i for i, _ in jobs] == targets, "profile IDs")
    fields = {"alloc_ns", "reset_ns", "sweep_ns", "cells", "reset_bytes",
              "extensions", "matched", "prefix", "long_runs"}
    tight = 0
    for i, c in jobs:
        a, b = lengths[i]
        d, bound = abs(a-b), min(a, b)+1
        layers = range(1, costs[i]-d+1)
        cells = sum(d+1+bound//2+t//2 for t in layers)
        tight += sum(d+1+(bound-t)//2+t//2 for t in layers)
        require(set(c) == fields and all(type(x) is int and x >= 0 for x in c.values())
                and c["prefix"] < min(a, b) and c["cells"] == cells
                and c["reset_bytes"] == 24*(d+2*(bound//2)+3)
                and c["long_runs"] <= c["extensions"] <= cells
                and c["long_runs"]*8 <= c["matched"] <= c["extensions"]*min(a, b),
                "unexpected shortcut or profile counters")
    return dict(route_ns_per_pass=ns/1000, tight_cells=tight,
                totals={k: sum(c[k] for _, c in jobs) for k in sorted(fields)},
                medians={k: median(r[k] for r in metrics) for k in metrics[0]})


def audit(records, plan, lock, name, lengths):
    rows = iter(records)
    h = take(rows, "p3")
    require(h == dict(type="p3", round=name, plan=lock, session=h["session"], unit="ns",
                      profile="release", rustc=plan["rustc"], wfa2="2.3.5"), "configuration")
    cold, data = {}, {}
    targets = plan["targets"]
    for workers in [1, *WORKERS]:
        setup = take(rows, "setup")
        ns = setup["cold_ns"]
        require(type(ns) is int and ns > 0 and setup["workers"] == workers, "pool setup")
        cold[workers] = ns
        if workers == 1:
            oracle = take(rows, "oracle")
            scores = oracle["results"]
            costs = [c for _, c in scores]
            require(oracle["sha256"] == plan["sha256"] and oracle["targets"] == targets
                    and len(scores) == len(lengths)
                    and all(type(i) is type(c) is int and i == j for j, (i, c) in enumerate(scores))
                    and hashlib.sha256(json.dumps(costs).encode()).hexdigest() == plan["oracle"],
                    "changed input, routing or ordered WFA2 costs")
            continue
        if name == "trace":
            data[workers] = profile(rows, workers, lengths, costs, targets)
            continue
        retained = [0]*workers
        for work in WORK:
            expected = scores if work == "mixed" else [scores[i] for i in targets]
            sha = vector_hash(expected)
            times = {arm: [] for arm in plan["arms"]}
            for repeat, arms in enumerate(plan["order"]):
                for arm in arms:
                    r = take(rows, "call")
                    ns = r["elapsed_ns"]
                    require(type(ns) is int and ns > 0 and r == dict(
                        type="call", workers=workers, work=work, repeat=repeat, arm=arm,
                        elapsed_ns=ns, routed=len(targets), scores=sha), "trial order, parity or time")
                    if repeat >= 2:
                        times[arm].append(ns)
            row = take(rows, "retained")
            sizes = row["bytes"]
            require(row["workers"] == workers and row["work"] == work and len(sizes) == workers
                    and max(sizes) > 0 and all(type(b) is int and a <= b <= 24*14004
                                               for a, b in zip(retained, sizes)), "worker storage")
            retained = sizes
            data[workers, work] = times, sizes
    require(next(rows, None) is None, "extra records")
    return dict(session=h["session"], cold_ns=cold, ordered_sha256=vector_hash(scores)), data


def verify(out, plan, lock, name, lengths, prior):
    receipt = json.loads((out/f"{name}.json").read_text())
    raw = out/f"{name}.txt"
    require(receipt["plan"] == lock and receipt["name"] == name and receipt["status"] == 0
            and receipt["raw"] == digest(raw) and receipt["log"] == digest(out/f"{name}.log")
            and receipt["machine"] == plan["machine"], "changed launch")
    for key in ("before", "after"):
        conditions(receipt[key], True)
    rss = peak_rss(raw)
    require(0 < rss <= 2**30, "peak RSS exceeded")
    records = read_test(raw)
    header, data = audit(records, plan, lock, name, lengths)
    elapsed = sum(r.get("elapsed_ns", 0) for r in records) + sum(header["cold_ns"].values())
    require(prior <= receipt["start_ns"] <= header["session"] < receipt["end_ns"]
            and elapsed <= receipt["end_ns"]-header["session"], "impossible launch times")
    return dict(**header, peak_rss_bytes=rss), data, receipt["end_ns"]


def comparisons(samples, launches, n, workers, work, control, candidates):
    rounds = [samples[name][workers, work] for name in ("a", "b")]
    controls = [times[control] for times, _ in rounds]
    medians = list(map(median, controls))
    stable = (max(medians) <= 1.2*min(medians)
              and all(sorted(xs)[7] <= 1.2*sorted(xs)[2] for xs in controls))
    for arm in candidates:
        pairs = [paired(times[control], times[arm]) for times, _ in rounds]
        decision = verdict(pairs) if stable else "untested"
        for name, (times, sizes), pair in zip(("a", "b"), rounds, pairs):
            def stats(key):
                xs = times[key]
                return dict(**distribution(xs), pairs_s=median(n*1e9/x for x in xs))
            base, candidate = stats(control), stats(arm)
            yield dict(work=work, n=n, workers=workers, arm=arm, round=name, trials=10,
                       control=control, baseline=base, candidate=candidate, paired=pair, stable=stable,
                       tail_regression=candidate["p95_ms"] > 1.05*base["p95_ms"],
                       retained_bytes=sizes, peak_rss_bytes=launches[name]["peak_rss_bytes"],
                       development=decision)


def replay(out):
    plan = json.loads((out/"plan.json").read_text())
    lock = digest(out/"plan.json")
    spec, lengths = protocol(plan["schema"])
    require(lock == (out/"plan.sha256").read_text().strip()
            and all(plan[k] == v for k, v in spec.items())
            and plan["binary"] == digest(out/"pilot") and plan["patch"] == digest(out/"source.patch")
            and re.fullmatch("[0-9a-f]{40}", plan["revision"]) and plan["rustc"]
            and plan["machine"]["chip"] == "Apple M5" and plan["machine"]["memory_bytes"] == 24*2**30
            and plan["machine"]["model"] and plan["machine"]["os"], "changed P3 freeze")
    prior = plan["prepared_ns"]
    launches, samples = {}, {}
    for name in plan["rounds"]:
        launches[name], samples[name], prior = verify(out, plan, lock, name, lengths, prior)
    profiles = samples["trace"]
    for k, value in profiles[10]["totals"].items():
        require(k.endswith("_ns") or value == profiles[4]["totals"][k], "counter drift")
    rows = []
    for workers in WORKERS:
        for work in WORK:
            n = len(lengths) if work == "mixed" else len(plan["targets"])
            rows.extend(comparisons(samples, launches, n, workers, work, "baseline", plan["arms"][1:]))
            if "fresh" in plan["arms"]:
                # Separate the row-layout change, reuse, band and partial reset.
                rows.extend(comparisons(samples, launches, n, workers, work, "fresh", ["reuse", "tight"]))
                rows.extend(comparisons(samples, launches, n, workers, work, "reuse", ["active"]))
    return dict(schema=plan["schema"], plan=lock, launches=launches, profiles=profiles,
                rows=rows, confirmation="untested", parity_errors=0)
