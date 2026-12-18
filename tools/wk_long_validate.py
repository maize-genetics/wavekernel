"""P5: fresh, per-locus CLI latency on the 28 already scored P6 pairs only."""
import argparse
from collections import Counter
import json
from math import ceil
from pathlib import Path
from statistics import median
import sys
import tempfile
import time

from run_gap_range import output, source_patch
import wk_long_compare as p4
import wk_long_panel as p6
from wk_long import check, encode, sha, digest


DOC = p4.cli.DOC
EVIDENCE = DOC / "P5-cli-01.jsonl"
ARMS = [p4.ARMS["plain-score"], p4.ARMS["plain-path"]]
CONFIG = dict(schema="wk-p5-cli-development-1", p6=p6.LOCK, build=p4.BUILD,
              commands=[a.command for a in ARMS], workers=1, unit="ns",
              settings={k: p4.settings(k) for k in p6.TARGET},
              timeout_s=p4.wk.TIMEOUT, limit_bytes=p4.wk.LIMIT)


def cases(local=False):
    # No option for a new panel or alternate split.
    rows = p6.check(data=p6.DATA if local else None)
    groups = p4.cli.expected()
    for name, n in p6.TARGET.items():
        refs = groups[name]
        check(len(refs) == n, "changed stratum")
        for ref in refs:
            r = rows[ref[0]]
            check(r["cell"] == name and int(r["chrom"]) in p6.CHROMS and
                  [int(r["id"]), *p6.wk.lengths(r)] == ref[:3], "P6 input order")
            yield r, ref


def input_hash(r):
    return sha(encode([r["id"], r["query_sha256"], r["candidate_sha256"]]))


def run(path):
    check(path.resolve().parent == DOC and not path.exists(), "use a fresh Epic 6 filename")
    loci = list(cases(local=True))
    sources = [*p4.SOURCES, "tools/wk_long_validate.py"]
    patch = source_patch(sources)
    exe = p4.build(p4.BUILD)
    check(patch == source_patch(sources), "changed source")
    meta = dict(CONFIG, run_id=path.stem, command=sys.argv, host=p4.wk.host_info(),
                revision=output("git", "rev-parse", "HEAD"), patch_sha256=sha(patch),
                rustc=output("rustc", "-V"), binary_sha256=p6.digest(exe),
                lock_sha256=p6.digest(p6.ROOT / "Cargo.lock"), started_ns=time.time_ns())
    with path.open("xb") as f:
        def save(row):
            f.write(encode(row) + b"\n")
            f.flush()
        save(meta)
        for r, ref in loci:
            name = r["cell"]
            with tempfile.TemporaryDirectory() as scratch:
                tmp = Path(scratch)
                lines = p4.lines_for(name, [ref])
                _, q, c = lines[0].split(b"\t")
                check((sha(q), sha(c)) == (r["query_sha256"], r["candidate_sha256"]), "input digests")
                for src, dest in zip(p4.cli.inputs(tmp, "src", lines), ("q.fa", "r.fa")):
                    src.rename(tmp / dest)
                for arm in ARMS:
                    spec = (name, 1, 0, arm)
                    try:
                        trial = p4.launch(tmp, {"wavekernel": exe}, spec, lines, [ref], input_hash(r))
                        save(dict(trial, result=ref, founder=r["founder"]))
                    except Exception as exc:
                        save(dict(id=ref[0], arm=arm.name, error=str(exc),
                                  status="timeout" if isinstance(exc, TimeoutError) else "failed",
                                  logs=[p.read_text(errors="replace") for p in tmp.glob("*.log")]))
                        raise
        save(dict(sha256=sha(path.read_bytes())))


def replay(path=EVIDENCE):
    *body, seal = path.read_bytes().splitlines(keepends=True)
    check(json.loads(seal) == dict(sha256=sha(b"".join(body))), "incomplete run or seal")
    meta, *runs = map(json.loads, body)
    check(all(meta.get(k) == v for k, v in CONFIG.items()) and meta["host"]["power"]
          and len(meta["revision"]) == 40 and meta["rustc"]
          and all(digest(meta[k+"_sha256"]) for k in ("patch", "binary", "lock")), "build or settings")
    loci = list(cases())
    check(len(runs) == len(loci)*2, "missing trial")
    for (r, ref), score, path_run in zip(loci, runs[::2], runs[1::2]):
        for trial, arm in zip((score, path_run), ARMS):
            check(trial["result"] == ref and trial["founder"] == r["founder"], "locus or cost")
            p4.audit(trial, (r["cell"], 1, 0, arm), [ref], input_hash(r), {})
    print("Compact P6 CLI checks only; no base replay. Child wall ms across distinct pairs.")
    print("cell founder n score_median score_p95 path_median path_p95 total")
    for cell in p6.TARGET:
        for founder in ("all", *p6.gaps.FOUNDERS):
            group = [r for r in runs if r["panel"] == cell and founder in ("all", r["founder"])]
            if not group:
                continue
            values = []
            for arm in ARMS:
                ns = sorted(r["wall_ns"] for r in group if r["arm"] == arm.name)
                values.extend([median(ns), ns[ceil(.95*len(ns))-1]])
            print(cell, founder, len(group)//2, *(round(n/1e6, 3) for n in
                  [*values, sum(r["wall_ns"] for r in group)]))
    print(Counter(r["status"] for r in runs), "total s", sum(r["wall_ns"] for r in runs)/1e9,
          "peak MiB", max(r["peak_bytes"] for r in runs)/2**20)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("run").add_argument("path", type=Path)
    commands.add_parser("replay").add_argument("path", type=Path, nargs="?", default=EVIDENCE)
    args = parser.parse_args()
    if args.command == "run":
        run(args.path)
    replay(args.path)
