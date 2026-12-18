"""Epic 6 P2: cold development pilot and offline compact replay. No evaluation mode."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile
import time

from run_gap_range import output, source_patch
import wk_long as wk
from wk_long import check, positive, sha
import wk_long_panel as panel
from wk_long_workers import BUILD, STRICT
from wk_paths import check_cigar


DOC = panel.ROOT / "docs/handoffs/epic-6"
TEST = ["--ignored", "--exact", "cpu::excess::long::anchors::pilot::measure", "--nocapture"]
SCHEMA = "wk-anchor-development-1"
SCHEDULE = ["ordinary", "length", "chain"]
SERIAL = ["candidate", "plain", "score", "reduction", "unmasked", "direct_path", "path"]
ORDER = [(n, mode) for i in range(3) for n in (4, 10)
         for mode in SCHEDULE[i:] + SCHEDULE[:i]] + [(1, mode) for mode in SERIAL]


def reference():
    def read(name, pin):
        path = DOC / name
        check(panel.digest(path) == pin, "changed P1 " + name)
        return list(csv.DictReader(path.read_text().splitlines(), delimiter="\t"))
    loci = read("P1-loci-01/strict.tsv", "86357cc7d2b6ec5f290ded1e330a82f6ddb730fea6c6529fc53c766aacdd7b08")
    chains = read("P1-chains.tsv", "e38124b79dd529bf6b037d08e3ba37de536170ce5527858ffcb05159b099dd49")
    return [dict(locus, **chain) for locus, chain in zip(loci, chains)]


def compact(raw, pairs):
    row, = [json.loads(line[3:]) for line in raw.read_bytes().splitlines() if line.startswith(b"P2 ")]
    for case, (q, c) in zip(row.get("cases", []), pairs):
        if case["cigar"] is not None:
            count, cigar = case.pop("cigar")
            cost = case["upper"] if row["mode"] == "candidate" else case["cost"]
            check_cigar(cigar, q, c, cost, count)
            case["cigar"] = [count, sha(cigar.encode())]
        if case["features"] is not None:
            for f in (case["features"], case["comparison"][1]):
                anchors = f.pop("anchors")
                f.update(count=len(anchors), anchors_sha256=sha(wk.encode(anchors)))
    return [row]


def audit_case(case, ref, mode, proposals):
    i, optimum = int(ref["id"]), int(ref["cost"])
    upper = case["upper"]
    check(case["id"] == i and case["cost"] == (None if mode == "candidate" else optimum),
          f"ID or score mismatch {mode} {i}")
    check(positive(case["elapsed"]) and sum(case[k] for k in
          ("chain_ns", "build_ns", "proof_ns", "recovery_ns")) <= case["elapsed"], "stage time")
    if mode in ("candidate", "score", "path"):
        check(type(upper) is int and upper >= max(optimum, int(ref["forced_floor"]))
              and positive(case["chain_ns"]) and positive(case["build_ns"])
              and proposals.setdefault(i, upper) == upper, "invalid or inconsistent upper bound")
    else:
        check(upper is None and case["chain_ns"] == case["build_ns"] == 0, "unexpected proposal")
    if mode in ("path", "score"):
        d = int(ref["difference"])
        expected = ("elementary" if upper == d + bool(d) else
                    "certified" if upper == optimum else {"cheaper": optimum})
        check(case["decision"] == expected and (positive(case["proof_ns"])
              or expected == "elementary" and case["proof_ns"] == 0), "false certificate")
    else:
        check(case["decision"] is None and case["proof_ns"] == 0, "unexpected decision")
    recovery = mode == "path" and upper > optimum
    check(positive(case["recovery_ns"]) if recovery else case["recovery_ns"] == 0, "lost recovery")
    if mode in ("path", "direct_path", "candidate"):
        count, digest = case["cigar"]
        check(positive(count) and wk.digest(digest), "missing checked path")
    else:
        check(case["cigar"] is None, "unexpected path")
    if mode != "candidate":
        check(case["features"] is None and case["comparison"] is None, "unexpected diagnostic")
        return
    f = case["features"]
    ns, other = case["comparison"]
    check(positive(ns) and f["anchors_sha256"] == ref["anchors_sha256"]
          and f["count"] == int(ref["anchors"]) and f["priority"] == int(ref["min_gap_bp"])
          and f["largest_gap"] == [int(ref[k]) for k in ("uncovered_q", "uncovered_c")]
          and f["jumps"] == int(ref["min_runs"]) and f["max_jump"] == int(ref["max_jump"]), "P1 chain")
    for chain in (f, other):
        check(chain["sampled"] == [int(ref[k]) for k in ("q_seeds", "c_seeds")]
              and chain["unique_hits"] == int(ref["unique"]) and chain["repeat_hits"] == int(ref["repeated"])
              and wk.digest(chain["anchors_sha256"]), "seed counts or anchor digest")
        capped = chain is other and chain["unique_hits"] + chain["repeat_hits"] > 4096
        check(chain["status"] == ("hit_budget" if capped else "chain") and
              (chain["lis"] == chain["count"] == 0 if capped else 0 < chain["count"] <= chain["lis"] <= 4096),
              "chain status or count")


def audit(run, config, refs, proposals):
    row, = run["rows"]
    n, mode = config
    check((row["workers"], row["mode"], row["unit"]) == (n, mode, "ns")
          and row["input_sha256"] == STRICT and positive(row["setup"])
          and 0 < run["peak_bytes"] <= wk.LIMIT and wk.digest(run["raw_sha256"]), "trial metadata")
    if n == 1:
        check(len(row["cases"]) == len(refs), "missing cases")
        for case, ref in zip(row["cases"], refs):
            audit_case(case, ref, mode, proposals)
        elapsed = sum(c["elapsed"] for c in row["cases"])
    else:
        check(row["results"] == [[int(r["id"]), int(r["cost"])] for r in refs], "schedule results")
        key = "min_gap_bp" if mode == "chain" else "difference"
        order = sorted(range(len(refs)), key=lambda i: -int(refs[i][key]))
        check(row["order"] == ([] if mode == "ordinary" else order), "schedule order")
        elapsed = row["elapsed"]
        check(0 <= row["feature_ns"] < elapsed and (row["feature_ns"] == 0) == (mode == "ordinary"),
              "feature time")
    check(positive(elapsed) and row["setup"] + elapsed <= run["wall_ns"] <= wk.TIMEOUT * 10**9,
          "process budget")
    return elapsed


def run(out):
    check(out.resolve().parent == DOC and not out.exists(), "use a new file in docs/handoffs/epic-6")
    panel.check(data=panel.DATA)
    data = b"".join((panel.DATA / "pairs.tsv").read_bytes().splitlines(keepends=True)[1:17])
    check(sha(data) == STRICT, "wrong strict panel")
    pairs = [line.split(b"\t")[1:] for line in data.splitlines()]
    paths = ["tools/wk_long_anchors.py"]
    patch = source_patch(paths)
    build = subprocess.check_output(BUILD)
    exe, = [Path(r["executable"]) for r in map(json.loads, build.splitlines()) if r.get("executable")]
    check(patch == source_patch(paths), "source changed during build")
    meta = dict(schema=SCHEMA, run_id=out.stem, started_ns=time.time_ns(), host=wk.host_info(),
                revision=output("git", "rev-parse", "HEAD"), rustc=output("rustc", "-V"),
                command=sys.argv, build=BUILD, test=TEST, panel=panel.LOCK, input_sha256=STRICT,
                patch_sha256=sha(patch), lock_sha256=panel.digest(panel.ROOT / "Cargo.lock"),
                binary_sha256=panel.digest(exe), timeout_s=wk.TIMEOUT, limit_bytes=wk.LIMIT)
    refs, proposals = reference(), {}
    with out.open("xb") as f, tempfile.TemporaryDirectory() as tmp:
        f.write(wk.encode(meta) + b"\n")
        for i, (n, mode) in enumerate(ORDER):
            name = f"{i}-{n}-{mode}"
            with tempfile.TemporaryFile() as stdin:
                stdin.write(f"{n} {mode}\n".encode() + data)
                stdin.seek(0)
                try:
                    record = wk.launch(Path(tmp), [name], lambda raw: compact(raw, pairs),
                                       invocation=[exe, *TEST], stdin=stdin)
                    f.write(wk.encode(record) + b"\n")
                    f.flush()
                    elapsed = audit(record, (n, mode), refs, proposals)
                    print(name, elapsed / 1e6, "ms", flush=True)
                except Exception:
                    for ext in ("log", "jsonl"):
                        raw = Path(tmp) / f"{name}.{ext}"
                        if raw.exists():
                            with out.with_suffix(f".{name}.{ext}").open("xb") as failure:
                                failure.write(raw.read_bytes())
                    raise
        f.write(wk.encode(dict(sha256=sha(out.read_bytes()))) + b"\n")


def replay(path):
    *lines, seal = path.read_bytes().splitlines(keepends=True)
    check(json.loads(seal) == dict(sha256=sha(b"".join(lines))), "checksum")
    meta, *runs = map(json.loads, lines)
    check(meta["schema"] == SCHEMA and meta["panel"] == panel.LOCK and meta["build"] == BUILD
          and meta["test"] == TEST and meta["timeout_s"] == wk.TIMEOUT and meta["limit_bytes"] == wk.LIMIT
          and meta["input_sha256"] == STRICT and meta["host"]["power"] and meta["rustc"]
          and all(wk.digest(meta[k+"_sha256"]) for k in ("patch", "lock", "binary")), "metadata")
    check(len(runs) == len(ORDER), "missing trial")
    refs, proposals, times, serial = reference(), {}, {}, {}
    for config, record in zip(ORDER, runs):
        elapsed = audit(record, config, refs, proposals)
        times.setdefault(config, []).append(elapsed / 1e6)
        if config[0] == 1:
            serial[config[1]] = record["rows"][0]["cases"]
    for i, case in enumerate(serial["path"]):
        if case["upper"] == case["cost"]:
            check(case["cigar"] == serial["candidate"][i]["cigar"], "certified path changed")
    print("Compact development replay; no bases or CIGARs. Peak MiB", max(r["peak_bytes"] for r in runs)/2**20)
    for (n, mode), values in times.items():
        print(n, mode, "median ms", round(median(values), 3), "max", round(max(values), 3))
    print("id optimum upper gap decision build_ms proof_ms recovery_ms score_saved_ms path_saved_ms")
    for i, (score, path_case) in enumerate(zip(serial["score"], serial["path"])):
        print(i, score["cost"], score["upper"], score["upper"]-score["cost"], score["decision"],
              *(round(x / 1e6, 4) for x in (serial["candidate"][i]["elapsed"], score["proof_ns"],
                path_case["recovery_ns"], serial["plain"][i]["elapsed"]-score["elapsed"],
                serial["direct_path"][i]["elapsed"]-path_case["elapsed"])))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["run", "replay"])
    parser.add_argument("path", type=Path)
    args = parser.parse_args()
    if args.command == "run":
        run(args.path)
    replay(args.path)
