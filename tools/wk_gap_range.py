"""Audit M5 P2A development evidence; trace times never enter a batch decision."""
import argparse
import hashlib
import json
import re
from collections import defaultdict
from pathlib import Path
from statistics import median

from wk29_series import sha
from wk_controls import check, compare, load
from wk_excess import peak_rss
from wk_prescreen import metadata
from wk_work_order import ORACLE, distribution


ARMS = ["wfa2", "current", "expanded"]
STRATUM = "gap_4000_6000"
WORK = ("mixed", "changed", STRATUM)
# Ordered inline WFA2 vectors from length-matched-dev.jsonl.gz, not routing inputs.
ORACLES = {"mixed": ORACLE, STRATUM: "3cc6402a403487964b866f9cf289c4827cfc4ca6fabad81ba097c3f8d0943da0"}


def panels(rows):
    info, sizes = metadata("development")
    result = {}
    check(len(rows) == 2, "incomplete panels")
    for row, cell, counts in zip(rows, ORACLES, [(2048, 35, 7), (64, 0, 64)]):
        lengths = sizes[cell]
        current = [i for i, (a, b) in enumerate(lengths)
                   if 6001 <= abs(a-b) <= 10000 and max(a, b) <= 14000]
        changed = [i for i, (a, b) in enumerate(lengths)
                   if 4000 <= abs(a-b) <= 6000 and max(a, b) <= 14000]
        costs = row["optimal_costs"]
        check(row["type"] == "workload" and row["work"] == cell
              and row["checksum"] == info[cell]["sha256"]
              and hashlib.sha256(json.dumps(costs).encode()).hexdigest() == ORACLES[cell]
              and row["current"] == current and row["changed"] == changed
              and (len(lengths), len(current), len(changed)) == counts, "changed panel or oracle")
        result[cell] = (lengths, costs, list(range(len(lengths))), changed)
        if cell == "mixed":
            result["changed"] = (lengths, costs, changed, changed)
    return result


