"""Epic 5 P3: freeze without scoring confirmation inputs, launch A/B, or replay."""
import argparse
from collections import Counter
from functools import lru_cache
import json
import os
from pathlib import Path
import re
from statistics import median
import sys
import tempfile
import time

import wk_long as wk
import wk_long_excess as dev
from wk_gap_range import paired, verdict
from wk_long import check, encode, sha


SCHEMA = "wk-long-excess-confirm-1"
ARMS = ["wfa2", "old6001", "old2000", "reduce", "trim", "cap640"]
ROUNDS = ["a", "b"]
REST = 300 * 10**9
PANELS = {"selected": [0, 6, 12], "mixed": [0, 3, 6, 2, 12, 4, 1, 18]}
BACKGROUNDS = {i: 51001+j for j, i in enumerate(PANELS["mixed"])}


@lru_cache(maxsize=None)
def inputs(panel, rehearsal=False):
    return [(2*i, *dev.fixture(i, 1 if rehearsal else BACKGROUNDS[i])) for i in PANELS[panel]]


def block(name, panel):
    mode = f"confirm-{name}-{panel}"
    pairs = inputs(panel, name == "rehearsal")
    data = b"\n".join([mode.encode()] + [b"%d\t%s\t%s" % p for p in pairs])
    return mode, pairs, data


