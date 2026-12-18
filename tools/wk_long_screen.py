"""Epic 5 P4: all-score synthetic development pilot and offline replay."""
import argparse
from collections import Counter
from functools import lru_cache
import json
from math import ceil
from pathlib import Path
from statistics import median
import tempfile

import wk_long as wk
import wk_long_excess as p3
import wk_paths as paths
from wk_long import check, encode, positive, sha


SCHEMA = "wk-long-screen-dev-1"
ARGS = ["--exact", "cpu::excess::long::screen::measure", "--ignored", "--nocapture"]
ARMS = "plain length reduction unmasked masked".split()
REUSE = ["reuse_unmasked", "reuse_masked"]
SEED = paths.SEED + 4000
STRESS = ["tandem", "homopolymer", "no_seeds", "hit_limit", "duplicates",
          "inversion", "opposing", "across_middle", "clustered"]
PANELS = dict(clean=[0], noisy=[1], mixed=[0, 3, 6, 2, 12, 4, 1],
              stress=STRESS, reuse=[1, 4, 16, 64])
JOBS = [[name] for name in PANELS]
CONFIG = dict(worker=ARGS, seed=SEED, panels=PANELS,
              cases=dict(k=21, rate=32, seeds=4096, hits=4096, survival_pct=87,
                         gap=2500, cycle=[975, 98, 0, 98], split_index=3))
# Pinned after the first checked M5 development run; never used for routing.
VECTORS = "0782cc4c7e07dc0a293ec0859b275de24d765dbddc3f4f7b2251b4a9a9838f91"


def repeated(i, seed=SEED):
    ref = paths.background(seed - paths.SEED)
    rng = paths.words(seed + 100 + i)
    cut = 10000 + next(rng) % 30000
    q = bytearray(ref)
    if i % 4 == 3:
        del q[cut+45000:cut+46250]
        del q[cut:cut+1250]
    else:
        del q[cut:cut+2500]
    changed = set()
    while len(changed) < CONFIG["cases"]["cycle"][i % 4]:
        j = next(rng) % len(q)
        if j not in changed:
            changed.add(j)
            q[j] = paths.DNA[(paths.DNA.index(q[j]) + 1 + next(rng) % 3) % 4]
    return q, ref


