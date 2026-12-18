"""Freeze, launch and replay the two operator-rested Epic 5 P4 rounds."""
import argparse
from functools import lru_cache
import json
from pathlib import Path
from statistics import median
import tempfile
import time

import wk_long as wk
import wk_long_confirm as guard
import wk_long_screen as screen
from wk_gap_range import paired, verdict
from wk_long import check, encode, sha


SCHEMA = "wk-long-screen-confirm-1"
EXTRA = ["tools/wk_long_screen.py", "tools/test_wk_long_screen.py",
         "tools/wk_long_screen_confirm.py", "tools/test_wk_long_screen_confirm.py"]
SEED = screen.paths.SEED + 61001
PANELS = {"clean": [0], "mixed": screen.PANELS["mixed"],
          "low_miss": [0, 3, 6, 2, 12, 4, "gap95"], "reuse": [1, 4, 16, 64]}
CONFIG = dict(screen.CONFIG, panels=PANELS, seed=SEED)
CONTROLS = ["plain", "length", "reduction"]
CANDIDATE = "unmasked"


def arms(panel):
    return CONTROLS + [CANDIDATE] + (["reuse_unmasked"] if panel == "reuse" else [])


@lru_cache(maxsize=None)
def inputs(panel, rehearsal=False):
    """Disjoint panel backgrounds. The rehearsal never uses confirmation seeds."""
    if panel == "reuse":
        seed = screen.SEED if rehearsal else SEED + 1000
        return [(1000-3*i, bytes(q), c) for i in range(64)
                for q, c in [screen.repeated(i, seed)]]
    result = []
    for i, case in enumerate(PANELS[panel]):
        trial = 1 if rehearsal else SEED - screen.paths.SEED + 10*list(PANELS).index(panel) + i
        q, c = (screen.paths.inputs(trial, (95, 5000, 0)) if case == "gap95"
                else screen.p3.fixture(case, trial))
        result.append((1000-3*i, q, c))
    return result


def block(name, panel):
    mode = f"confirm-{name}-{panel}"
    pairs = inputs(panel, name == "rehearsal")
    data = b"\n".join([mode.encode()] + [b"%d\t%s\t%s" % p for p in pairs])
    return mode, pairs, data


def protocol():
    manifest = {}
    for j, panel in enumerate(PANELS):
        rows = []
        for i, (ident, q, c) in enumerate(inputs(panel)):
            seed = SEED + (1000 if panel == "reuse" else 10*j+i)
            rows.append(dict(id=ident, seed=seed, query=len(q), candidate=len(c),
                             edit_seed=seed+100+i if panel == "reuse" else None,
                             sha256=[sha(q), sha(c)]))
        manifest[panel] = rows
    return dict(rounds=guard.ROUNDS, order=list(PANELS), manifest=manifest,
                arms={p: arms(p) for p in PANELS}, candidate=CANDIDATE, controls=CONTROLS,
                minimum=2000, maximum=10000, ceiling=100000, cap=640,
                fallback="cap640 on ambiguity; intact WFA2 on skip or exhaustion",
                workers=1, warmups=2, trials=10, unit="ns", rest_ns=guard.REST,
                schedule="rotate left every two measured trials; reverse odd trials",
                rule="control/unmasked > 1.05 in >=8/10 per control per round per panel",
                reuse="decision at 64; earlier prefixes and caching vs rebuild secondary")


def header(plan, schema=SCHEMA):
    screen.p3.header(plan, schema, **CONFIG)
    guard.conditions(plan["host"])
    check(plan["protocol"] == protocol() and wk.digest(plan["rehearsal_sha256"])
          and plan["frozen_ns"] >= plan["started_ns"] and wk.positive(plan["awake_ns"]),
          "changed P4 confirmation plan")


