"""Epic 5 P3: synthetic CPU development trials and offline replay."""
import argparse
from collections import Counter
from functools import lru_cache
import json
from pathlib import Path
import re
import shutil
from statistics import median
import subprocess
import sys
import tempfile
import time

import wk_long as wk
import wk_paths as paths
from wk_long import check, positive, sha


SCHEMA = "wk-long-excess-dev-1"
BUILD = ["cargo", "test", "--locked", "--release", "--features", "wfa2", "--lib",
         "--no-run", "--message-format=json"]
ARGS = ["--exact", "cpu::excess::long::measure", "--ignored", "--nocapture"]
ARMS = "wfa2 old6001 old2000 reduce trim long6001 long2000 cap640 trim640".split()
SEED = paths.SEED + 1
# Shape, longer length, net difference, replacements. The first three
# reproduce pilot IDs 35, 40 and 45. All fixtures are development only.
CASES = [
    ("pilot", 100000, 5000, 0), ("pilot", 100000, 5000, 950),
    ("opposing", 100000, 0, 0), ("plain", 100000, 0, 1000),
    ("plain", 100000, 0, 0),
] + [(shape, 100000, 7000, subs) for shape in ("center", "terminal", "split")
     for subs in (0, 93, 930)] + [
    ("opposing", 100000, 0, 100), ("opposing", 100000, 0, 1000),
    ("unrelated", 100000, 7000, 0),
] + [("center", n, 6001, (n-6001)//1000)
     for n in (13999, 14000, 14001, 25000, 50000, 99999, 100000, 100001)] + [
    ("center", 100000, d, 0)
    for d in (1, 287, 288, 289, 1999, 2000, 2001, 6000, 9999, 10000, 10001)
] + [("center", 100000, 5000, subs) for subs in (638, 639, 640)]

# Each case gets a separate instrumented process, with both orientations.
# Timed panels use forward IDs, not two observations of the same input.
PANELS = {
    "selected": [0, 6, 12],
    "mixed": [0, 3, 6, 2, 12, 4, 1, 18],
}
JOBS = [["trace", str(i)] for i in range(len(CASES))] + [["paired", k] for k in PANELS]
# First checked M5 vectors, including the reducer's certificate decisions.
# Used only after scoring, never for fixture selection or dispatch.
VECTORS = "0d5ade1548147ebef7c736f8084d7d386cfcc6372909e2872bc83f2985db2b61"


@lru_cache(maxsize=None)
def fixture(index, trial=1):
    shape, n, d, subs = CASES[index]
    if shape in ("pilot", "plain", "opposing"):
        gap = 5000 if shape == "opposing" else 0
        return paths.inputs(trial, (subs, d + gap, gap))
    a = paths.background(trial)[:n]
    rng = paths.words(paths.SEED + trial + len(a)*0x9e3779b97f4a7c15)
    a += bytes(paths.DNA[next(rng) % 4] for _ in range(n-len(a)))
    b = bytearray(a)
    if shape == "split":
        del b[3*n//4:3*n//4+d//2]
        del b[n//4:n//4+d//2]
    else:
        cut = n-d if shape == "terminal" else (n-d)//2
        del b[cut:cut+d]
    if shape == "unrelated":
        b[10000:15000] = bytes(paths.DNA[next(rng) % 4] for _ in range(5000))
    positions = list(range(len(b)))
    for i in range(subs):
        j = i + next(rng) % (len(b)-i)
        positions[i], positions[j] = positions[j], positions[i]
        pos = positions[i]
        alt = b[pos]
        while alt == b[pos]:
            alt = paths.DNA[next(rng) % 4]
        b[pos] = alt
    check((len(a), len(b)) == (n, n-d), "fixture lengths")
    return a, bytes(b)


def pairs(cmd):
    mode, name = cmd
    if mode == "trace":
        i = int(name)
        a, b = fixture(i)
        return [(2*i, a, b), (2*i+1, b, a)]
    return [(2*i, *fixture(i)) for i in PANELS[name]]


def payload(cmd):
    return (cmd[0] + "\n").encode() + b"".join(
        b"%d\t%s\t%s\n" % p for p in pairs(cmd))


def patch_bytes(extra=()):
    from run_gap_range import source_patch
    return source_patch(["tools/wk_long.py", "tools/wk_paths.py", "tools/wk_long_excess.py",
                         "tools/test_wk_long_excess.py", "tools/wk_long_confirm.py",
                         "tools/test_wk_long_confirm.py", *extra])


def prepare(out, *, extra=(), schema=SCHEMA, worker=ARGS, seed=SEED, cases=CASES, panels=PANELS,
            build=BUILD, timeout=wk.TIMEOUT):
    from run_gap_range import output
    patch = patch_bytes(extra)
    (out / "source.patch").write_bytes(patch)
    shutil.copyfile(wk.ROOT / "Cargo.lock", out / "Cargo.lock")
    artifacts = map(json.loads, subprocess.check_output(build).splitlines())
    exe, = [r["executable"] for r in artifacts if r.get("executable")
            and r["target"]["name"] == "wavekernel" and r["profile"]["test"]]
    shutil.copy2(exe, out / "worker")
    check(patch_bytes(extra) == patch, "source changed during build")
    return dict(schema=schema, build=build, command=sys.argv, worker=worker, host=wk.host_info(),
                revision=output("git", "rev-parse", "HEAD"), rustc=output("rustc", "-V"),
                started_ns=time.time_ns(), timeout_s=timeout, limit_bytes=wk.LIMIT,
                files={f: sha((out/f).read_bytes()) for f in ("source.patch", "Cargo.lock", "worker")},
                seed=seed, cases=cases, panels=panels)


def header(meta, schema, *, worker=ARGS, seed=SEED, cases=CASES, panels=PANELS, build=BUILD,
           timeout=wk.TIMEOUT):
    check(meta["schema"] == schema and meta["build"] == build and meta["worker"] == worker
          and meta["seed"] == seed and wk.encode(meta["cases"]) == wk.encode(cases)
          and meta["panels"] == panels and meta["timeout_s"] == timeout
          and meta["limit_bytes"] == wk.LIMIT and meta["host"]["os"] and meta["host"]["power"]
          and meta["command"] and meta["rustc"] and positive(meta["started_ns"])
          and re.fullmatch("[0-9a-f]{40}", meta["revision"])
          and set(meta["files"]) == {"source.patch", "Cargo.lock", "worker"}
          and all(map(wk.digest, meta["files"].values())), "bad metadata")


def compact(raw):
    records = [json.loads(line[3:]) for line in raw.read_bytes().splitlines()
               if line.startswith(b"P3 ")]
    check(records, "missing worker output")
    return records


@lru_cache(maxsize=None)
def trimmed(i):
    return trim(*fixture(i))


def trim(a, b):
    left = 0
    while left < len(b) and a[left] == b[left]:
        left += 1
    right = 0
    while right < len(b)-left and a[-1-right] == b[-1-right]:
        right += 1
    return a[left:len(a)-right], b[left:len(b)-right]


def trace_check(arm, pair, cost, t, *, residual_pair=None):
    ident, q, c = pair
    a, b = (q, c) if len(q) >= len(c) else (c, q)
    if arm in ("reduce", "trim", "trim640"):
        a, b = residual_pair if residual_pair is not None else trimmed(ident//2)
    return trace_sizes(arm, ident, len(q), len(c), len(b), a.startswith(b), cost, t)


def trace_sizes(arm, ident, nq, nc, shorter, prefix, cost, t):
    """Replay backend work from lengths, including for non-distributable inputs."""
    n, d = max(nq, nc), abs(nq-nc)
    pre = arm in ("reduce", "trim", "trim640")
    residual = [shorter, shorter+d] if nq < nc else [shorter+d, shorter]
    minimum = 6001 if arm.endswith("6001") else 2000
    ceiling = 14000 if arm.startswith("old") else 100000
    attempt = arm not in ("wfa2", "trim", "reduce") and minimum <= d <= 10000 and n <= ceiling
    capped = arm.endswith("640")
    route = "wfa2"
    size = cells = 0
    if pre and not shorter:
        route, residual = "direct", [0, 0]
    elif arm == "reduce" and t["route"] == "certified":
        check(d >= 50, "invalid certificate")
        route, residual = "certified", [0, 0]
    elif attempt:
        e = cost-d
        bound = min(shorter+1, 640) if capped else shorter+1
        route = "restart" if e > bound else "excess"
        check(capped or route != "restart", "uncapped exhaustion")
        if not prefix:
            size = 24*(d + 2*(bound//2) + 3)
            layers = min(e, bound)
            cells = layers*(d + bound//2 + 1) + layers*layers//4
    wfa = [nq, nc] if route == "restart" else residual if route == "wfa2" else [0, 0]
    check(t["route"] == route and t["residual"] == residual and t["wfa_input"] == wfa,
          f"incorrect route or recovery: {arm}, {ident}")
    check(t["bytes"] == size and t["cells"] == cells, "wrong allocation or work")
    times = [t[k] for k in ("pre_ns", "sweep_ns", "wfa_ns")]
    check(all(type(v) is int and v >= 0 for v in times)
          and (times[1] > 0) == (route in ("excess", "restart"))
          and (times[2] > 0) == (route in ("wfa2", "restart")), "missing stage")
    return sum(times)


def audit(meta, cmd, run, scores):
    budget(run)
    elapsed = audit_panel(meta, run["rows"], scores, cmd[0], pairs(cmd), sha(payload(cmd)),
                          ARMS, cmd[0] == "trace")
    check(elapsed <= run["wall_ns"], "invalid wall time")


def budget(run, timeout=wk.TIMEOUT):
    check(wk.digest(run["raw_sha256"]) and positive(run["peak_bytes"])
          and run["peak_bytes"] <= wk.LIMIT and positive(run["wall_ns"])
          and run["wall_ns"] <= timeout*10**9, "process budget")


def audit_panel(meta, records, scores, mode, inputs, digest, arms, trace):
    h, *rows = records
    check(h["mode"] == mode and h["workers"] == 1 and h["unit"] == "ns"
          and h["rustc"] == meta["rustc"] and h["wfa2"] == "2.3.5"
          and h["arms"] == arms and positive(h["setup"])
          and h["input_sha256"] == digest, "wrong configuration or input")
    check(len(h["oracle"]) == len(inputs), "missing oracle")
    for (ident, a, b), (got, cost) in zip(inputs, h["oracle"]):
        i = ident//2
        shape, n, d, subs = CASES[i]
        upper = d + subs + dict(split=2, opposing=10002, unrelated=5001).get(shape, int(d > 0))
        check(max(len(a), len(b)) == n and abs(len(a)-len(b)) == d
              and got == ident and type(cost) is int and d + int(d > 0) <= cost <= upper
              and scores.setdefault(i, cost) == cost, "oracle disagreement")
        if i < 3 and not mode.startswith("confirm-"):
            check(cost == [5001, 5951, 10002][i], "pilot score")
        if shape == "center" and d == 5000:
            check(cost-d == subs+1, "wrong cap fixture")
    check(len(rows) == (1 if trace else 12)*len(arms), "incomplete trials")
    for pos, row in enumerate(rows):
        trial, j = divmod(pos, len(arms))
        offset = max(0, trial-2)//2
        order = arms[offset:] + arms[:offset]
        arm = order[~j if trial % 2 else j]
        check(row["trial"] == trial and row["arm"] == arm and row["results"] == h["oracle"]
              and positive(row["wall"]), "trial order, result or timing")
        check(len(row["traces"]) == (len(inputs) if trace else 0), "missing or unexpected trace")
        stages = sum(trace_check(arm, p, scores[p[0]//2], t) for p, t in zip(inputs, row["traces"]))
        check(stages <= row["wall"], "invalid stage time")
    return sum(r["wall"] for r in rows) + h["setup"]


def check_vectors(runs):
    vectors = [[r["rows"][0]["oracle"],
                [t["route"] for row in r["rows"][1:] for t in row["traces"]]] for r in runs]
    check(sha(wk.encode(vectors)) == VECTORS, "changed oracle or route vectors")


def smoke(out):
    wk.fresh(out)
    meta = prepare(out)
    header(meta, SCHEMA)
    records, scores = [meta], {}
    for cmd in JOBS:
        with tempfile.TemporaryFile(dir=out) as f:
            f.write(payload(cmd))
            f.seek(0)
            run = wk.launch(out, cmd, compact, invocation=[out/"worker", *ARGS], stdin=f)
        audit(meta, cmd, run, scores)
        records.append(run)
        print("Checked", *cmd, run["rows"][0]["oracle"], flush=True)
    check_vectors(records[1:])
    wk.save_records(out, records)


def replay(path, save=None):
    data, meta, runs = wk.load_records(path, JOBS, SCHEMA, compact, verify=header)
    scores = {}
    for cmd, run in zip(JOBS, runs):
        audit(meta, cmd, run, scores)
    check_vectors(runs)
    if save:
        with save.open("xb") as f:
            f.write(data)
    return runs


def trace_stats(runs, indices, arm):
    stages, routes = [], Counter()
    for i in indices:
        t = runs[i]["rows"][1 + ARMS.index(arm)]["traces"][0]
        routes[t["route"]] += 1
        stages.append(((t["pre_ns"] + t["sweep_ns"] + t["wfa_ns"])/1e6, i))
    longest, case = max(stages)
    return dict(routes), case, round(longest, 5)


def report(runs):
    print("Development only. Trace: case, edits, cost, uncapped bytes/cells, cap route,"
          " inline/uncapped/cap/restart ms (forward)")
    for i, run in enumerate(runs[:len(CASES)]):
        h, *rows = run["rows"]
        t = {r["arm"]: r["traces"][0] for r in rows}
        u, c = t["long2000"], t["cap640"]
        print(i, *CASES[i], h["oracle"][0][1], u["bytes"], u["cells"], c["route"],
              *(round(v/1e6, 5) for v in (t["wfa2"]["wfa_ns"], u["sweep_ns"],
                                         c["sweep_ns"], c["wfa_ns"] if c["route"] == "restart" else 0)))
    for name, run in zip(PANELS, runs[len(CASES):]):
        h, *rows = run["rows"]
        times = {arm: [r["wall"] for r in rows if r["arm"] == arm][2:] for arm in ARMS}
        bases = sum(len(a)+len(b) for _, a, b in pairs(["paired", name]))
        print(name, "setup ns", h["setup"], "peak MiB", run["peak_bytes"]/2**20)
        print("arm median_ms p95_ms pairs/s bases/s diagnostic_routes longest_case stage_sum_ms")
        for arm, values in times.items():
            ms = median(values)/1e6
            print(arm, round(ms, 5), max(values)/1e6, round(len(h["oracle"])*1000/ms, 2),
                  round(bases*1000/ms), *trace_stats(runs, PANELS[name], arm))
        for candidate in ARMS[5:]:
            for control in ARMS[:5] + (["cap640"] if candidate == "trim640" else []):
                trials = list(zip(times[control], times[candidate]))
                ratios = [a/b for a, b in trials]
                print(control, "/", candidate, "median", round(median(ratios), 4),
                      "ms saved", round(median(a-b for a, b in trials)/1e6, 4),
                      "wins/losses", sum(r > 1.05 for r in ratios), sum(r < 1/1.05 for r in ratios))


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
