"""Epic 4 P1: development rehearsal, score-free freeze, one rested launch or offline replay."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

import p1_panel
from maize_panel import ROOT, digest, require
from p1_replay import REST, conditions, protocol, read_plan, replay, verify, workloads
from run_gap_range import output, source_patch
from wk29_series import power, revision, save


def patch():
    return source_patch(["tools", "tests", "testdata/golden/p1-gaps"])


def machine():
    return dict(chip=output("sysctl", "-n", "machdep.cpu.brand_string"),
                model=output("sysctl", "-n", "hw.model"),
                memory_bytes=int(output("sysctl", "-n", "hw.memsize")),
                os=output("sw_vers", "-buildVersion"))


def telemetry():
    return dict(power=power(), pressure=output("memory_pressure", "-Q"))


def unchanged(out, plan):
    require(revision() == plan["revision"] and patch() == (out/"source.patch").read_bytes()
            and machine() == plan["machine"], "changed checkout or host")


def prepare(out, development=None):
    require((ROOT/"runs") in out.resolve().parents and not out.exists(), "need new directory under runs/")
    mode = "confirmation" if development else "development"
    specs, _ = workloads(mode, with_data=True)
    head, diff = revision(), patch()
    if development:
        dev, _, _ = read_plan(development)
        require(dev["mode"] == "development", "need development rehearsal")
        unchanged(development, dev)
        replay(development)
        exe = development/"wk_gap_range"
        require(not (p1_panel.DATA/"consumed.json").exists(), "P1 already opened")
    else:
        subprocess.run(["cargo", "build", "--locked", "--release", "--features", "wfa2",
                        "--example", "wk_gap_range"], check=True)
        target = json.loads(output("cargo", "metadata", "--no-deps", "--format-version", "1"))
        exe = Path(target["target_directory"])/"release/examples/wk_gap_range"
    out.mkdir(parents=True)
    shutil.copy2(exe, out/"wk_gap_range")
    (out/"source.patch").write_bytes(diff)
    plan = dict(**protocol(mode, specs), revision=head, patch=digest(out/"source.patch"),
                binary=digest(out/"wk_gap_range"), rustc=output("rustc", "-V"), machine=machine(),
                prepared_ns=time.time_ns())
    unchanged(out, plan)
    if development:
        require(plan["binary"] == dev["binary"] and plan["rustc"] == dev["rustc"], "untested binary")
        plan["rehearsal"] = digest(development/"plan.json")
    save(out/"plan.json", plan)
    (out/"plan.sha256").write_text(digest(out/"plan.json")+"\n")
    print("Frozen:", read_plan(out)[2], flush=True)


def launch(out, name, fresh):
    plan, sizes, lock = read_plan(out)
    require((plan["mode"] == "confirmation") == fresh, "incorrect launch mode")
    if fresh:
        require(os.getenv("WK_RESTED") == "1", "operator must confirm five awake idle minutes")
    unchanged(out, plan)
    index = plan["rounds"].index(name)
    require(not any((out/f"{n}.jsonl").exists() for n in plan["rounds"][index:]), "already launched")
    _, _, _, previous = verify(out, plan, sizes, lock, plan["rounds"][:index])
    before = telemetry()
    conditions(before, fresh)
    start = time.time_ns()
    require(not fresh or start >= previous + REST, "less than five minutes since freeze/last run")
    if fresh:
        marker = p1_panel.DATA/"consumed.json"
        if name == "a":
            save(marker, dict(plan=lock, start_ns=start))
        else:
            require(json.loads(marker.read_text())["plan"] == lock, "wrong consumption ledger")
    raw, log = out/f"{name}.jsonl", out/f"{name}.log"
    with raw.open("xb") as f, log.open("xb") as err:
        result = subprocess.run(["/usr/bin/time", "-l", str((out/"wk_gap_range").resolve()),
                                 "--p1", str(out/"plan.json"), name], stdout=f, stderr=err)
    end = time.time_ns()
    save(out/f"{name}.json", dict(name=name, plan=lock, rested=fresh, start_ns=start, end_ns=end,
                                 status=result.returncode, raw=digest(raw), log=digest(log),
                                 before=before, after=telemetry(), machine=machine()))
    verify(out, plan, sizes, lock, plan["rounds"][:index+1])
    print(f"Checked {raw}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("dev", "prepare", "launch", "replay"):
        cmd = commands.add_parser(name)
        cmd.add_argument("out", type=Path)
        if name == "prepare":
            cmd.add_argument("--development", type=Path, required=True)
        if name == "launch":
            cmd.add_argument("round", choices=("a", "b"))
    args = parser.parse_args()
    if args.command == "dev":
        prepare(args.out)
        for name in ("a", "b", "trace"):
            launch(args.out, name, False)
    elif args.command == "prepare":
        prepare(args.out, args.development)
    elif args.command == "launch":
        launch(args.out, args.round, True)
    else:
        print(json.dumps(replay(args.out), indent=2, allow_nan=False))
