"""Epic 5 P1: synthetic CPU development smoke and offline replay (stdlib only)."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
from statistics import median
import subprocess
import sys
import time


ROOT = Path(__file__).resolve().parents[1]
DOC = ROOT / "docs/handoffs/epic-5/wavekernel-100kb-handoff.md"
FIXTURES = "7e2c77c5484052d100933eb8bc9959e39a42f3cda11502012ac250658bd738cb"
# Ordered single-file digests from the C export, then the first checked M5
# inline/pool vectors (including warmups and throughput inputs absent from C).
SINGLES = "5efe751326bac035f6d80bf695519e8cac0fced0a33ce0c6ed73b389d1b3696a"
COLD_VECTORS = "79834857c4d7e3d0ff0da48a23305049fd3b1140c8299eaea8ebb3866c74b3d3"
ARCHIVE = {
    "wavekernel-100kb.c": ("c", "4650f4035adf60b18fbae4a86b1f1b5831a70a8aa256eea2152c578199405911"),
    "linux.tsv": ("tsv", "73a4f644665e655b23d1aff1a29af7aa07168b8d50ae1e1c0b9e46cf6702ff9e"),
    "reproduce.sh": ("sh", "8f50b57e5ec3486fcf6cb6080b7872557d7774d1b8db7794449cacf0409bd29d"),
}
LIMIT = 1 << 30
TIMEOUT = 60
BUILD = ["cargo", "build", "--locked", "--release", "--features", "wfa2", "--example", "wk_long"]
JOBS = [["single", str(i)] for i in range(10)] + [
    ["batch", str(n), str(w)] for n in (8, 32, 50, 128) for w in (1, 4, 10)]


def check(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def archive(name):
    lang, digest = ARCHIVE[name]
    marker = f"<!-- archive {name} -->\n```{lang}\n"
    text = DOC.read_text(encoding="utf-8")
    check(text.count(marker) == 1, f"missing or duplicated {name}")
    data = text.split(marker)[1].split("\n```\n", 1)[0].encode() + b"\n"
    check(sha(data) == digest, f"changed {name}")
    return data


def fresh(out):
    check(ROOT / "runs" in out.resolve().parents, "use a new directory under runs/")
    out.mkdir(parents=True, exist_ok=False)


def pilot(out):
    # Only run the pinned appendix with an existing source tree, never clone.
    src = Path(os.environ["WFA2_SRC"]).resolve(strict=True)
    fresh(out)
    for name in ARCHIVE:
        (out / name).write_bytes(archive(name))
    subprocess.run(["bash", "reproduce.sh"], check=True, cwd=out,
                   env=dict(os.environ, WFA2_SRC=str(src)))


def encode(value):
    return json.dumps(value, separators=(",", ":"), allow_nan=False).encode()


def reference():
    rows = csv.DictReader(archive("linux.tsv").decode().splitlines(), delimiter="\t")
    keys = "trial length_a length_b substitutions deleted_bp inserted_bp cost".split()
    return [[int(row[k]) for k in keys] for row in rows]


def fixtures(exe, path):
    data = subprocess.check_output([exe, "fixtures"], timeout=TIMEOUT)
    check(sha(data) == FIXTURES, "wrong Rust export")
    if path is not None:
        check(path.read_bytes() == data, "C and Rust fixture bytes differ")
    header, *lines = data.splitlines(keepends=True)
    return [sha(header + line) for line in lines]


def host_info():
    from run_gap_range import output
    from wk29_series import power
    host = dict(os=platform.platform(), arch=platform.machine(), power="unavailable")
    if sys.platform == "darwin":
        host.update(chip=output("sysctl", "-n", "machdep.cpu.brand_string"),
                    memory_bytes=int(output("sysctl", "-n", "hw.memsize")), power=power())
    return host


def metadata(out, path, schema="wk-long-dev-1", *, extra_paths=()):
    from run_gap_range import source_patch, output
    extra = ["examples/wk_long.rs", "examples/wk_long", "examples/cpu_path.rs", "tests/reference.rs",
             "tools/wk_long.py", "tools/test_wk_long.py", "tools/wk_paths.py", "tools/test_wk_paths.py",
             *extra_paths]
    patch = source_patch(extra)
    (out / "source.patch").write_bytes(patch)
    shutil.copyfile(ROOT / "Cargo.lock", out / "Cargo.lock")
    subprocess.run(BUILD, check=True)
    target = json.loads(output("cargo", "metadata", "--no-deps", "--format-version", "1"))
    exe = out / "wk_long"
    shutil.copy2(Path(target["target_directory"]) / "release/examples/wk_long", exe)
    check(source_patch(extra) == patch, "source changed during build")
    return dict(schema=schema, build=BUILD, command=sys.argv, host=host_info(),
                revision=output("git", "rev-parse", "HEAD"), rustc=output("rustc", "-V"),
                started_ns=time.time_ns(), timeout_s=TIMEOUT, limit_bytes=LIMIT,
                files={f: sha((out / f).read_bytes()) for f in ("source.patch", "Cargo.lock", "wk_long")},
                fixtures=FIXTURES, c_compared=path is not None, singles=fixtures(exe, path))


def expired(signum, frame):
    raise TimeoutError("process budget exceeded")


def launch(out, cmd, compact_records=None, *, invocation=None, stdin=None, timeout=TIMEOUT):
    # wait4 reports this child, not the cumulative peak of Cargo and earlier workers.
    name = "-".join(cmd)
    raw, log = out / (name + ".jsonl"), out / (name + ".log")
    with raw.open("xb") as stdout, log.open("xb") as stderr:
        start = time.monotonic_ns()
        with subprocess.Popen(invocation or [out / "wk_long", *cmd], stdin=stdin,
                              stdout=stdout, stderr=stderr) as proc:
            old = signal.signal(signal.SIGALRM, expired)
            signal.alarm(timeout)
            try:
                _, status, usage = os.wait4(proc.pid, 0)
                proc.returncode = os.waitstatus_to_exitcode(status)
            except TimeoutError:
                proc.kill()
                stderr.write(b"timeout; incomplete\n")
                raise
            finally:
                signal.alarm(0)
                signal.signal(signal.SIGALRM, old)
        wall = time.monotonic_ns() - start
    check(proc.returncode == 0 and not log.stat().st_size, f"failed {name}; inspect {log}")
    rss = usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024)
    check(0 < rss <= LIMIT, f"{name}: peak {rss} bytes outside budget")
    return dict(peak_bytes=rss, wall_ns=wall, raw_sha256=sha(raw.read_bytes()),
                rows=(compact_records or compact)(raw))


def compact(raw):
    # Keep an ordered vector once per distinct panel, then only checked digests.
    header, *rows = [json.loads(line) for line in raw.read_bytes().splitlines()]
    for row in rows:
        if "trial" in row:
            results = row.pop("results")
            check(sha(encode(results)) == row["results_sha256"], "serialization mismatch")
            if header["size"] == 1 or row["trial"] == 0:
                row["results"] = results
    return [header, *rows]


def positive(n):
    return type(n) is int and n > 0


def digest(s):
    return isinstance(s, str) and re.fullmatch("[0-9a-f]{64}", s)


def verify_header(meta, schema="wk-long-dev-1"):
    check(meta["schema"] == schema and meta["build"] == BUILD
          and meta["timeout_s"] == TIMEOUT and meta["limit_bytes"] == LIMIT
          and meta["fixtures"] == FIXTURES and type(meta["c_compared"]) is bool
          and sha(encode(meta["singles"])) == SINGLES
          and set(meta["files"]) == {"source.patch", "Cargo.lock", "wk_long"}
          and all(map(digest, meta["files"].values()))
          and re.fullmatch("[0-9a-f]{40}", meta["revision"])
          and meta["rustc"] and meta["command"] and meta["host"]["os"]
          and meta["host"]["power"] and positive(meta["started_ns"]), "invalid run metadata")


def check_vectors(runs):
    vectors = [[r["rows"][1]["input_sha256"], r["rows"][2]["results_sha256"]] for r in runs]
    check(sha(encode(vectors)) == COLD_VECTORS, "changed warmup or throughput vectors")


def audit(meta, cmd, run, ref, controls):
    h, *rows = run["rows"]
    single = cmd[0] == "single"
    case = int(cmd[1]) if single else None
    n, workers = (1, 1) if single else (int(cmd[1]), int(cmd[2]))
    check(h["command"] == cmd and h["workers"] == workers and h["size"] == n
          and h["seed"] == 20261218 and h["profile"] == "release" and h["unit"] == "ns"
          and h["rustc"] == meta["rustc"] and h["wfa2"] == "2.3.5"
          and h["edits"] == (ref[5*case][3:6] if single else None)
          and positive(h["setup"]) and digest(run["raw_sha256"])
          and positive(run["peak_bytes"]) and run["peak_bytes"] <= LIMIT
          and positive(run["wall_ns"]) and run["wall_ns"] <= TIMEOUT * 10**9,
          f"invalid configuration or process budget: {cmd}")
    trials = 3 if n == 50 else 6
    check(len(rows) == trials + (trials if single else 1), "missing or extra rows")
    prep = rows[::2] if single else rows[:1]
    calls = rows[1::2] if single else rows[1:]
    check(all(positive(p["generate"]) and digest(p["input_sha256"]) for p in prep),
          "bad preparation")
    expected = calls[0]["results"]
    if not single:
        if n == 50:
            expected = [[i, r[-1]] for i, r in enumerate(ref)]
            check(prep[0]["input_sha256"] == FIXTURES, "changed mixed panel")
            bases = sum(r[1]+r[2] for r in ref)
        else:
            bases = n * 200000
            check(len(expected) == n and all(i == 100+j and type(c) is int and 0 < c <= 1000
                  for j, (i, c) in enumerate(expected)), "invalid throughput IDs or costs")
            # The first arm is inline WFA2. Planted edits are only an upper bound.
            key = (prep[0]["input_sha256"], expected)
            check(controls.setdefault(n, key) == key, "workers disagree on inputs or results")
            for smaller in (8, 32):
                if smaller < n:
                    check(controls[smaller][1] == expected[:smaller], "changed shared prefix")
        check(prep[0]["bases"] == bases, "wrong batch length")
    for t, row in enumerate(calls):
        swap = n == 50 and t == 2
        check(type(row["trial"]) is int and row["trial"] == t
              and row["swapped_reverse"] is swap and row["status"] == "complete",
              "wrong trial, orientation or status")
        if single:
            index = case*5 + max(0, t-1)
            trial, a, b, sub, deleted, inserted, cost = ref[index]
            bases = a+b
            check(prep[t]["bases"] == bases and [sub, deleted, inserted] == h["edits"],
                  "wrong condition or lengths")
            if t:
                check(trial == t and prep[t]["input_sha256"] == meta["singles"][index],
                      "changed single input or trial")
                expected = [[index, cost]]
            else:
                warm = row["results"][0][1]
                check(type(warm) is int and abs(a-b)+int(a != b) <= warm <=
                      sub+deleted+inserted+int(deleted > 0)+int(inserted > 0), "warmup bounds")
                expected = [[50+case, warm]]
        ordered = expected[::-1] if swap else expected
        check(("results" in row) == (single or t == 0)
              and row.get("results", ordered) == ordered and row["results_sha256"] == sha(encode(ordered)),
              f"wrong ordered costs: {cmd}, trial {t}")
        stages = [row[k] for k in ("construct", "score", "serialize")]
        check(all(map(positive, stages)) and positive(row["pipeline"])
              and sum(stages) <= row["pipeline"], "invalid stage timing")
    check(h["setup"] + sum(p["generate"] for p in prep) + sum(r["pipeline"] for r in calls)
          <= run["wall_ns"], "stages exceed process time")
    steady = calls[1:2] if n == 50 else calls[1:]
    scores = [r["score"] for r in steady]
    return dict(job="-".join(cmd), setup_ms=h["setup"]/1e6, cold_ms=calls[0]["score"]/1e6,
                generate_ms=median(p["generate"] for p in (prep[1:] if single else prep))/1e6,
                **{k+"_ms": median(r[k] for r in steady)/1e6
                   for k in ("construct", "score", "serialize", "pipeline")},
                p95_ms=max(scores)/1e6, pairs_s=n*1e9/median(scores),
                bases_s=bases*1e9/median(scores), peak_mib=run["peak_bytes"]/2**20)


def smoke(out, path):
    check(sys.platform in ("darwin", "linux"), "measurement requires Darwin or Linux wait4")
    fresh(out)
    meta = metadata(out, path)
    verify_header(meta)
    records, controls, ref = [meta], {}, reference()
    for cmd in JOBS:
        run = launch(out, cmd)
        audit(meta, cmd, run, ref, controls)
        records.append(run)
        print("Checked", *cmd, flush=True)
    check_vectors(records[1:])
    save_records(out, records)


def save_records(out, records):
    body = b"".join(encode(r) + b"\n" for r in records)
    (out / "evidence.jsonl").write_bytes(body + encode({"sha256": sha(body)}) + b"\n")


def load_records(path, jobs, schema, compact_records, *, verify=verify_header):
    local = path.is_dir()
    data = ((path / "evidence.jsonl") if local else path).read_bytes()
    *lines, seal = data.splitlines(keepends=True)
    check(json.loads(seal) == {"sha256": sha(b"".join(lines))}, "evidence checksum")
    meta, *runs = map(json.loads, lines)
    verify(meta, schema)
    check(len(runs) == len(jobs), "missing or extra process")
    if local:
        for name, expected in meta["files"].items():
            check(sha((path / name).read_bytes()) == expected, f"changed {name}")
        for cmd, run in zip(jobs, runs):
            name = "-".join(cmd)
            raw = path / (name + ".jsonl")
            check(not (path / (name + ".log")).read_bytes() and sha(raw.read_bytes()) == run["raw_sha256"]
                  and compact_records(raw) == run["rows"], f"changed log or raw records: {name}")
    return data, meta, runs


def replay(path, save=None):
    data, meta, runs = load_records(path, JOBS, "wk-long-dev-1", compact)
    summary, controls, ref = [], {}, reference()
    for cmd, run in zip(JOBS, runs):
        summary.append(audit(meta, cmd, run, ref, controls))
    check_vectors(runs)
    if save:
        with save.open("xb") as f:
            f.write(data)
    return summary


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("pilot").add_argument("--out", required=True, type=Path)
    run = commands.add_parser("smoke")
    run.add_argument("--out", required=True, type=Path)
    run.add_argument("--fixtures", type=Path, help="compare directly with the C export")
    report = commands.add_parser("replay")
    report.add_argument("path", type=Path)
    report.add_argument("--save", type=Path, help="export compact offline evidence to a new file")
    args = parser.parse_args()
    if args.command == "pilot":
        pilot(args.out)
    elif args.command == "smoke":
        smoke(args.out, args.fixtures)
    else:
        rows = replay(args.path, args.save)
        print("Development only: 50/50 pilot matches; ordered 1/4/10-worker checks passed.")
        print(*rows[0], sep="\t")
        for row in rows:
            print(*(round(x, 6) if isinstance(x, float) else x for x in row.values()), sep="\t")
