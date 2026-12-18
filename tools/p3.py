"""Run or replay the unrested Epic 4 CPU development experiment."""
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
from p3_replay import protocol, replay, verify
from run_gap_range import output
from wk29_series import patch, revision, save


def run(out):
    require(ROOT/"runs" in out.resolve().parents and not out.exists(), "need new runs/ directory")
    host = machine()
    require(host["chip"] == "Apple M5" and host["memory_bytes"] == 24*2**30, "expected M5 24 GiB")
    spec, lengths = protocol()
    require(digest(ROOT/"data/maize-gaps/development-mixed.tsv") == spec["sha256"], "mixed bases")
    head, source = revision(), patch()
    build = output("cargo", "test", "--locked", "--release", "--features", "wfa2", "--lib",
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
                 "bench::adaptive::p3::pilot", "--ignored", "--nocapture"],
                stdout=stdout, stderr=stderr, env=dict(os.environ, WK_RESTED="0",
                    WK_P3_PLAN=str(out/"plan.json"), WK_P3_ROUND=name))
        end = time.time_ns()
        save(out/f"{name}.json", dict(name=name, plan=lock, status=result.returncode,
                                      raw=digest(raw), log=digest(log), start_ns=start, end_ns=end,
                                      machine=machine(), before=before, after=telemetry()))
        result.check_returncode()
        header, _, prior = verify(out, plan, lock, name, lengths, prior)
        print(f"Checked {raw}, peak RSS {header['peak_rss_bytes']} bytes", flush=True)
    save(out/"report.json", replay(out))


def summary(report):
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    fields = ("work", "n", "workers", "control", "arm", "round", "trials", "peak_rss_bytes")
    writer.writerow([*fields, "pool_max_bytes_per_worker", "control_ms", "control_p95_ms",
                     "control_pairs_s", "candidate_ms", "candidate_p95_ms", "candidate_pairs_s",
                     "ratio", "saved_ms", "wins", "losses", "tail_regression", "stable", "development"])
    for row in report["rows"]:
        pair = row["paired"]
        stats = [row[arm][k] for arm in ("baseline", "candidate") for k in ("median_ms", "p95_ms", "pairs_s")]
        writer.writerow([*(row[k] for k in fields), max(row["retained_bytes"]),
                         *(round(x, 6) for x in stats), round(pair["ratio"]["median"], 6),
                         pair["saved_ms"], pair["wins"], pair["losses"], row["tail_regression"],
                         row["stable"], row["development"]])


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
