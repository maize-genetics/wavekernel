"""Pure offline P1 checks and reporting. No subprocesses or sequence TSVs."""
import hashlib
import json
import re
import sys
from collections import defaultdict
from contextlib import redirect_stdout
from statistics import median

import p1_panel
from maize_panel import ROOT, digest, require
from wk_controls import load
from wk_excess import peak_rss
from wk_gap_range import order, paired, trace, verdict
from wk_prescreen import metadata
from wk_work_order import ORACLE, distribution


ARMS = ["wfa2", "control", "candidate"]
WORKERS = [10, 4]
REST = 300 * 10**9
PROTOCOL = ROOT / "testdata/golden/p1-gaps/PROTOCOL.md"
DEVELOPMENT = ["mixed", "gap_1000_3999", "gap_4000_6000"]


def workloads(mode, with_data=False):
    require(mode in ("development", "confirmation"), "mode")
    fresh = mode == "confirmation"
    if fresh:
        with redirect_stdout(sys.stderr):
            info, sizes = p1_panel.check(data=p1_panel.DATA if with_data else None)
    else:
        info, sizes = metadata("development")
    require(info["mixed"]["n"] == 2048, "mixed shortfall; revise sampling before scoring")
    specs = []
    for work in p1_panel.TARGET if fresh else DEVELOPMENT:
        rows = sizes[work]
        require(len(rows) == info[work]["n"], "input count")
        if not rows:
            continue
        if with_data and not fresh:
            path = p1_panel.gaps.DATA / f"development-{work}.tsv"
            require(digest(path) == info[work]["sha256"], "development bases")
        routes = {"wfa2": []}
        for arm, lo in (("control", 6001), ("candidate", 2000)):
            routes[arm] = [i for i, (a, b) in enumerate(rows)
                           if lo <= abs(a-b) <= 10000 and max(a, b) <= 14000]
        specs.append(dict(work=work, n=len(rows), sha256=info[work]["sha256"], routes=routes))
    return specs, sizes


def protocol(mode, specs):
    return dict(schema="wavekernel-p1-v1", mode=mode, workloads=specs,
                rounds=["a", "b"] + (["trace"] if mode == "development" else []),
                workers=WORKERS, arms=ARMS, warmups=2, trials=10, unit="ns",
                order=[order(i, ARMS) for i in range(12)], protocol_sha256=digest(PROTOCOL),
                cargo_lock=digest(ROOT / "Cargo.lock"))


def read_plan(out):
    path = out/"plan.json"
    lock = digest(path)
    require(lock == (out/"plan.sha256").read_text().strip(), "changed plan")
    plan = json.loads(path.read_text())
    specs, sizes = workloads(plan["mode"])
    if plan["mode"] == "confirmation":
        require(re.fullmatch("[0-9a-f]{64}", plan["rehearsal"]), "missing development lock")
    require(all(plan[k] == v for k, v in protocol(plan["mode"], specs).items())
            and plan["binary"] == digest(out/"wk_gap_range")
            and plan["patch"] == digest(out/"source.patch")
            and re.fullmatch("[0-9a-f]{40}", plan["revision"])
            and plan["machine"]["chip"] == "Apple M5"
            and plan["machine"]["memory_bytes"] == 24*2**30
            and plan["machine"]["model"] and plan["machine"]["os"]
            and plan["rustc"] and plan["prepared_ns"] > 0, "invalid freeze")
    return plan, sizes, lock


def conditions(sample, fresh):
    power = sample["power"]
    require(power["power_source"] and power["power_settings"]
            and "System-wide memory free percentage:" in sample["pressure"], "telemetry")
    if fresh:
        ac = power["power_settings"].partition("AC Power:")[2]
        require(power["power_source"] == "Now drawing from 'AC Power'"
                and re.search(r"(?m)^\s*lowpowermode\s+0\s*$", ac), "need AC, low power off")


def vector_hash(results):
    return hashlib.sha256(json.dumps(results, separators=(",", ":")).encode()).hexdigest()


