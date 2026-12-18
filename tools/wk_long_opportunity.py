"""Epic 6 P6: reconstruct the P2 candidate jobs and bound removable work."""
import argparse
from collections import Counter
import json
from pathlib import Path
from statistics import median

from wk_long import check, encode, sha
import wk_long_anchors as p2
import wk_long_dots as dots
import wk_long_panel as panel


DEFAULT = p2.DOC / "P6-segments-01.jsonl"
TRACE = p2.DOC / "P2-anchors-01.jsonl"
PIN = "bff4755a39ada79be8dc35fa7e3f4964f3486926e368aa726af5cc91faebdcd4"


def generate(path):
    check(path.resolve().parent == p2.DOC and not path.exists(), "use a fresh Epic 6 path")
    panel.check(data=panel.DATA)
    data = b"".join((panel.DATA/"pairs.tsv").read_bytes().splitlines(keepends=True)[1:17])
    check(sha(data) == p2.STRICT, "wrong development inputs")
    rows = []
    for ref, line in zip(p2.reference(), data.splitlines()):
        ident, q, c = line.split(b"\t")
        windows = [Counter() for _ in range((len(q)+999)//1000)]
        _, _, (_, _, chain) = dots.seeds(q, c, windows)
        check(int(ident) == int(ref["id"]) and sha(encode(chain)) == ref["anchors_sha256"],
              "P1/P2 chain drift")
        # Include both ends, zero-by-zero spaces and one-sided segments. No bases.
        spaces = [[x-u-dots.K, y-v-dots.K] for (u, v), (x, y) in
                  zip([(-dots.K, -dots.K)]+chain, chain+[(len(q), len(c))])]
        rows.append(dict(id=int(ident), spaces=spaces))
    with path.open("xb") as f:
        for row in rows:
            f.write(encode(row)+b"\n")


def replay(path):
    check(panel.digest(TRACE) == PIN, "changed P2 trace")
    _, *runs, _ = map(json.loads, TRACE.read_bytes().splitlines())
    refs, proposals, cases, scheduling = p2.reference(), {}, {}, []
    check(len(runs) == len(p2.ORDER), "missing P2 run")
    for config, run in zip(p2.ORDER, runs):
        p2.audit(run, config, refs, proposals)
        row, = run["rows"]
        if config[0] == 1:
            cases[config[1]] = row["cases"]
        elif config[1] == "chain":
            scheduling.append(row)
    rows = list(map(json.loads, path.read_bytes().splitlines()))
    check(len(rows) == len(refs), "missing locus")
    jobs = []
    for row, ref in zip(rows, refs):
        i = int(ref["id"])
        spaces = row["spaces"]
        check(row["id"] == i and len(spaces) == int(ref["anchors"])+1, "ID or anchor count")
        x = y = 0
        anchors = []
        for j, (q, c) in enumerate(spaces):
            check(all(type(v) is int and v >= 0 for v in (q, c)), "invalid segment")
            if q or c:
                jobs.append((i, j, q, c))
            x, y = x+q, y+c
            if j < len(spaces)-1:
                anchors.append([x, y])
                x, y = x+dots.K, y+dots.K
        check((x, y) == (int(ref["q"]), int(ref["c"]))
              and sha(encode(anchors)) == ref["anchors_sha256"], "changed partition")
    return jobs, cases, scheduling


def summarize(jobs):
    sizes = sorted(max(q, c) for _, _, q, c in jobs)
    ordinary = [(q, c) for _, _, q, c in jobs if abs(q-c) < 288]
    tiled = [(q, c) for _, _, q, c in jobs if 14001 <= max(q, c) <= 100000
             and 6001 <= abs(q-c) <= 10000]
    # A substitution-only common length plus one terminal gap is feasible.
    guaranteed = sum(max(q, c)+int(q != c) <= 288 for q, c in ordinary)
    return dict(jobs=len(jobs), one_sided=sum(not q or not c for _, _, q, c in jobs),
                bases=sum(q+c for _, _, q, c in jobs), median=median(sizes),
                p95=sizes[(95*len(sizes)-1)//100], largest=max(jobs, key=lambda r: max(r[2:])),
                ordinary=len(ordinary), guaranteed=guaranteed, tiled=len(tiled))


def report(jobs, cases, scheduling):
    for i, case in enumerate(cases["score"]):
        print(i, case["decision"], summarize([r for r in jobs if r[0] == i]))
    print("pooled", summarize(jobs))
    print("certified", [r["id"] for r in cases["score"] if r["upper"] == r["cost"]])
    for mode, control in [("score", "unmasked"), ("path", "direct_path")]:
        rows = cases[mode]
        wall, seed, build, proof, recovery = [sum(r[k] for r in rows) for k in
            ("elapsed", "chain_ns", "build_ns", "proof_ns", "recovery_ns")]
        baseline = sum(r["elapsed"] for r in cases[control])
        print(mode, "wall, chain, build, proof, recovery, CPU ms",
              *(round(ns/1e6, 4) for ns in (wall, seed, build, proof, recovery, baseline)))
        print("free chain speedup", wall/(wall-seed),
              "CPU / route with free chain AND build", baseline/(wall-seed-build))
    for n in (4, 10):
        rows = [row for row in scheduling if row["workers"] == n]
        print(n, "workers; best free features + sorting speedup",
              max(r["elapsed"]/(r["elapsed"]-r["feature_ns"]) for r in rows))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("generate").add_argument("path", type=Path)
    commands.add_parser("replay").add_argument("path", type=Path, nargs="?", default=DEFAULT)
    args = parser.parse_args()
    if args.command == "generate":
        generate(args.path)
    report(*replay(args.path))
