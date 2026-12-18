"""Epic 6 P6: opt-in M5 caller pilot and device-free replay (no new loci)."""
import argparse
import json
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile
import time

from run_gap_range import output, source_patch
import wk_long as wk
from wk_long import check, encode, positive, sha
from wk_long_anchors import DOC, STRICT, reference
import wk_long_metal as ordinary
import wk_long_panel as panel
import wk_long_tiled as tiled


SCHEMA = "wk-dispatch-development-1"
BUILD = ordinary.CONFIG["build"]
TEST = ["--exact", "gpu::excess::chunks::long::caller::measure", "--ignored"]
MIXED = ["wfa2", "reduce", "cap640", "ordinary", "tiled", "split", "overlap"]
JOBS = [1, 8, 32, 64, 128, "strict"]
TIMEOUT = {k: 360 if k == "strict" else 60 for k in JOBS}
DEFAULT = DOC / "P6-dispatch-01.jsonl"


def synthetic(n):
    # P5B selected panel, then repeat once with fresh IDs for the two-chunk test.
    rows = tiled.payload("selected").splitlines()[2:]
    return b"".join(b"%d\t%s\n" % (0xffffffff-i, rows[i % 64].split(b"\t", 1)[1])
                    for i in range(n))


def expected(job):
    if job == "strict":
        return STRICT, [[int(r[k]) for k in ("id", "q", "c", "cost")] for r in reference()]
    return sha(synthetic(job)), [[0xffffffff-i, *([93000, 100000] if i % 2 else [100000, 93000]),
                                  7094] for i in range(job)]


def statuses(arm, manifest):
    raw, lengths = [], []
    for i, q, c, cost in manifest:
        d = abs(q-c)
        if arm == "ordinary":
            if d >= 288:
                continue
            complete, exhausted = cost <= 288, 2
        elif arm in ("cap640", "tiled", "split", "overlap"):
            if not (14001 <= max(q, c) <= 100000 and 6001 <= d <= 10000):
                continue
            complete, exhausted = cost-d <= 640, 3
        else:
            continue
        raw.append([i, 1, cost] if complete else [i, exhausted, 0])
        lengths.append(q+c)
    return raw, lengths


def compact(path):
    h, *rows, buffers = [json.loads(line[3:]) for line in path.read_bytes().splitlines()
                         if line.startswith(b"P5 ")]
    for row in rows:
        row["scores"] = sha(encode(row.pop("results")))
        if h["mode"] == "synthetic":
            row["raw_sha256"] = sha(encode(row.pop("raw")))
    return [h, *rows, buffers]


