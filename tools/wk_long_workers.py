"""Epic 6 P1: cold score scaling and separate Rayon task traces (development only)."""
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
import wk_long_maize as maize
import wk_long_panel as panel
from wk_long import check, positive, sha


BUILD = ["cargo", "test", "--locked", "--release", "--features", "wfa2", "--lib",
         "--no-run", "--message-format=json"]
TEST = ["--ignored", "--exact", "cpu::diagnostic::tests::strict_loci", "--nocapture"]
ORDER = [("score", n) for n in (1, 4, 10, 4, 10, 1, 10, 1, 4)] + [("trace", 4), ("trace", 10)]
SCHEMA = "wk-strict-workers-dev-1"
STRICT = "2906d9ec2a9c32aa408e76bd10d30f63c372289c928fd5283a37f8e70745fd04"


def audit(runs, rows, digest):
    expected = [[r["id"], r["cost"]] for r in rows]
    check(digest == STRICT, "strict input")
    check(len(runs) == len(ORDER), "missing trial")
    times = {1: [], 4: [], 10: []}
    for (mode, n), run in zip(ORDER, runs):
        row, = run["rows"]
        check((row["workers"], row["mode"], row["unit"]) == (n, mode, "ns")
              and row["input_sha256"] == digest and row["results"] == expected, "trial mismatch")
        check(positive(row["elapsed"]) and positive(row["setup"]) and wk.digest(run["raw_sha256"])
              and row["elapsed"] + row["setup"] <= run["wall_ns"] <= wk.TIMEOUT * 10**9
              and 0 < run["peak_bytes"] <= wk.LIMIT, "process budget")
        tasks = row["tasks"]
        if mode == "score":
            check(not tasks, "unexpected instrumentation")
            times[n].append(row["elapsed"])
            continue
        check(sorted(t["id"] for t in tasks) == list(range(len(rows))), "lost task")
        ends = [0] * n
        for task in tasks:
            r, worker = rows[task["id"]], task["worker"]
            check(0 <= worker < n and ends[worker] <= task["start_ns"] < task["finish_ns"] <= row["elapsed"]
                  and (task["query_len"], task["candidate_len"], task["cost"], task["outcome"])
                  == (r["q"], r["c"], r["cost"], "complete"), "bad trace")
            ends[worker] = task["finish_ns"]
        print(n, "last", max(tasks, key=lambda t: t["finish_ns"]))
    for n, ns in times.items():
        print(n, "median ms", median(ns)/1e6, "ratio", median(times[1])/median(ns))


def result(path):
    row, = [json.loads(line[3:]) for line in path.read_bytes().splitlines() if line.startswith(b"P1 ")]
    return [row]


def run(out, rows):
    panel.check(data=panel.DATA)
    data = b"".join((panel.DATA / "pairs.tsv").read_bytes().splitlines(keepends=True)[1:17])
    patch = source_patch(["tools/wk_long_workers.py"])
    build = subprocess.check_output(BUILD)
    exe, = [Path(r["executable"]) for r in map(json.loads, build.splitlines()) if r.get("executable")]
    check(patch == source_patch(["tools/wk_long_workers.py"]), "source changed during build")
    meta = dict(schema=SCHEMA, run_id=out.stem, started_ns=time.time_ns(), host=wk.host_info(),
                revision=output("git", "rev-parse", "HEAD"), rustc=output("rustc", "-V"),
                command=sys.argv, build=BUILD, test=TEST, panel=panel.LOCK, input_sha256=sha(data),
                patch_sha256=sha(patch), lock_sha256=panel.digest(panel.ROOT / "Cargo.lock"),
                binary_sha256=panel.digest(exe), timeout_s=wk.TIMEOUT, limit_bytes=wk.LIMIT)
    runs = []
    # Never clobber an earlier run. Keep partial records and the child log on failure.
    with out.open("xb") as f, tempfile.TemporaryDirectory() as tmp:
        f.write(wk.encode(meta) + b"\n")
        for i, (mode, n) in enumerate(ORDER):
            name = f"{i}-{mode}-{n}"
            with tempfile.TemporaryFile() as stdin:
                stdin.write(f"{n} {mode}\n".encode() + data)
                stdin.seek(0)
                try:
                    record = wk.launch(Path(tmp), [name], result, invocation=[exe, *TEST], stdin=stdin)
                except Exception:
                    for ext in ("log", "jsonl"):
                        print((Path(tmp) / f"{name}.{ext}").read_text(), file=sys.stderr)
                    raise
            runs.append(record)
            f.write(wk.encode(record) + b"\n")
            f.flush()
        audit(runs, rows, sha(data))
        f.write(wk.encode(dict(sha256=sha(out.read_bytes()))) + b"\n")


def replay(path, rows):
    *lines, seal = path.read_bytes().splitlines(keepends=True)
    check(json.loads(seal) == dict(sha256=sha(b"".join(lines))), "checksum")
    meta, *runs = map(json.loads, lines)
    check(meta["schema"] == SCHEMA and meta["panel"] == panel.LOCK and meta["build"] == BUILD
          and meta["test"] == TEST and meta["timeout_s"] == wk.TIMEOUT and meta["limit_bytes"] == wk.LIMIT
          and all(wk.digest(meta[k+"_sha256"]) for k in ("input", "patch", "lock", "binary")), "metadata")
    audit(runs, rows, meta["input_sha256"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["run", "replay"])
    parser.add_argument("path", type=Path)
    args = parser.parse_args()
    strict = [r for r in maize.replay(panel.DOC / "P6-maize.jsonl") if r["cell"] == "strict"]
    (run if args.command == "run" else replay)(args.path, strict)