def stress():
    for word in (b"ACGT", b"A", b"C"):
        ref = word * (100000 // len(word))
        yield ref[5000:], ref
    a = paths.background(4001)
    ref = a[:5000] + b"A"*120 + a[5120:]
    yield ref[:47500] + ref[52500:], ref
    # The surviving copy has two possible reference placements.
    ref = a[:40000] + a[30000:35000] + a[45000:]
    yield ref[:30000] + ref[35000:], ref
    q = a[:47500] + a[52500:]
    yield q[:18000] + q[18000:20000][::-1].translate(
        bytes.maketrans(b"ACGT", b"TGCA")) + q[20000:], a
    yield paths.inputs(4001, (0, 5000, 5000))[1], a
    yield q, a
    # Concentrated changes can leave a long chain despite expensive recovery.
    yield q[:12000] + a[60000:62000] + q[14000:], a


@lru_cache(maxsize=None)
def pairs(name):
    if name == "stress":
        inputs = list(stress())
        check(len(inputs) == len(STRESS), "missing stress input")
    elif name == "reuse":
        inputs = [repeated(i) for i in range(64)]
        check(len({bytes(q) for q, _ in inputs}) == 64, "duplicate reuse query")
    else:
        # P3 development cases only, in the original orientation.
        inputs = [p3.fixture(i) for i in PANELS[name]]
    return [(1000 - 3*i, bytes(q), c) for i, (q, c) in enumerate(inputs)]


def payload(name):
    return (name + "\n").encode() + b"".join(b"%d\t%s\t%s\n" % p for p in pairs(name))


def compact(raw):
    rows = [json.loads(line[3:]) for line in raw.read_bytes().splitlines()
            if line.startswith(b"P4 ")]
    for row in rows:
        if "trial" in row:
            row["results_sha256"] = sha(encode(row.pop("results")))
    return rows


def header(meta, schema):
    p3.header(meta, schema, **CONFIG)


def eligible(pair):
    return 2000 <= abs(len(pair[1])-len(pair[2])) <= 10000


@lru_cache(maxsize=128)
def residual(q, c):
    return p3.trim(*sorted((q, c), key=len, reverse=True))


def dimensions(pair):
    ident, q, c = pair
    a, b = sorted((q, c), key=len, reverse=True)
    return [ident, len(q), len(c), len(residual(q, c)[1]), a.startswith(b)]


def trace(shape, arm, i, cost, evidence, backend):
    ident, nq, nc, trimmed, prefix = shape
    screened = arm not in ARMS[:3] and 2000 <= abs(nq-nc) <= 10000
    decision = evidence["decision"]
    build, scan = evidence["build_ns"], evidence["scan_ns"]
    check(all(type(v) is int and v >= 0 for k, v in evidence.items() if k != "decision"),
          "invalid evidence")
    if not screened:
        check(not any(evidence.values()), "unexpected scan")
    else:
        r, s, n = (evidence[k] for k in ("reference", "query", "chain"))
        check((build > 0) == (arm not in REUSE or i == 0)
              and 0 <= n <= min(r, s) <= max(r, s) <= 4097
              and 0 <= evidence["covered"] <= min(nq, 21*n)
              and evidence["shift"] <= nq+nc
              and evidence["index_bytes"] <= 2**20
              and (evidence["index_bytes"] > 0) == (r <= 4096)
              and (scan > 0 or r > 4096)
              and (not arm.endswith("unmasked") or evidence["discarded_hits"] == 0),
              "index, coverage or budget")
        if r > 4096:
            check(decision == "reference_budget" and s == 0, "reference exhaustion")
        elif s > 4096:
            check(decision == "query_budget", "query exhaustion")
        elif decision in ("skip", "attempt"):
            check(n >= 6 and (decision == "skip") == (100*n < 87*min(r, s)), "prediction")
        else:
            check(decision == "weak" or (decision == "hit_budget" and n == 0),
                  "unrecognized screen status")
    method = ("reduce" if arm == "reduction" else
              "wfa2" if arm == "plain" or decision == "skip" else "cap640")
    shorter = trimmed if method == "reduce" else min(nq, nc)
    return build + scan + p3.trace_sizes(method, ident, nq, nc, shorter, prefix, cost, backend)


def audit(meta, name, run):
    p3.budget(run)
    arms = ARMS + (REUSE if name == "reuse" else [])
    total = audit_panel(meta, name, run["rows"], pairs(name), arms, name, sha(payload(name)))
    check(total <= run["wall_ns"], "impossible process time")


def audit_panel(meta, name, records, inputs, arms, mode, digest):
    return audit_dimensions(meta, name, records, list(map(dimensions, inputs)), arms, mode, digest)


def audit_dimensions(meta, name, records, inputs, arms, mode, digest):
    h, *rows = records
    check(h["mode"] == mode and h["unit"] == "ns" and h["workers"] == 1 and h["arms"] == arms
          and h["wfa2"] == "2.3.5" and h["rustc"] == meta["rustc"] and positive(h["setup"])
          and h["input_sha256"] == digest, "wrong configuration or input")
    check(len(h["oracle"]) == len(inputs), "missing oracle")
    for (ident, nq, nc, _, _), (got, cost) in zip(inputs, h["oracle"]):
        d = abs(nq-nc)
        check(got == ident and type(cost) is int and d + int(d > 0) <= cost <= max(nq, nc)+1,
              "wrong oracle")
    trials = [12] if name == "stress" else list(range(13))
    check(len(rows) == len(trials)*len(arms), "incomplete trials")
    result = sha(encode(h["oracle"]))
    total = h["setup"]
    for pos, row in enumerate(rows):
        t, j = divmod(pos, len(arms))
        trial = trials[t]
        offset = (trial-2)//2 if 2 <= trial < 12 else 0
        order = arms[offset:] + arms[:offset]
        arm = order[~j if trial % 2 else j]
        times = row["elapsed"]
        check(row["arm"] == arm and row["trial"] == trial and row["results_sha256"] == result
              and len(times) == (4 if name == "reuse" else 1) and all(map(positive, times))
              and all(a < b for a, b in zip(times, times[1:])), "trial order, results or time")
        total += times[-1]
        check(len(row["traces"]) == (len(inputs) if trial == 12 else 0), "missing trace")
        stages = sum(trace(inputs[i], arm, i, h["oracle"][i][1], e, b)
                     for i, (e, b) in enumerate(row["traces"]))
        check(stages <= times[-1], "invalid stage time")
    return total


def vectors(runs):
    # Pin deterministic screen diagnostics and exact results, not clocks or capacities.
    return sha(encode([[run["rows"][0]["oracle"],
                        [[{k: v for k, v in e.items() if not k.endswith(("_ns", "_bytes"))},
                          b["route"]] for row in run["rows"][1:] for e, b in row["traces"]]]
                       for run in runs]))


def smoke(out):
    wk.fresh(out)
    meta = p3.prepare(out, schema=SCHEMA, extra=["tools/wk_long_screen.py",
                                                "tools/test_wk_long_screen.py"], **CONFIG)
    header(meta, SCHEMA)
    runs = []
    for cmd in JOBS:
        name, = cmd
        with tempfile.TemporaryFile(dir=out) as f:
            f.write(payload(name))
            f.seek(0)
            run = wk.launch(out, cmd, compact, invocation=[out/"worker", *ARGS], stdin=f)
        audit(meta, name, run)
        runs.append(run)
        print("Checked", name, len(pairs(name)), "inputs", flush=True)
    check(vectors(runs) == VECTORS, "changed score or screen vectors")
    wk.save_records(out, [meta, *runs])


def replay(path, save=None):
    data, meta, runs = wk.load_records(path, JOBS, SCHEMA, compact, verify=header)
    for (name,), run in zip(JOBS, runs):
        audit(meta, name, run)
    check(vectors(runs) == VECTORS, "changed score or screen vectors")
    if save:
        with save.open("xb") as f:
            f.write(data)
    return runs


def counts(inputs, costs, traces):
    outcomes = Counter()
    for pair, (_, cost), (e, b) in zip(inputs, costs, traces):
        outcomes[b["route"]] += 1
        decision = e["decision"]
        if not decision:
            if not eligible(pair):
                outcomes["outside_band"] += 1
        elif decision in ("attempt", "skip"):
            outcomes[decision] += 1
            exhausted = cost - abs(len(pair[1]) - len(pair[2])) > 640
            if (decision == "skip") != exhausted:
                outcomes["wrong_prediction"] += 1
        else:
            outcomes["ambiguous"] += 1
            outcomes[decision] += 1
    return dict(outcomes)


def report(runs):
    print("Development only; times in ms. Diagnostic counts per ordered workload.")
    for (name,), run in zip(JOBS, runs):
        h, *rows = run["rows"]
        print(name, "setup ns", h["setup"], "peak MiB", run["peak_bytes"]/2**20)
        diag = {r["arm"]: r["traces"] for r in rows if r["trial"] == 12}
        for arm, traces in diag.items():
            print(arm, counts(pairs(name), h["oracle"], traces), "build/scan ms",
                  *(round(sum(e[k] for e, b in traces)/1e6, 5) for k in ("build_ns", "scan_ns")))
        if name == "stress":
            for label, (_, cost), (a, _), (b, _) in zip(
                    STRESS, h["oracle"], diag["unmasked"], diag["masked"]):
                print(label, cost, a["decision"], b)
            continue
        timings = {arm: [r["elapsed"] for r in rows if r["arm"] == arm and 2 <= r["trial"] < 12]
                   for arm in diag}
        for j, n in enumerate(PANELS["reuse"] if name == "reuse" else [len(pairs(name))]):
            print(n, "pairs: arm median p95 pairs/s bases/s")
            bases = sum(len(q)+len(c) for _, q, c in pairs(name)[:n])
            for arm, times in timings.items():
                values = [t[j] for t in times]
                ms = median(values)/1e6
                print(arm, round(ms, 5), round(max(values)/1e6, 5), round(n*1000/ms, 2),
                      round(bases*1000/ms))
            for arm in h["arms"][3:]:
                controls = ARMS[:3] + ([arm[6:]] if arm in REUSE else [])
                for control in controls:
                    trials = [(x[j], y[j]) for x, y in zip(timings[control], timings[arm])]
                    print(control, "/", arm, "median", round(median(x/y for x, y in trials), 4),
                          "saved", round(median(x-y for x, y in trials)/1e6, 5), "wins/losses",
                          sum(20*x > 21*y for x, y in trials), sum(21*x < 20*y for x, y in trials))
        if name == "reuse":
            for arm, times in timings.items():
                warm = [(t[-1]-t[0])/63 for t in times]
                print(arm, "warm ms/query", round(median(warm)/1e6, 5))
                if arm in REUSE:
                    build = diag[arm][0][0]["build_ns"]
                    saving = median((x[-1]-y[-1]+build)/64 for x, y in zip(timings["length"], times))
                    print("estimated queries to repay indexing vs length",
                          ceil(build/saving) if saving > 0 else "none")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("smoke").add_argument("--out", type=Path, required=True)
    read = commands.add_parser("replay")
    read.add_argument("path", type=Path)
    read.add_argument("--save", type=Path)
    args = parser.parse_args()
    if args.command == "smoke":
        smoke(args.out)
    else:
        report(replay(args.path, args.save))
