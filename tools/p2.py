"""Run the unrested Epic 4 Metal scaling pilot or replay its two processes offline."""
import argparse
import csv
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

from maize_panel import ROOT, digest, require
from p1 import machine, telemetry
from p1_replay import conditions
from p2_replay import protocol, replay, verify
from run_gap_range import output
from wk29_series import patch, revision, save


def run(out):
    require(ROOT/"runs" in out.resolve().parents and not out.exists(), "need new runs/ directory")
    host = machine()
    require(host["chip"] == "Apple M5" and host["memory_bytes"] == 24*2**30, "expected M5 24 GiB")
    spec = protocol()
    head, source = revision(), patch()
    build = output("cargo", "test", "--locked", "--release", "--all-features", "--lib",
                   "--no-run", "--message-format=json")
    exe, = [r["executable"] for r in map(json.loads, build.splitlines()) if r.get("executable")]
    out.mkdir(parents=True)
    shutil.copy2(exe, out/"pilot")
    (out/"source.patch").write_bytes(source)
    plan = dict(**spec, revision=head, machine=host, patch=digest(out/"source.patch"),
                binary=digest(out/"pilot"), rustc=output("rustc", "-V"), prepared_ns=time.time_ns())
    save(out/"plan.json", plan)
    lock = digest(out/"plan.json")
    (out/"plan.sha256").write_text(lock+"\n")
    print("Frozen development plan:", lock, flush=True)
    prior = plan["prepared_ns"]
    for name in plan["rounds"]:
        require(revision() == head and patch() == source and digest(out/"pilot") == plan["binary"]
                and digest(out/"plan.json") == lock and machine() == host, "changed checkout or build")
        before = telemetry()
        conditions(before, True)
        raw, log = out/f"{name}.txt", out/f"{name}.log"
        start = time.time_ns()
        with raw.open("xb") as stdout, log.open("xb") as stderr:
            result = subprocess.run(
                ["/usr/bin/time", "-l", str((out/"pilot").resolve()), "--exact",
                 "gpu::excess::scaling::tiled_scaling", "--ignored", "--nocapture"],
                stdout=stdout, stderr=stderr, env=dict(os.environ, WK_P2_PLAN=str(out/"plan.json")))
        end = time.time_ns()
        save(out/f"{name}.json", dict(name=name, plan=lock, status=result.returncode,
                                      raw=digest(raw), log=digest(log), start_ns=start, end_ns=end,
                                      machine=machine(), before=before, after=telemetry()))
        result.check_returncode()
        header, _, prior = verify(out, plan, lock, name, prior)
        print(f"Checked {raw}, peak RSS {header['peak_rss_bytes']} bytes", flush=True)
    save(out/"report.json", replay(out))


def summary(report):
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    fields = ("n", "query_longer", "median_short", "median_d", "median_e", "max_e", "tiles",
              "longest_tiles", "dispatches", "retries", "scratch_required", "scratch_traffic_bytes")
    writer.writerow(["case", "round", "workers", "trials", *fields, "retained_scratch",
                     "peak_rss_bytes", "cpu_ms", "cpu_p95_ms", "cpu_pairs_s", "metal_ms",
                     "metal_p95_ms", "metal_pairs_s", "recovery_ms", "ratio", "saved_ms",
                     "wins", "losses", "development"])
    for name, cell in report["cells"].items():
        for label, launch, r in zip("ab", report["launches"], cell["rounds"]):
            p = r["paired"]
            values = [r[arm][k] for arm in ("cpu", "metal") for k in ("median_ms", "p95_ms", "pairs_s")]
            writer.writerow([name, label, launch["workers"], 10, *(cell["model"][k] for k in fields),
                             cell["retained"]["scratch"], launch["peak_rss_bytes"],
                             *(round(x, 6) for x in values), r["recovery_ms"], round(p["ratio"]["median"], 6),
                             p["saved_ms"], p["wins"], p["losses"], cell["pilot"]])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("dev", "replay", "tsv"))
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    if args.command == "dev":
        run(args.out)
    elif args.command == "tsv":
        summary(replay(args.out))
    else:
        print(json.dumps(replay(args.out), indent=2, allow_nan=False))