def order(repeat, names=ARMS):
    k = (repeat // 2) % len(names)
    arms = names[k:] + names[:k]
    return arms[::-1] if repeat % 2 else arms


def trace(row, panel):
    lengths, costs, ids, _ = panel
    workers, elapsed = row["workers"], row["elapsed_ns"]
    tasks = row["tasks"]
    check(sorted(t["id"] for t in tasks) == ids, "missing or repeated trace job")
    finish, durations = [0]*workers, {}
    for t in tasks:
        i, w = t["id"], t["worker"]
        start, end = t["start_ns"], t["finish_ns"]
        a, b = lengths[i]
        check((t["query_len"], t["candidate_len"], t["difference"]) == (a, b, abs(a-b))
              and t["cost"] == costs[i] and t["outcome"] == "complete"
              and type(w) is int and 0 <= w < workers and type(start) is type(end) is int
              and finish[w] <= start < end <= elapsed, "wrong trace result or worker interval")
        finish[w] = end
        durations[i] = end-start
    busy = sum(durations.values())
    metrics = dict(work_ms=busy/1e6, busy_pct=100*busy/(workers*elapsed),
                   finish_spread_ms=(max(finish)-min(finish))/1e6,
                   tail_idle_pct=100*sum(max(finish)-f for f in finish)/(workers*elapsed))
    return durations, metrics


def audit(run, traced):
    check(len(run) == 6 + 2*3*12*3, "incomplete or extra records")
    h = run[0]
    check(h["type"] == "run" and h["schema"] == "wavekernel-gap-range-v1"
          and h["traced"] is traced and h["session"] > 0 and h["profile"] == "release"
          and h["wfa2"] == "2.3.5" and h["rustc"] and h["arms"] == ARMS
          and h["workers"] == [4, 10] and h["trials"] == 10 and h["warmups"] == 2
          and h["max_pairs"] == 8192 and h["max_bases"] == 40*1024*1024
          and h["current"] == [6001, 10000] and h["expanded"] == [4000, 10000]
          and h["max_length"] == 14000, "unexpected configuration")
    return audit_trials(run, traced, panels(run[2:4]), 4, {a: a for a in ARMS})


def audit_trials(run, traced, inputs, first, policies, attempts=None):
    rows = iter([run[1], *run[first:]])
    cold, groups = {}, defaultdict(list)
    for p in (1, 4, 10):
        setup = next(rows)
        check(setup["type"] == "setup" and setup["workers"] == p and setup["cold_ns"] > 0,
              "invalid cold setup")
        cold[p] = setup["cold_ns"]
        if p == 1:
            continue
        for work in inputs:
            for repeat in range(12):
                trial = repeat-2 if repeat >= 2 else None
                for pos, arm in enumerate(order(repeat, list(policies))):
                    r = next(rows)
                    check(r["type"] == "trial" and r["verified"] is True and "error" not in r
                          and (r["workers"], r["work"], r["trial"], r["position"], r["policy"])
                          == (p, work, trial, pos, policies[arm]) and type(r["elapsed_ns"]) is int
                          and r["elapsed_ns"] > 0 and ("tasks" in r) == (traced and trial is not None),
                          "invalid parity, timing or trial order")
                    if attempts is not None:
                        check(r.get("attempts") == attempts[work][arm], "wrong attempts or restarts")
                    if trial is not None:
                        groups[work, p, arm].append(trace(r, inputs[work]) if traced else r["elapsed_ns"])
    return cold, groups, inputs


def paired(control, candidate):
    return dict(**compare(control, candidate),
                saved_ms=median(a-b for a, b in zip(control, candidate))/1e6)


def timing(times, n):
    result = {arm: dict(**distribution(xs), pairs_s=median(n*1e9/x for x in xs))
              for arm, xs in times.items()}
    result["vs_current"] = paired(times["current"], times["expanded"])
    result["vs_wfa2"] = {a: paired(times["wfa2"], times[a]) for a in ARMS[1:]}
    return result


def diagnostics(samples, panel):
    lengths, costs, ids, changed = panel
    phases = {arm: {key: median(m[key] for _, m in rows) for key in rows[0][1]}
              for arm, rows in samples.items()}
    jobs = []
    for i in ids:
        durations = {arm: [d[i] for d, _ in rows] for arm, rows in samples.items()}
        current, expanded = durations["current"], durations["expanded"]
        delta = abs(lengths[i][0]-lengths[i][1])
        jobs.append(dict(id=i, difference=delta, excess=costs[i]-delta,
                         **{arm: dict(min_ms=min(xs)/1e6, **distribution(xs))
                            for arm, xs in durations.items()},
                         worst_saved_ms=min(a-b for a, b in zip(current, expanded))/1e6,
                         vs_current=paired(current, expanded)))
    targets = [j for j in jobs if j["id"] in changed]
    return dict(phases=phases, changed=targets,
                worst_changed=min(targets, key=lambda j: j["vs_current"]["saved_ms"]),
                slowest_expanded=max(jobs, key=lambda j: j["expanded"]["median_ms"]))


def verdict(rounds):
    check(len(rounds) == 2, "need both development rounds")
    if all(r["wins"] >= 8 for r in rounds):
        return "win"
    if all(r["losses"] >= 8 for r in rounds):
        return "loss"
    return "inconclusive"


def archive(out, audit_run, study):
    def read(name):
        return json.loads((out/f"{name}.json").read_text())

    manifest = read("manifest")
    check(manifest.get("study", "p2a") == study
          and re.fullmatch("[0-9a-f]{40}", manifest["revision"]) and manifest["chip"] == "Apple M5"
          and manifest["memory_bytes"] > 0 and manifest["os"] and manifest["power"]["power_source"]
          and manifest["power"]["power_settings"] and sha(out/"source.patch") == manifest["patch_sha256"]
          and sha(out/"wk_gap_range") == manifest["binary_sha256"], "invalid M5 release")
    launches, data, prior = {}, {}, 0
    config = None
    for name in ("a", "b", "trace"):
        receipt, raw = read(name), out/f"{name}.jsonl"
        check(receipt["name"] == name and receipt["manifest"] == sha(out/"manifest.json")
              and receipt["raw"] == sha(raw) and receipt["log"] == sha(raw.with_suffix(".log")),
              "changed launch")
        run, rss = load(raw), peak_rss(raw)
        cold, data[name], inputs = audit_run(run, name == "trace")
        header = {k: v for k, v in run[0].items() if k not in ("session", "traced")}
        if config is None:
            config = header
        check(header == config, "changed build across launches")
        check(0 < rss <= 2**30 and prior < receipt["start_ns"] <= run[0]["session"] < receipt["end_ns"],
              "invalid launch interval or RSS")
        prior = receipt["end_ns"]
        launches[name] = dict(cold_ns=cold, peak_rss_bytes=rss, session=run[0]["session"])
    checksums = {r["work"]: r["checksum"] for r in run if r["type"] == "workload"}
    return dict(manifest=manifest, config=config, launches=launches), data, inputs, checksums


def replay(out):
    evidence, data, inputs, hashes = archive(out, audit, "p2a")
    cells = {}
    for work in WORK:
        for p in (4, 10):
            samples = {name: {arm: group[work, p, arm] for arm in ARMS} for name, group in data.items()}
            n, added = map(len, inputs[work][2:])
            existing = 35 if work == "mixed" else 0
            rounds = [timing(samples[name], n) for name in ("a", "b")]
            cells[f"{work}_{p}"] = dict(pairs=n, excess_pairs=dict(wfa2=0, current=existing,
                                                                  expanded=existing+added),
                                        rounds=rounds, vs_current=verdict([r["vs_current"] for r in rounds]),
                                        diagnostic=diagnostics(samples["trace"], inputs[work]))
    return dict(**evidence, cells=cells, parity_errors=0, input_sha256=hashes)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    print(json.dumps(replay(parser.parse_args().out), indent=2, allow_nan=False))
