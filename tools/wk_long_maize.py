"""P6 cold development feasibility only. Compact replay needs no assemblies."""
import argparse
import json
from pathlib import Path
import re
from statistics import median
import tempfile

import wk_long as wk
import wk_long_panel as panel
from wk_long import check, positive
from wk_paths import check_cigar


SCHEMA = "wk-long-maize-dev-1"
SOURCES = ["tools/wk_long_panel.py", "tools/wk_long_maize.py", "tools/test_wk_long_maize.py"]
# Post-run regression check only. Optimal CIGARs need not be unique.
SCORES = "6b210fba274b8b3ad61a7d4cb46e5dc5ce7006f0b741341c73f209a31498c39b"


def longest_gap(cigar, query, candidate):
    # A gap can slide by one base across an adjacent match when the
    # newly aligned base is identical. This is a sufficient, local test.
    ops = [(int(n), op) for n, op in re.findall(r"(\d+)([=XID])", cigar)]
    q = c = 0
    longest = None
    for i, (n, op) in enumerate(ops):
        if op in "ID" and (longest is None or n > longest["bp"]):
            seq, pos = (query, q) if op == "I" else (candidate, c)
            left = i > 0 and ops[i-1][1] == "=" and seq[pos-1] == seq[pos+n-1]
            right = i+1 < len(ops) and ops[i+1][1] == "=" and seq[pos] == seq[pos+n]
            longest = dict(op=op, bp=n, q=q, c=c, slide_left=left, slide_right=right)
        if op != "D":
            q += n
        if op != "I":
            c += n
    return longest


def compact(raw, pairs):
    row = json.loads(raw.read_bytes())
    ident, query, candidate = pairs[row["id"]].rstrip(b"\n").split(b"\t")
    check(ident == str(row["id"]).encode(), "input order")
    path = row["path"]
    cigar = path.pop("cigar")
    check(len(cigar) == path["bytes"], "CIGAR bytes")
    check_cigar(cigar, query, candidate, row["cost"], path["runs"])
    path.update(sha256=wk.sha(cigar.encode()), longest=longest_gap(cigar, query, candidate))
    return [row]


def audit(meta, locus, run):
    row, = run["rows"]
    check(row["workers"] == 1 and row["unit"] == "ns" and row["profile"] == "release"
          and row["wfa2"] == "2.3.5" and row["rustc"] == meta["rustc"], "configuration")
    check(row["status"] == "complete" and str(row["id"]) == locus["id"]
          and all(row[k] == locus[k] for k in ("query_sha256", "candidate_sha256")), "wrong input or status")
    check(wk.digest(run["raw_sha256"]) and positive(run["wall_ns"])
          and run["wall_ns"] <= wk.TIMEOUT*10**9 and positive(run["peak_bytes"])
          and run["peak_bytes"] <= wk.LIMIT, "process budget")
    clocks = [row[k] for k in ("setup", "score", "owned")]
    check(all(map(positive, clocks)) and sum(clocks) <= run["wall_ns"], "invalid timing")
    q, c = panel.wk.lengths(locus)
    path, cost, d = row["path"], row["cost"], abs(q-c)
    check(type(cost) is int and cost == row["path_cost"] and d+int(d > 0) <= cost <= max(q, c)+int(d > 0)
          and (path["query_end"], path["candidate_end"]) == (q, c)
          and type(path["rescored"]) is bool and wk.digest(path["sha256"])
          and positive(path["runs"]) and 2*path["runs"] <= path["bytes"] <= 7*path["runs"],
          "invalid path or score")
    gap = path["longest"]
    if gap is None:
        check(d == 0, "missing gap")
    else:
        check(gap["op"] in ("I", "D") and positive(gap["bp"]) and gap["bp"] < cost
              and 0 <= gap["q"] <= q-gap["bp"]*(gap["op"] == "I")
              and 0 <= gap["c"] <= c-gap["bp"]*(gap["op"] == "D")
              and all(type(gap[k]) is bool for k in ("slide_left", "slide_right")), "gap bounds")
    return dict(id=row["id"], cell=locus["cell"], founder=locus["founder"], q=q, c=c,
                cost=cost, excess=cost-d, score_ms=row["score"]/1e6, path_ms=row["owned"]/1e6,
                peak_mib=run["peak_bytes"]/2**20, longest=gap)


def smoke(out, data):
    rows = panel.check(data=data)
    pairs = (data / "pairs.tsv").read_bytes().splitlines(keepends=True)[1:]
    wk.fresh(out)
    meta = wk.metadata(out, None, SCHEMA, extra_paths=SOURCES)
    meta["panel"] = panel.LOCK
    wk.verify_header(meta, SCHEMA)
    records = [meta]
    for locus, pair in zip(rows, pairs):
        cmd = ["maize-dev", locus["id"]]
        with tempfile.TemporaryFile(dir=data) as stdin:
            stdin.write(pair)
            stdin.seek(0)
            run = wk.launch(out, cmd, lambda raw: compact(raw, pairs), stdin=stdin)
        print(audit(meta, locus, run), flush=True)
        records.append(run)
    wk.save_records(out, records)


def replay(path, data=panel.DATA, save=None):
    local = path.is_dir()
    loci = panel.check(data=data if local else None)
    jobs = [["maize-dev", r["id"]] for r in loci]
    pairs = (data / "pairs.tsv").read_bytes().splitlines(keepends=True)[1:] if local else None
    body, meta, runs = wk.load_records(path, jobs, SCHEMA, lambda raw: compact(raw, pairs))
    check(meta["panel"] == panel.LOCK, "wrong development lock")
    rows = [audit(meta, r, run) for r, run in zip(loci, runs)]
    check(wk.sha(wk.encode([[r["id"], r["cost"]] for r in rows])) == SCORES, "ordered costs")
    if save:
        check(local, "export only after full path replay")
        with save.open("xb") as f:
            f.write(body)
    return rows


def report(rows):
    for cell in panel.TARGET:
        group = [r for r in rows if r["cell"] == cell]
        for founder in ("all", *panel.gaps.FOUNDERS):
            subset = [r for r in group if founder in ("all", r["founder"])]
            if subset:
                print(cell, founder, len(subset), "median",
                      {k: median(r[k] for r in subset) for k in ("cost", "excess", "score_ms", "path_ms")},
                      "max MiB", max(r["peak_mib"] for r in subset))
        for r in group:
            print(r)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    run = commands.add_parser("smoke")
    run.add_argument("--out", required=True, type=Path)
    verify = commands.add_parser("replay")
    verify.add_argument("path", type=Path)
    verify.add_argument("--save", type=Path)
    for cmd in (run, verify):
        cmd.add_argument("--data", type=Path, default=panel.DATA)
    args = parser.parse_args()
    if args.command == "smoke":
        smoke(args.out, args.data)
    else:
        print("Raw path replay" if args.path.is_dir() else "Compact evidence only; no CIGAR replay")
        report(replay(args.path, args.data, args.save))