def audit_stages(row, manifest, strict):
    arm, s = row["arm"], row["stages"]
    raw, lengths = statuses(arm, manifest)
    check((encode(row["raw"]) == encode(raw) if strict else row["raw_sha256"] == sha(encode(raw))),
          "wrong raw route, status or score")
    misses = [i for i, status, _ in raw if status != 1]
    split = arm in ("split", "overlap")
    residual = bool(misses) or (not split and 0 < len(raw) < len(manifest))
    check(s["recovered"] == misses and bool(s["residual"]) == residual and
          bool(s["bypass"]) == split and bool(s["bounded"]) == bool(raw), "lost recovery or bypass")
    p = s["phases"]
    phases = [p[k+"_ns"] for k in ("packing", "staging", "encoding", "submission", "waiting",
                                    "readback", "decoding")]
    stages = [s[k] for k in ("group", "bounded", "bypass", "residual", "restore")]
    elapsed = sum(stages) - (min(s["bounded"], s["bypass"]) if arm == "overlap" else 0)
    check(all(type(v) is int and v >= 0 for v in stages+phases)
          and sum(phases) <= s["bounded"] and elapsed <= row["wall"], "stage times")
    n = 0 if arm == "cap640" else len(lengths)
    packed = sum(4*((sum(lengths[i:i+64])+15)//16) for i in range(0, n, 64))
    check(row["copies"] == dict(input_bytes=20*n, base_bytes=packed, score_bytes=12*n, timestamp_bytes=0)
          and p["dispatches"] == (n+63)//64 and bool(sum(phases)) == bool(n)
          and p["gpu_compute_ns"] is None and p["invalid_timestamp_count"] == 0,
          "transfer, phase or dispatch mismatch")


def audit(meta, job, run):
    h, *rows, buffers = run["rows"]
    strict = job == "strict"
    arms = MIXED if strict else tiled.ARMS
    digest, manifest = expected(job)
    oracle = [[i, cost] for i, _, _, cost in manifest]
    tiled.capacity(h["device"])
    check(ordinary.capacity(h["ordinary"]) == 288 and
          h["ordinary"]["name"] == h["device"]["name"] == meta["host"]["chip"], "device identity")
    check(h["input_sha256"] == digest and encode(h["oracle"]) == encode(oracle)
          and h["mode"] == ("strict" if strict else "synthetic") and h["arms"] == arms
          and h["workers"] == 10 and h["unit"] == "ns" and h["rustc"] == meta["rustc"]
          and h["wfa2"] == "2.3.5" and len(h["setup"]) == 3 and all(map(positive, h["setup"])),
          "input, oracle or worker metadata")
    _, lengths = statuses("tiled", manifest)
    n = min(64, len(lengths))
    check(buffers == dict(scratch=298004*n, inputs=20*n, bases=4*((sum(lengths[:n])+15)//16),
                          results_bytes=12*n, readback=12*n), "retained buffers")
    check(len(rows) == 12*len(arms), "incomplete trials")
    scores = sha(encode(oracle))
    for index, row in enumerate(rows):
        trial, pos = divmod(index, len(arms))
        offset = (max(0, trial-2)//2) % len(arms)
        order = arms[offset:] + arms[:offset]
        check(row["trial"] == trial and row["arm"] == order[~pos if trial % 2 else pos]
              and row["scores"] == scores and positive(row["wall"]), "schedule, scores or wall")
        audit_stages(row, manifest, strict)
    check(wk.digest(run["raw_sha256"]) and 0 < run["peak_bytes"] <= wk.LIMIT
          and sum(h["setup"])+sum(row["wall"] for row in rows) <= run["wall_ns"] <= TIMEOUT[job]*10**9,
          "process budget")


def run(out):
    check(out.resolve().parent == DOC and not out.exists(), "use a new file in docs/handoffs/epic-6")
    panel.check(data=panel.DATA)
    strict = b"".join((panel.DATA/"pairs.tsv").read_bytes().splitlines(keepends=True)[1:17])
    check(sha(strict) == STRICT, "wrong development pairs")
    paths = ["tools/wk_long_dispatch.py", "tools/wk_long_metal.py", "tools/wk_long_tiled.py"]
    patch = source_patch(paths)
    build = subprocess.check_output(BUILD)
    exe, = [Path(r["executable"]) for r in map(json.loads, build.splitlines()) if r.get("executable")]
    check(source_patch(paths) == patch, "source changed during build")
    meta = dict(schema=SCHEMA, command=sys.argv, build=BUILD, test=TEST, started_ns=time.time_ns(),
                revision=output("git", "rev-parse", "HEAD"), patch_sha256=sha(patch),
                binary_sha256=panel.digest(exe), lock_sha256=panel.digest(panel.ROOT/"Cargo.lock"),
                rustc=output("rustc", "-V"), host=wk.host_info(), jobs=JOBS, seed=tiled.SEED,
                timeout_s=list(TIMEOUT.values()), limit_bytes=wk.LIMIT)
    with out.open("xb") as f, tempfile.TemporaryDirectory() as tmp:
        f.write(encode(meta)+b"\n")
        for job in JOBS:
            name = str(job)
            with tempfile.TemporaryFile() as stdin:
                stdin.write(b"strict\n10\n"+strict if job == "strict" else b"synthetic\n10\n"+synthetic(job))
                stdin.seek(0)
                try:
                    record = wk.launch(Path(tmp), [name], compact, invocation=[exe, *TEST],
                                       stdin=stdin, timeout=TIMEOUT[job])
                    f.write(encode(record)+b"\n")
                    f.flush()
                    audit(meta, job, record)
                    print("Checked", name, record["wall_ns"]/1e9, "s", flush=True)
                except Exception:
                    for suffix in ("log", "jsonl"):
                        raw = Path(tmp)/f"{name}.{suffix}"
                        if raw.exists():
                            with out.with_suffix(f".{name}.{suffix}").open("xb") as log:
                                log.write(raw.read_bytes())
                    raise
        f.write(encode(dict(sha256=sha(out.read_bytes())))+b"\n")


def replay(path):
    *lines, seal = path.read_bytes().splitlines(keepends=True)
    check(json.loads(seal) == dict(sha256=sha(b"".join(lines))), "checksum")
    meta, *runs = map(json.loads, lines)
    check(meta["schema"] == SCHEMA and meta["jobs"] == JOBS and meta["seed"] == tiled.SEED
          and meta["build"] == BUILD and meta["test"] == TEST and meta["host"]["power"]
          and all(wk.digest(meta[k+"_sha256"]) for k in ("binary", "lock", "patch"))
          and meta["timeout_s"] == list(TIMEOUT.values()) and meta["limit_bytes"] == wk.LIMIT
          and len(runs) == len(JOBS), "metadata or missing job")
    for job, record in zip(JOBS, runs):
        audit(meta, job, record)
    return runs


def report(runs):
    for job, record in zip(JOBS, runs):
        h, *rows, buffers = record["rows"]
        print(job, "peak MiB", record["peak_bytes"]/2**20, "setup ns", h["setup"], buffers)
        times = {arm: [r["wall"]/1e6 for r in rows if r["arm"] == arm and r["trial"] >= 2]
                 for arm in h["arms"]}
        for arm, values in times.items():
            print(f"  {arm} median/p95 ms {median(values):.4f}/{max(values):.4f}")
        for arm in h["arms"][3:]:
            controls = h["arms"][:3] + (["split"] if arm == "overlap" else [])
            for cpu in controls:
                pairs = list(zip(times[cpu], times[arm]))
                ratios = [a/b for a, b in pairs]
                print(f"  {cpu}/{arm} {median(ratios):.4f} saved {median(a-b for a,b in pairs):+.4f} ms"
                      f" W/L {sum(r > 1.05 for r in ratios)}/{sum(r < 1/1.05 for r in ratios)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("run").add_argument("path", type=Path)
    commands.add_parser("replay").add_argument("path", type=Path, nargs="?", default=DEFAULT)
    args = parser.parse_args()
    if args.command == "run":
        run(args.path)
    report(replay(args.path))