def audit(rows, specs, sizes, traced):
    """Consume setup, oracle and trial rows in their exact expected order."""
    records = iter(rows)
    cold, costs, hashes = {}, {}, {}
    samples = defaultdict(list)

    def take(kind):
        r = next(records, None)
        require(r and r["type"] == kind and "error" not in r, f"missing or invalid {kind}")
        return r

    for workers in [1, *WORKERS]:
        setup = take("setup")
        require(setup["workers"] == workers and type(setup["cold_ns"]) is int
                and setup["cold_ns"] > 0, "pool setup")
        cold[workers] = setup["cold_ns"]
        for spec in specs:
            work, n, mask = spec["work"], spec["n"], spec["routes"]
            if traced and work != "mixed":
                continue
            if workers == 1:
                r = take("oracle")
                results = r["results"]
                require(r["work"] == work and r["sha256"] == spec["sha256"] and r["routes"] == mask
                        and len(results) == n and vector_hash(results) == r["ordered_sha256"], "oracle lock")
                for i, ((j, cost), (a, b)) in enumerate(zip(results, sizes[work])):
                    d = abs(a-b)
                    require(type(j) is type(cost) is int and i == j
                            and d+bool(d) <= cost <= max(a, b)+bool(d), "oracle order or score")
                costs[work] = [c for _, c in results]
                hashes[work] = r["ordered_sha256"]
                continue
            expected = [[i, c] for i, c in enumerate(costs[work])]
            for repeat in range(12):
                for arm in order(repeat, ARMS):
                    r = take("trial")
                    ns = r["elapsed_ns"]
                    require((r["work"], r["workers"], r["repeat"], r["arm"]) == (work, workers, repeat, arm)
                            and type(ns) is int and ns > 0 and r["results"] == expected
                            and all(type(i) is type(c) is int for i, c in r["results"])
                            and r["attempts"] == dict(excess=len(mask[arm]), restarts=0)
                            and set(r) == {"type", "work", "workers", "repeat", "arm", "elapsed_ns",
                                           "attempts", "results"} | ({"tasks"} if traced and repeat >= 2 else set()),
                            "invalid timing, route, result, status or trial order")
                    if repeat < 2:
                        continue
                    if traced:
                        panel = sizes[work], costs[work], list(range(n)), []
                        durations, metrics = trace(r, panel)
                        finish = [0]*workers
                        for t in r["tasks"]:
                            finish[t["worker"]] = t["finish_ns"]
                        metrics["finish_ns"] = finish
                        metrics["idle_pct"] = 100-metrics["busy_pct"]
                        samples[work, workers, arm].append((durations, metrics))
                    else:
                        samples[work, workers, arm].append(ns)
    require(next(records, None) is None, "extra record")
    return dict(cold_ns=cold, oracle_sha256=hashes), samples, costs


def verify(out, plan, sizes, lock, rounds):
    fresh = plan["mode"] == "confirmation"
    previous = plan["prepared_ns"]
    launches, data, truth = {}, {}, {}
    for name in rounds:
        receipt = json.loads((out/f"{name}.json").read_text())
        raw = out/f"{name}.jsonl"
        require(receipt["plan"] == lock and receipt["name"] == name and receipt["status"] == 0
                and receipt["raw"] == digest(raw) and receipt["log"] == digest(out/f"{name}.log")
                and receipt["rested"] is fresh and receipt["machine"] == plan["machine"]
                and receipt["start_ns"] >= previous + (REST if fresh else 0), "invalid launch")
        previous = receipt["end_ns"]
        for sample in ("before", "after"):
            conditions(receipt[sample], fresh)
        require(receipt["before"]["power"] == receipt["after"]["power"], "power changed")
        if launches:
            require(receipt["before"]["power"] == launches["a"]["before"]["power"], "power drift")
        rss = peak_rss(raw)
        require(0 < rss <= 2**30, "peak RSS limit")
        h, *rows = load(raw)
        require(h == dict(type="run", session=h["session"], plan=lock, round=name, profile="release",
                          rustc=plan["rustc"], wfa2="2.3.5", unit="ns", arms=ARMS, trials=10, warmups=2)
                and receipt["start_ns"] <= h["session"] < previous, "launch configuration")
        meta, data[name], costs = audit(rows, plan["workloads"], sizes, name == "trace")
        require(sum(r.get("elapsed_ns", 0) for r in rows) + sum(meta["cold_ns"].values())
                <= previous-h["session"], "timings exceed launch duration")
        if not fresh:
            require(hashlib.sha256(json.dumps(costs["mixed"]).encode()).hexdigest() == ORACLE,
                    "changed development WFA2 vector")
        if truth:
            require(all(truth[k] == v for k, v in costs.items()), "oracle drift")
        else:
            truth = costs
        launches[name] = dict(**meta, peak_rss_bytes=rss, **receipt)
    return launches, data, truth, previous


