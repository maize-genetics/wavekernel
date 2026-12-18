"""Epic 5 P7: staged, CPU-only development feasibility and offline replay."""
import argparse
from functools import lru_cache
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import wk_long as wk
import wk_paths as paths
from wk_long import check, positive, sha


SCHEMA = "wk-long-scale-dev-1"
SEED = 2026121807
LENGTHS = (250000, 500000, 1000000)
CASES = ("identical", "0.1pct", "1pct", "gap", "opposing", "5pct")
SOURCES = ["tools/wk_long_scale.py", "tools/test_wk_long_scale.py"]
DNA = bytes(paths.DNA[i % 4] for i in range(256))


def jobs(n):
    return [["scale", str(n), case, "1", "1", arm]
            for case in CASES for arm in ("score", "path")] + [
        ["scale", str(n), "1pct", str(size), str(workers), "score"]
        for size in (8, 32) for workers in (1, 4, 10)]


def edits(n, case):
    subs = {"0.1pct": n//1000, "1pct": n//100, "5pct": n//20}.get(case, 0)
    return subs, 5000 if case in ("gap", "opposing") else 0, 5000 if case == "opposing" else 0


def estimate(cmd):
    _, length, case, size, workers, arm = cmd
    n, size, workers = int(length), int(size), int(workers)
    subs, delete, insert = edits(n, case)
    bound = subs + delete + insert + bool(delete) + bool(insert)
    # Planning allowances, not native allocator guarantees. Reserve padded
    # copies, score wavefronts, retained handles/stacks and export buffers.
    handle = (16 << 20) + 8*n + 512*bound
    return dict(runtime=32 << 20, inputs=size*(2*n-delete+insert),
                results=1024*size, pools=workers*handle,
                traceback=2*handle+128*n if arm == "path" else 0)


def fixture(n, case, index):
    seed = SEED + n + index
    source = hashlib.shake_256(f"wk-p7:{seed}".encode()).digest(n+5000).translate(DNA)
    q = source[:n]
    subs, delete, insert = edits(n, case)
    c = bytearray(q[:n//4] + q[n//4+delete:3*n//4] + source[n:n+insert] + q[3*n//4:])
    # Sparse incremental shuffle. Each substitution changes a distinct base.
    rng, positions = paths.words(seed), {}
    for i in range(subs):
        j = i + next(rng) % (len(c)-i)
        pos = positions.get(j, j)
        positions[j] = positions.get(i, i)
        c[pos] = paths.DNA[(paths.DNA.index(c[pos]) + 1 + next(rng) % 3) % 4]
    return q, bytes(c)


@lru_cache(maxsize=1)
def panel(n, case, size):
    return [fixture(n, case, i) for i in range(size)]


@lru_cache(maxsize=None)
def manifest(n, case, size):
    digest = hashlib.sha256(b"id\tquery\tcandidate\n")
    for i, (q, c) in enumerate(panel(n, case, size)):
        digest.update(f"{i}\t".encode())
        digest.update(q)
        digest.update(b"\t")
        digest.update(c)
        digest.update(b"\n")
    return digest.hexdigest()


def compact(raw):
    prep, header, *calls = map(json.loads, raw.read_bytes().splitlines())
    if "path" in calls[0]:
        row, = calls
        path = row["path"]
        cigar = path.pop("cigar")
        _, length, case, *_ = header["command"]
        check(length in map(str, LENGTHS) and case in CASES, "unknown fixture")
        check(len(cigar) == path["bytes"], "CIGAR bytes")
        paths.check_cigar(cigar, *panel(int(length), case, 1)[0], row["cost"], path["runs"])
        path["sha256"] = sha(cigar.encode())
    return [prep, header, *calls]


def audit(meta, cmd, run, controls):
    _, length, case, size, workers, arm = cmd
    n, size, workers = int(length), int(size), int(workers)
    subs, delete, insert = edits(n, case)
    m = n-delete+insert
    prep, h, *calls = run["rows"]
    check(h["command"] == cmd and h["workers"] == workers and h["unit"] == "ns"
          and h["profile"] == "release" and h["wfa2"] == "2.3.5"
          and h["rustc"] == meta["rustc"], "wrong configuration")
    check(run["estimate"] == estimate(cmd) and sum(run["estimate"].values()) <= wk.LIMIT
          and run["pressure"] == (1 if meta["host"]["os"].startswith("macOS") else None)
          and wk.digest(run["raw_sha256"]) and positive(run["peak_bytes"])
          and run["peak_bytes"] <= wk.LIMIT and positive(run["wall_ns"])
          and run["wall_ns"] <= wk.TIMEOUT*10**9, "process budget")
    check(prep["bases"] == size*(n+m) and prep["input_sha256"] == manifest(n, case, size),
          "input manifest")
    check(positive(prep["generate"]) and positive(h["setup"]), "input or setup timing")
    elapsed = prep["generate"] + h["setup"]
    check(len(calls) == (1 if size == 1 else 2), "missing or extra call")
    summary = []
    for t, row in enumerate(calls):
        check(type(row["trial"]) is int and row["trial"] == t
              and row["status"] == "complete", "trial order or status")
        api = row["owned" if arm == "path" else "score"]
        clocks = [row["construct"], api, row["serialize"]]
        check(all(map(positive, clocks)) and positive(row["pipeline"])
              and sum(clocks) <= row["pipeline"], "invalid stage timing")
        elapsed += row["pipeline"]
        if arm == "score":
            results = row["results"]
            output = wk.encode(results)
            check(row["swapped_reverse"] is False and "path" not in row
                  and len(results) == size and sha(output) == row["results_sha256"],
                  "invalid score vector")
            output_bytes = len(output)
        else:
            results = [[row["id"], row["cost"]]]
            path = row["path"]
            check((path["query_end"], path["candidate_end"]) == (n, m)
                  and positive(path["runs"]) and positive(path["bytes"])
                  and 2*path["runs"] <= path["bytes"] <= 8*path["runs"]
                  and type(path["rescored"]) is bool and wk.digest(path["sha256"]),
                  "path endpoints or output")
            output_bytes = path["bytes"]
        for i, (ident, cost) in enumerate(results):
            check(type(ident) is int and ident == i and type(cost) is int
                  and max(int(case != "identical"), n-m+int(n != m)) <= cost
                  <= subs+delete+insert+bool(delete)+bool(insert), "ID or cost bounds")
            key = case, i
            if arm == "score" and workers == 1 and t == 0:
                controls.setdefault(key, cost)
            check(controls.get(key) == cost, "inline disagreement")
        summary.append(dict(n=n, m=m, case=case, size=size, workers=workers, arm=arm,
                            trial=t, cost=results[0][1] if size == 1 else "-",
                            setup_ms=h["setup"]/1e6, api_ms=api/1e6,
                            pipeline_ms=row["pipeline"]/1e6, pairs_s=size*1e9/api,
                            bases_s=prep["bases"]*1e9/api, output_bytes=output_bytes,
                            rescored=row.get("path", {}).get("rescored", False),
                            peak_mib=run["peak_bytes"]/2**20))
    check(elapsed <= run["wall_ns"], "stages exceed wall time")
    return summary


def verify(meta, schema):
    wk.verify_header(meta, schema)
    n = meta["length"]
    check(n in LENGTHS and meta["seed"] == SEED and meta["jobs"] == jobs(n)
          and (meta["previous"] is None if n == LENGTHS[0] else wk.digest(meta["previous"])),
          "wrong stage")


def replay(path, save=None):
    file = path/"evidence.jsonl" if path.is_dir() else path
    with file.open("rb") as f:
        meta = json.loads(f.readline())
    verify(meta, SCHEMA)
    body, meta, runs = wk.load_records(path, meta["jobs"], SCHEMA, compact, verify=verify)
    controls, summary = {}, []
    for cmd, run in zip(meta["jobs"], runs):
        summary.extend(audit(meta, cmd, run, controls))
    if save:
        check(path.is_dir(), "export only after raw path replay")
        with save.open("xb") as f:
            f.write(body)
    return meta, sha(body), summary


def smoke(out, n, previous):
    check(sys.platform in ("darwin", "linux"), "measurement requires Darwin or Linux wait4")
    check(bool(previous) == (n != LENGTHS[0]), "supply --previous only above 250 kb")
    prior = None
    if previous:
        parent, prior, _ = replay(previous)
        check(parent["length"] == LENGTHS[LENGTHS.index(n)-1], "wrong preceding stage")
    wk.fresh(out)
    meta = wk.metadata(out, None, SCHEMA, extra_paths=SOURCES)
    meta.update(length=n, seed=SEED, jobs=jobs(n), previous=prior)
    verify(meta, SCHEMA)
    records, controls = [meta], {}
    # Leave every accepted prefix and the offending raw log on failure. Only
    # seal a completed matrix; an interrupted child is never a score.
    with (out/"progress.jsonl").open("xb") as progress:
        progress.write(wk.encode(meta) + b"\n")
        for cmd in meta["jobs"]:
            plan = estimate(cmd)
            check(sum(plan.values()) <= wk.LIMIT, "estimated process memory outside budget")
            pressure = None
            if sys.platform == "darwin":
                pressure = int(subprocess.check_output(
                    ["sysctl", "-n", "kern.memorystatus_vm_pressure_level"]))
                check(pressure == 1, "memory pressure; stop before next child")
            progress.write(wk.encode(dict(command=cmd, estimate=plan, pressure=pressure)) + b"\n")
            progress.flush()
            with tempfile.TemporaryFile(dir=out) as stdin:
                for q, c in panel(n, cmd[2], int(cmd[3])):
                    stdin.write(q)
                    stdin.write(c)
                stdin.seek(0)
                run = wk.launch(out, cmd, compact, stdin=stdin)
            run.update(estimate=plan, pressure=pressure)
            rows = audit(meta, cmd, run, controls)
            records.append(run)
            progress.write(wk.encode(run) + b"\n")
            print(*cmd, round(rows[0]["api_ms"], 4), "ms cold",
                  round(rows[0]["peak_mib"], 2), "MiB", flush=True)
    wk.save_records(out, records)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    run = commands.add_parser("smoke")
    run.add_argument("--out", required=True, type=Path)
    run.add_argument("--length", required=True, type=int, choices=LENGTHS)
    run.add_argument("--previous", type=Path)
    report = commands.add_parser("replay")
    report.add_argument("paths", nargs="+", type=Path)
    report.add_argument("--save", type=Path)
    args = parser.parse_args()
    if args.command == "smoke":
        smoke(args.out, args.length, args.previous)
    else:
        check(not args.save or len(args.paths) == 1, "export one stage at a time")
        prior = None
        for path in args.paths:
            meta, digest, rows = replay(path, args.save)
            if prior is not None:
                check(meta["previous"] == prior, "broken stage chain")
            prior = digest
            print("Raw CIGAR replay" if path.is_dir() else "Compact replay only", path)
            print(*rows[0], sep="\t")
            for row in rows:
                print(*(round(x, 6) if isinstance(x, float) else x for x in row.values()), sep="\t")