def summary(panel, pairs, h, rows):
    times = {a: [r["elapsed"] for r in rows if r["arm"] == a and 2 <= r["trial"] < 12]
             for a in arms(panel)}
    trace = {r["arm"]: r["traces"] for r in rows if r["trial"] == 12}
    prefixes = {}
    for j, n in enumerate(PANELS["reuse"] if panel == "reuse" else [len(pairs)]):
        bases = sum(len(q)+len(c) for _, q, c in pairs[:n])
        ns = {a: [t[j] for t in trials] for a, trials in times.items()}
        timing = {a: dict(median_ms=median(xs)/1e6, p95_ms=max(xs)/1e6,
                          pairs_s=n*1e9/median(xs), bases_s=bases*1e9/median(xs))
                  for a, xs in ns.items()}
        comparisons = {a: paired(ns[a], ns[CANDIDATE]) for a in CONTROLS}
        if panel == "reuse":
            comparisons["rebuild_vs_cache"] = paired(ns[CANDIDATE], ns["reuse_unmasked"])
        prefixes[n] = dict(timing=timing, comparisons=comparisons)
    result = dict(setup_ns=h["setup"], prefixes=prefixes,
                  routes={a: screen.counts(pairs, h["oracle"], t) for a, t in trace.items()},
                  build_ms={a: sum(e["build_ns"] for e, _ in t)/1e6 for a, t in trace.items()},
                  scan_ms={a: sum(e["scan_ns"] for e, _ in t)/1e6 for a, t in trace.items()})
    if panel == "reuse":
        result["warm_ms"] = {a: median((t[-1]-t[0])/63 for t in ts)/1e6 for a, ts in times.items()}
    return result


def verify_worker(plan, name, run, vectors):
    screen.p3.budget(run)
    rows = run["rows"]
    elapsed, results = 0, {}
    for panel in PANELS:
        mode, pairs, data = block(name, panel)
        size = 1 + 13*len(arms(panel))
        check(len(rows) >= size, "incomplete P4 panel")
        part, rows = rows[:size], rows[size:]
        elapsed += screen.audit_panel(plan, panel, part, pairs, arms(panel), mode, sha(data))
        digest = screen.vectors([dict(rows=part)])
        check(vectors.setdefault(panel, digest) == digest, "score or screen drift across rounds")
        results[panel] = summary(panel, pairs, part[0], part[1:])
    check(not rows and elapsed <= run["wall_ns"], "extra records or impossible process time")
    return results


def execute(out, name):
    with tempfile.TemporaryFile(dir=out) as f:
        f.write(b"\n\n".join(block(name, p)[2] for p in PANELS))
        f.seek(0)
        return wk.launch(out, [name], screen.compact, invocation=[out/"worker", *screen.ARGS], stdin=f)


def freeze(out, save=None):
    wk.fresh(out)
    plan = screen.p3.prepare(out, extra=EXTRA, schema=SCHEMA, **CONFIG)
    guard.conditions(plan["host"])
    rehearsal = execute(out, "rehearsal")
    verify_worker(plan, "rehearsal", rehearsal, {})
    plan.update(protocol=protocol(), rehearsal_sha256=rehearsal["raw_sha256"],
                frozen_ns=time.time_ns(), awake_ns=guard.awake_ns())
    header(plan)
    guard.save_plan(out, plan, save)


def launch(out, name):
    guard.launch(out, name, validate=header, verify=verify_worker, run_worker=execute,
                 compact=screen.compact, extra=EXTRA)


def replay(path, save=None):
    data, plan, runs = wk.load_records(path, [[n] for n in guard.ROUNDS], SCHEMA,
                                       screen.compact, verify=header)
    previous = plan["frozen_ns"], plan["awake_ns"]
    vectors, reports = {}, {}
    for name, run in zip(guard.ROUNDS, runs):
        panels = guard.verify_round(plan, name, run, previous, vectors, verify=verify_worker)
        reports[name] = dict(peak_mib=run["peak_bytes"]/2**20, panels=panels)
        previous = run["end_ns"], run["end_awake_ns"]
    decisions = {}
    for panel in PANELS:
        n = len(inputs(panel))
        trials = [r["panels"][panel]["prefixes"][n]["comparisons"] for r in reports.values()]
        controls = {a: verdict([t[a] for t in trials]) for a in trials[0]}
        decisions[panel] = dict(comparisons=controls, confirmed=all(controls[a] == "win" for a in CONTROLS))
    if save:
        with save.open("xb") as f:
            f.write(data)
    return dict(decisions=decisions, rounds=reports)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for action in ("freeze", "launch", "replay"):
        cmd = commands.add_parser(action)
        cmd.add_argument("path", type=Path)
        if action == "launch":
            cmd.add_argument("round", choices=guard.ROUNDS)
        else:
            cmd.add_argument("--save", type=Path)
    args = parser.parse_args()
    if args.command == "freeze":
        freeze(args.path, args.save)
    elif args.command == "launch":
        launch(args.path, args.round)
    else:
        print(json.dumps(replay(args.path, args.save), indent=2))
