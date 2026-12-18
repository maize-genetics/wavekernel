"""P6 development-only matched P3/P4 CPU trials; no confirmation inputs."""
import argparse
from collections import Counter
import json
from pathlib import Path
from statistics import median
import tempfile

import wk_long as wk
import wk_long_excess as p3
import wk_long_maize as pilot
import wk_long_panel as panel
import wk_long_screen as p4
from wk_gap_range import paired
from wk_long import check, encode, sha


SCHEMA = "wk-long-maize-compare-dev-1"
INPUT_LOCK = "c1834ac325188b81f985fe6069de460761ed14c0f039e4a187cde6d40369fddf"
# Post-run regression lock; excludes clocks and does not enter the worker.
VECTORS = "c54b3ced9ee4352ff94fd57435909f4d89fee108a9a43400308745daeef85db6"
EXTRA = [*pilot.SOURCES, "tools/wk_long_screen.py", "tools/wk_long_maize_compare.py",
         "tools/test_wk_long_maize_compare.py"]
JOBS = [["short"], ["strict"]]
ARMS = ["plain", "length", "reduction", "unmasked"]
# One process runs an oracle and 52 full batch calls, not a single pair.
TIMEOUT = 600
CONFIG = dict(worker=p4.ARGS, seed=panel.SALT, timeout=TIMEOUT,
              cases=dict(panel=panel.LOCK, arms=ARMS, workers=1, warmups=2, trials=10,
                         diagnostics=1, unit="ns", cap=640, minimum=2000, maximum=10000,
                         ceiling=100000, k=21, rate=32, seeds=4096, hits=4096, survival_pct=87))


def inputs(data):
    loci = panel.check(data=data)
    raw = (data / "pairs.tsv").read_bytes().splitlines(keepends=True)[1:]
    panels, payloads = {}, {}
    for name, in JOBS:
        lines = [raw[int(r["id"])] for r in loci if r["cell"] == name]
        mode = "maize-dev-" + name
        payloads[name] = mode.encode() + b"\n" + b"".join(lines)
        shapes = []
        for line in lines:
            ident, q, c = line.rstrip(b"\n").split(b"\t")
            shapes.append(p4.dimensions((int(ident), q, c)))
        panels[name] = dict(mode=mode, shapes=shapes, sha256=sha(payloads[name]))
    return panels, payloads


def header(meta, schema):
    panels = meta["panels"]
    p3.header(meta, schema, panels=panels, **CONFIG)
    check(sha(encode(panels)) == INPUT_LOCK, "changed development inputs or order")


def diagnostics(shapes, traces, baseline):
    """Separate instrumented route costs from uninstrumented batch timings."""
    founders, eligible = {}, []
    for i, (ident, nq, nc, _, _) in enumerate(shapes):
        locus = baseline[ident]
        founder = locus["founder"]
        group = founders.setdefault(founder, dict(ids=[], stage_ms=Counter()))
        group["ids"].append(ident)
        for arm, ts in traces.items():
            evidence, backend = ts[i]
            elapsed = evidence["build_ns"] + evidence["scan_ns"]
            elapsed += sum(backend[k] for k in ("pre_ns", "sweep_ns", "wfa_ns"))
            group["stage_ms"][arm] += elapsed/1e6
        d = abs(nq-nc)
        if 2000 <= d <= 10000:
            e, t = traces["unmasked"][i]
            length = traces["length"][i][1]
            sampled = min(e["query"], e["reference"])
            eligible.append(dict(id=ident, founder=founder, d=d, excess=locus["excess"],
                                 length=length["route"], screen=e["decision"], route=t["route"],
                                 chain=e["chain"], sampled=sampled, shift=e["shift"],
                                 retention_pct=100*e["chain"]/sampled if sampled else None,
                                 index_ms=e["build_ns"]/1e6, scan_ms=e["scan_ns"]/1e6,
                                 length_sweep_ms=length["sweep_ns"]/1e6,
                                 screen_sweep_ms=t["sweep_ns"]/1e6))
    return founders, eligible


def audit(meta, name, run, baseline):
    p3.budget(run, TIMEOUT)
    info = meta["panels"][name]
    shapes = info["shapes"]
    h, *rows = run["rows"]
    expected = [[r["id"], r["cost"]] for r in baseline if r["cell"] == name]
    check(h["oracle"] == expected, "pilot score or ID mismatch")
    total = p4.audit_dimensions(meta, name, run["rows"], shapes, ARMS,
                                info["mode"], info["sha256"])
    check(total <= run["wall_ns"], "impossible process time")
    times = {a: [r["elapsed"][0] for r in rows if r["arm"] == a and 2 <= r["trial"] < 12]
             for a in ARMS}
    traces = {r["arm"]: r["traces"] for r in rows if r["trial"] == 12}
    bases = sum(q+c for _, q, c, _, _ in shapes)
    timing = {a: dict(median_ms=median(t)/1e6, p95_ms=max(t)/1e6,
                      pairs_s=len(shapes)*1e9/median(t), bases_s=bases*1e9/median(t))
              for a, t in times.items()}
    comparisons = {f"{a}/{b}": paired(times[a], times[b])
                   for j, b in enumerate(ARMS) for a in ARMS[:j]}
    routes = {a: dict(Counter(t["route"] for _, t in ts)) for a, ts in traces.items()}
    founders, eligible = diagnostics(shapes, traces, baseline)
    return dict(n=len(shapes), bases=bases, setup_ns=h["setup"], wall_s=run["wall_ns"]/1e9,
                peak_mib=run["peak_bytes"]/2**20, timing=timing, comparisons=comparisons,
                routes=routes, eligible=eligible, diagnostic_founders=founders)


def run_dev(out, data):
    panels, payloads = inputs(data)
    baseline = pilot.replay(panel.DOC / "P6-maize.jsonl")
    wk.fresh(out)
    meta = p3.prepare(out, extra=EXTRA, schema=SCHEMA, panels=panels, **CONFIG)
    header(meta, SCHEMA)
    (out / "metadata.json").write_bytes(encode(meta))
    runs = []
    for cmd in JOBS:
        name, = cmd
        with tempfile.TemporaryFile(dir=data) as f:
            f.write(payloads[name])
            f.seek(0)
            run = wk.launch(out, cmd, p4.compact, invocation=[out / "worker", *p4.ARGS],
                            stdin=f, timeout=TIMEOUT)
        print(name, audit(meta, name, run, baseline), flush=True)
        runs.append(run)
    check(p4.vectors(runs) == VECTORS, "changed development score or routing vectors")
    wk.save_records(out, [meta, *runs])


def replay(path, save=None):
    body, meta, runs = wk.load_records(path, JOBS, SCHEMA, p4.compact, verify=header)
    baseline = pilot.replay(panel.DOC / "P6-maize.jsonl")
    report = {name: audit(meta, name, run, baseline) for (name,), run in zip(JOBS, runs)}
    check(p4.vectors(runs) == VECTORS, "changed development score or routing vectors")
    if save:
        check(path.is_dir(), "export only from raw records")
        with save.open("xb") as f:
            f.write(body)
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    run = commands.add_parser("run")
    run.add_argument("--data", type=Path, default=panel.DATA)
    run.add_argument("--out", type=Path, required=True)
    verify = commands.add_parser("replay")
    verify.add_argument("path", type=Path)
    verify.add_argument("--save", type=Path)
    args = parser.parse_args()
    if args.command == "run":
        run_dev(args.out, args.data)
    else:
        print(json.dumps(replay(args.path, args.save), indent=2))
