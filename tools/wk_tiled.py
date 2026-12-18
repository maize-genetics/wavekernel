"""M5 P4: capture or replay two unrested, target-only development processes."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
from statistics import median
import subprocess

from run_gap_range import output
from wk29_series import patch, power, revision, save, sha
from wk_controls import EVIDENCE, check, load
from wk_excess import peak_rss
from wk_gap_range import order, paired, verdict
from wk_prescreen import metadata
from wk_work_order import ORACLE, distribution


PANELS = {"mixed": ([35, 1, 8], ORACLE),
          "gap_6001_10000": ([64], "c66382ce48cd67eb533fdee3b446ce6d21eab13392e651b549b09b3ff2a07550")}
ARMS = ["cpu", "metal"]
CAP, LANES = 640, 256


def inputs():
    info, sizes = metadata("development")
    archive = load(EVIDENCE/"length-matched-dev.jsonl.gz")
    panels = {}
    for cell, (counts, digest) in PANELS.items():
        record, = [r for r in archive if r["type"] == "workload"
                   and r["work"]["gaps"] == dict(cell=cell, evaluation=False)]
        costs = record["optimal_costs"]
        check(hashlib.sha256(json.dumps(costs).encode()).hexdigest() == digest
              and len(sizes[cell]) == len(costs) == info[cell]["n"]
              and record["checksum"] == info[cell]["sha256"], "changed development oracle")
        jobs = [[i, a, b, costs[i]] for i, (a, b) in enumerate(sizes[cell])
                if 6001 <= abs(a-b) <= 10000 and max(a, b) <= 14000]
        check(len(jobs) == counts[0], "changed target set")
        panels[cell] = dict(type="panel", cell=cell, checksum=record["checksum"],
                            scores=[[i, cost] for i, _, _, cost in jobs]), jobs
    return panels


def model(jobs):
    # The pilot checks the intact inputs for prefix shortcuts before timing.
    rows, layers = [], 0
    for i, a, b, cost in jobs:
        d = abs(a-b)
        e = cost-d
        check(1 <= e <= CAP and min(a, b) >= CAP, "unexpected cap")
        widths = [d + 1 + CAP//2 + t//2 for t in range(1, e+1)]
        rows.append([i, a, b, cost, sum(widths), sum((x+LANES-1)//LANES for x in widths)])
        layers += e
    n = len(jobs)
    cells, tiles = sum(r[4] for r in rows), sum(r[5] for r in rows)
    bases = 4*((sum(a+b for _, a, b, _ in jobs)+15)//16)
    return dict(rows=rows, layers=layers, cells=cells, tiles=tiles,
                longest_tiles=max(r[5] for r in rows), scan_barriers=10*tiles,
                storage_barriers=n+layers, uniform_loads=2*n+layers,
                scratch_bytes=298004*n, scratch_traffic_bytes=298004*n+24*cells,
                bases_bytes=bases, descriptor_bytes=20*n, staging_payload_bytes=20*n+bases,
                result_bytes=12*n, readback_bytes=12*n)


def audit(records, panels):
    check(len(records) == 99, "incomplete or extra trial data")
    header, *rest = records
    check(header["type"] == "p4" and header["profile"] == "release" and header["session"] > 0
          and header["adapter"] == "Apple M5" and header["workers"] == 10
          and header["cap"] == CAP and header["lanes"] == LANES
          and header["warmups"] == 2 and header["trials"] == 10
          and header["scratch_per_pair"] == 298004 and header["workgroup_bytes"] == 2112
          and header["limits"] == dict(storage=16384, buffer=2**28, binding=2**27,
                                       x=256, invocations=256, groups=65535)
          and set(header["cold_ns"]) == {"single", "pool", "metal"}
          and all(x > 0 for x in header["cold_ns"].values()), "changed P4 configuration")
    rows = iter(rest)
    times = {}
    for cell, (counts, _) in PANELS.items():
        check(next(rows) == panels[cell][0], "changed panel, order or scores")
        for n in counts:
            samples = {arm: [] for arm in ARMS}
            for repeat in range(12):
                for arm in order(repeat, ARMS):
                    row = next(rows)
                    ns = row["elapsed_ns"]
                    check(type(ns) is int and ns > 0 and row == dict(
                        type="call", n=n, repeat=repeat, arm=arm, elapsed_ns=ns,
                        misses=[], verified=True), "wrong time, order, miss or parity")
                    if repeat >= 2:
                        samples[arm].append(ns)
            times[n] = {k: dict(**distribution(xs), pairs_s=median(n*1e9/t for t in xs))
                        for k, xs in samples.items()}
            times[n]["paired"] = paired(samples["cpu"], samples["metal"])
    return times


def read_test(path):
    lines = path.read_text().splitlines()
    check(any(s.startswith("test result: ok. 1 passed;") for s in lines), "missing passing test")
    return [json.loads(s) for s in lines if s.startswith("{")]


def replay(out):
    manifest = json.loads((out/"manifest.json").read_text())
    for name, digest in manifest["files"].items():
        check(sha(out/name) == digest, f"changed {name}")
    check(set(manifest["files"]) == {"source.patch", "pilot", "host.txt", "host.log",
                                     "a.txt", "a.log", "b.txt", "b.log"}, "incomplete archive")
    panels = inputs()
    host, = read_test(out/"host.txt")
    expected = model(panels["mixed"][1])
    check(host == dict(checksum=panels["mixed"][0]["checksum"], cap=CAP, lanes=LANES,
                       rows=expected["rows"]), "scalar/tile model mismatch")
    launches, trials = [], []
    for name in ("a", "b"):
        path = out/f"{name}.txt"
        records = read_test(path)
        trials.append(audit(records, panels))
        rss = peak_rss(path)
        check(0 < rss <= 2**30, "RSS over budget")
        launches.append(dict(**records[0], peak_rss_bytes=rss))
    def config(h):
        return {k: v for k, v in h.items() if k not in ("cold_ns", "session", "peak_rss_bytes")}
    check(config(launches[0]) == config(launches[1])
          and launches[0]["session"] < launches[1]["session"], "changed build or repeated round")
    cells = {}
    for cell, (counts, _) in PANELS.items():
        panel, jobs = panels[cell]
        for n in counts:
            rounds = [t[n] for t in trials]
            cells[n] = dict(cell=cell, checksum=panel["checksum"], model=model(jobs[:n]),
                            completed=n, recovered=0, rounds=rounds,
                            pilot=verdict([r["paired"] for r in rounds]))
    return dict(manifest=manifest, launches=launches, cells=cells, parity_errors=0)


def run(out):
    chip = output("sysctl", "-n", "machdep.cpu.brand_string")
    check(chip == "Apple M5", "expected local M5")
    out.mkdir(parents=True, exist_ok=False)
    head, source, settings = revision(), patch(), power()
    (out/"source.patch").write_bytes(source)
    build = output("cargo", "test", "--locked", "--release", "--all-features", "--lib",
                   "--no-run", "--message-format=json")
    exe, = [r["executable"] for r in map(json.loads, build.splitlines()) if r.get("executable")]
    shutil.copy2(exe, out/"pilot")
    binary = sha(out/"pilot")
    for name, test in [("host", "cpu::excess::tiled::tiled_development"),
                       ("a", "gpu::excess::pilot::tiled_pilot"),
                       ("b", "gpu::excess::pilot::tiled_pilot")]:
        check(revision() == head and patch() == source and power() == settings
              and sha(out/"pilot") == binary, "changed revision, release or power")
        with (out/f"{name}.txt").open("xb") as f, (out/f"{name}.log").open("xb") as err:
            subprocess.run(["/usr/bin/time", "-l", str((out/"pilot").resolve()), "--exact",
                            test, "--ignored", "--nocapture"], stdout=f, stderr=err, check=True)
        check(power() == settings, "changed power")
    save(out/"manifest.json", dict(revision=head, chip=chip, power=settings,
                                   os=output("sw_vers", "-productVersion"),
                                   memory_bytes=int(output("sysctl", "-n", "hw.memsize")),
                                   files={p.name: sha(p) for p in sorted(out.iterdir())}))
    save(out/"report.json", replay(out))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--run", action="store_true", help="new archive on M5; default replay only")
    args = parser.parse_args()
    if args.run:
        run(args.out)
    else:
        print(json.dumps(replay(args.out), indent=2, allow_nan=False))