def changed(spec, lengths, costs):
    jobs = []
    counts = {f"{interval}:{direction}:{level}": 0
              for interval in ("2000-3999", "4000-6000")
              for direction in ("B73", "founder") for level in ("<200", ">=200")}
    for i in spec["routes"]["candidate"]:
        if i in spec["routes"]["control"]:
            continue
        a, b = lengths[i]
        d = abs(a-b)
        e = costs[i]-d
        interval = "2000-3999" if d < 4000 else "4000-6000"
        longer = "B73" if a > b else "founder"
        counts[f"{interval}:{longer}:{'>=200' if e >= 200 else '<200'}"] += 1
        jobs.append(dict(id=i, difference=d, excess=e, longer=longer, interval=interval))
    return dict(jobs=jobs, strata=counts)


def diagnostic(samples, workers, jobs):
    arms = {a: samples["mixed", workers, a] for a in ARMS}
    timings = []
    for job in jobs:
        times = {a: [d[job["id"]] for d, _ in rows] for a, rows in arms.items()}
        timings.append(dict(**job, work={a: distribution(xs) for a, xs in times.items()},
                            **paired(times["control"], times["candidate"])))
    timings.sort(key=lambda j: j["saved_ms"])
    gains = [max(0, j["saved_ms"]) for j in timings]
    return dict(worst_first=timings, top3_positive_share=sum(gains[-3:])/sum(gains) if sum(gains) else None,
                workers={a: [m for _, m in rows] for a, rows in arms.items()})


def decision(comparisons, stable, actual_changes, fresh):
    outcomes = {arm: verdict(rows) for arm, rows in comparisons.items()}
    if not fresh or not actual_changes or not stable:
        status = "untested"
    elif set(outcomes.values()) == {"win"}:
        status = "independently confirmed"
    elif "loss" in outcomes.values():
        status = "regressed"
    else:
        status = "inconclusive"
    return dict(paired=outcomes, stable=stable, status=status,
                recommendation_bp=2000 if status == "independently confirmed" else 6001)


def replay(out):
    plan, sizes, lock = read_plan(out)
    launches, data, costs, _ = verify(out, plan, sizes, lock, plan["rounds"])
    fresh = plan["mode"] == "confirmation"
    report = dict(mode=plan["mode"], plan=lock, launches=launches, rows=[], decisions={}, changed={}, trace={})
    for spec in plan["workloads"]:
        work, n = spec["work"], spec["n"]
        delta = changed(spec, sizes[work], costs[work])
        report["changed"][work] = delta
        for p in WORKERS:
            comparisons = {a: [] for a in ARMS[:2]}
            stable = True
            for control in comparisons:
                medians = []
                for name in ("a", "b"):
                    def stats(arm):
                        xs = data[name][work, p, arm]
                        return dict(**distribution(xs), pairs_s=median(n*1e9/x for x in xs),
                                    excess=len(spec["routes"][arm]), wfa2=n-len(spec["routes"][arm]))
                    a, b = stats(control), stats("candidate")
                    values = data[name][work, p, control]
                    pair = paired(values, data[name][work, p, "candidate"])
                    comparisons[control].append(pair)
                    medians.append(median(values))
                    stable &= sorted(values)[7] <= 1.2*sorted(values)[2]
                    report["rows"].append(dict(work=work, pairs=n, workers=p, control=control,
                                               round=name, trials=10, baseline=a, candidate=b, **pair,
                                               tail_regression=b["p95_ms"] > 1.05*a["p95_ms"],
                                               peak_rss_bytes=launches[name]["peak_rss_bytes"]))
                stable &= max(medians) <= 1.2*min(medians)
            if work == "mixed":
                report["decisions"][p] = decision(comparisons, stable, delta["jobs"], fresh)
                if not fresh:
                    report["trace"][p] = diagnostic(data["trace"], p, delta["jobs"])
    return report