def protocol():
    manifest = [dict(id=i, seed=dev.paths.SEED + BACKGROUNDS[i//2],
                     query=len(a), candidate=len(b), sha256=[sha(a), sha(b)])
                for i, a, b in inputs("mixed")]
    return dict(rounds=ROUNDS, arms=ARMS, panels=PANELS, manifest=manifest, workers=1,
                minimum=2000, maximum=10000, ceiling=100000, cap=640, trim=False,
                restart="intact_wfa2", warmups=2, trials=10, unit="ns", rest_ns=REST,
                order="rotate left every two measured trials; reverse odd trials",
                rule="control/cap640 > 1.05 in >=8/10 per control per round per panel")


def conditions(host):
    power = host["power"]
    check(host["chip"] == "Apple M5" and host["memory_bytes"] == 24*2**30
          and power["power_source"] == "Now drawing from 'AC Power'"
          and re.search(r"(?m)^\s*lowpowermode\s+0\s*$",
                        power["power_settings"].partition("AC Power:")[2]),
          "require 24 GiB M5 on AC with low power off")


def awake_ns():
    # macOS Python 3.9 subtracts a process-local origin from monotonic_ns().
    # Kernel uptime shares a boot origin across launches and excludes sleep.
    return time.clock_gettime_ns(time.CLOCK_UPTIME_RAW)


def header(plan, schema=SCHEMA):
    dev.header(dict(plan, seed=plan["rehearsal_seed"]), schema)
    conditions(plan["host"])
    check(plan["protocol"] == protocol() and wk.digest(plan["rehearsal_sha256"])
          and plan["frozen_ns"] >= plan["started_ns"] and wk.positive(plan["awake_ns"]),
          "changed confirmation plan")


def verify_worker(plan, name, run, scores):
    dev.budget(run)
    rows = run["rows"]
    elapsed, panels = 0, {}
    for panel, arms, trace in [("selected", ARMS, False), ("mixed", ARMS, False),
                               ("mixed", ["cap640"], True)]:
        mode, pairs, data = block(name, panel)
        count = 1 + len(arms)*(1 if trace else 12)
        check(len(rows) >= count, "incomplete worker records")
        part, rows = rows[:count], rows[count:]
        elapsed += dev.audit_panel(plan, part, scores, mode, pairs, sha(data), arms, trace)
        if trace:
            routes = {i: t["route"] for (i, _, _), t in zip(pairs, part[1]["traces"])}
            for key, result in panels.items():
                result["routes"] = dict(Counter(routes[2*i] for i in PANELS[key]))
            continue
        times = {a: [r["wall"] for r in part[1:] if r["arm"] == a and r["trial"] >= 2]
                 for a in ARMS}
        bases = sum(len(a)+len(b) for _, a, b in pairs)
        panels[panel] = dict(
            setup_ns=part[0]["setup"],
            timing={a: dict(median_ms=median(xs)/1e6, p95_ms=max(xs)/1e6,
                            pairs_s=len(pairs)*1e9/median(xs), bases_s=bases*1e9/median(xs))
                    for a, xs in times.items()},
            comparisons={a: paired(times[a], times["cap640"]) for a in ARMS[:-1]})
    check(not rows and elapsed <= run["wall_ns"], "extra records or impossible timing")
    return panels


def execute(out, name):
    with tempfile.TemporaryFile(dir=out) as f:
        f.write(b"\n\n".join(block(name, panel)[2] for panel in PANELS))
        f.seek(0)
        return wk.launch(out, [name], dev.compact, invocation=[out/"worker", *dev.ARGS], stdin=f)


def freeze(out, save):
    wk.fresh(out)
    plan = dev.prepare(out)
    conditions(plan["host"])
    # Exercise the exact worker and schedule on the old development pairs only.
    rehearsal = execute(out, "rehearsal")
    verify_worker(plan, "rehearsal", rehearsal, {})
    plan.update(schema=SCHEMA, protocol=protocol(), rehearsal_seed=plan.pop("seed"),
                rehearsal_sha256=rehearsal["raw_sha256"],
                frozen_ns=time.time_ns(), awake_ns=awake_ns())
    header(plan)
    save_plan(out, plan, save)


def save_plan(out, plan, save):
    data = encode(plan)
    (out/"plan.json").write_bytes(data)
    (out/"plan.sha256").write_text(sha(data))
    if save:
        with save.open("xb") as f:
            f.write(data + b"\n")
    print("Frozen", sha(data), "earliest A", time.ctime((plan["frozen_ns"]+REST)/1e9))


def verify_round(plan, name, run, previous, scores, *, verify=verify_worker):
    check(run["round"] == name and run["plan"] == sha(encode(plan))
          and run["rested"] is True and run["command"] and run["before"] == run["after"] == plan["host"]
          and run["start_ns"] >= previous[0] + REST and run["start_awake_ns"] >= previous[1] + REST
          and run["end_ns"] >= run["start_ns"] + run["wall_ns"]
          and run["end_awake_ns"] >= run["start_awake_ns"] + run["wall_ns"],
          "wrong round, plan, power or awake rest interval")
    return verify(plan, name, run, scores)


def launch(out, name, *, validate=header, verify=verify_worker, run_worker=execute,
           compact=dev.compact, extra=()):
    from run_gap_range import output
    check(os.environ.get("WK_RESTED") == "1", "operator must confirm five awake idle minutes")
    data = (out/"plan.json").read_bytes()
    plan = json.loads(data)
    validate(plan)
    check(sha(data) == (out/"plan.sha256").read_text()
          and all(sha((out/f).read_bytes()) == digest for f, digest in plan["files"].items())
          and sha((out/"rehearsal.jsonl").read_bytes()) == plan["rehearsal_sha256"]
          and output("git", "rev-parse", "HEAD") == plan["revision"]
          and dev.patch_bytes(extra) == (out/"source.patch").read_bytes(), "changed freeze or checkout")
    previous = plan["frozen_ns"], plan["awake_ns"]
    scores, records = {}, [plan]
    if name == "b":
        first = json.loads((out/"a.json").read_bytes())
        verify_round(plan, "a", first, previous, scores, verify=verify)
        check(sha((out/"a.jsonl").read_bytes()) == first["raw_sha256"]
              and compact(out/"a.jsonl") == first["rows"] and not (out/"a.log").read_bytes(),
              "changed A evidence")
        records.append(first)
        previous = first["end_ns"], first["end_awake_ns"]
    check(not any((out/f"{n}.jsonl").exists() for n in ROUNDS[ROUNDS.index(name):]),
          "round already opened")
    before = wk.host_info()
    check(before == plan["host"], "host or power drift")
    start, awake = time.time_ns(), awake_ns()
    check(start >= previous[0]+REST and awake >= previous[1]+REST, "less than five minutes rested")
    run = run_worker(out, name)
    run.update(round=name, plan=sha(data), rested=True, command=sys.argv, before=before,
               after=wk.host_info(), start_ns=start, start_awake_ns=awake,
               end_ns=time.time_ns(), end_awake_ns=awake_ns())
    verify_round(plan, name, run, previous, scores, verify=verify)
    with (out/f"{name}.json").open("xb") as f:
        f.write(encode(run))
    if name == "b":
        wk.save_records(out, [*records, run])
        print("Both rounds checked; replay for decisions")
    else:
        print("Checked A; earliest B", time.ctime((run["end_ns"]+REST)/1e9))


def replay(path, save=None):
    data, plan, runs = wk.load_records(path, [[n] for n in ROUNDS], SCHEMA, dev.compact, verify=header)
    previous = plan["frozen_ns"], plan["awake_ns"]
    scores, reports = {}, {}
    for name, run in zip(ROUNDS, runs):
        panels = verify_round(plan, name, run, previous, scores)
        reports[name] = dict(peak_mib=run["peak_bytes"]/2**20, panels=panels)
        previous = run["end_ns"], run["end_awake_ns"]
    decisions = {}
    for panel in PANELS:
        controls = {a: verdict([r["panels"][panel]["comparisons"][a] for r in reports.values()])
                    for a in ARMS[:-1]}
        decisions[panel] = dict(controls=controls, confirmed=all(v == "win" for v in controls.values()))
    if save:
        with save.open("xb") as f:
            f.write(data)
    return dict(decisions=decisions, rounds=reports, scores=scores)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for action in ("freeze", "launch", "replay"):
        cmd = commands.add_parser(action)
        cmd.add_argument("path", type=Path)
        if action == "launch":
            cmd.add_argument("round", choices=ROUNDS)
        else:
            cmd.add_argument("--save", type=Path)
    args = parser.parse_args()
    if args.command == "freeze":
        freeze(args.path, args.save)
    elif args.command == "launch":
        launch(args.path, args.round)
    else:
        print(json.dumps(replay(args.path, args.save), indent=2))
