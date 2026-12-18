"""Epic 5 P2: run BiWFA development checks or replay raw/compact evidence."""
import argparse
from functools import lru_cache
import json
from pathlib import Path
import re
from statistics import median
import sys

import wk_long as wk
from wk_long import check, positive, sha


SCHEMA = "wk-paths-dev-1"
SEED = 20261218
EDGES = [1, 2, 3, 4, 5, 10, 16, 32, 64, 287, 288, 289]
JOBS = [["paths", str(i)] for i in range(10 + len(EDGES))]
ARMS = ("forward", "profiled", "swapped")
CLOCKS = ("score", "owned", "traceback", "encode", "validate")
MASK = 2**64 - 1
DNA = b"ACGT"


def words(state):
    while True:
        state = (state + 0x9e3779b97f4a7c15) & MASK
        z = ((state ^ (state >> 30)) * 0xbf58476d1ce4e5b9) & MASK
        z = ((z ^ (z >> 27)) * 0x94d049bb133111eb) & MASK
        yield (z ^ (z >> 31)) >> 32


@lru_cache(maxsize=6)
def background(trial):
    rng = words(SEED + trial)
    return bytes(DNA[next(rng) % 4] for _ in range(100000))


def inputs(trial, edits):
    # Independent reproduction of the appendix. Skip straight to the state
    # after the cached background so replay needs no Rust, C or external DNA.
    query = background(trial)
    rng = words(SEED + trial + len(query) * 0x9e3779b97f4a7c15)
    subs, deleted, inserted = edits
    candidate = bytearray(query[:25000] + query[25000+deleted:75000])
    candidate.extend(DNA[next(rng) % 4] for _ in range(inserted))
    candidate.extend(query[75000:])
    positions = list(range(len(candidate)))
    for i in range(subs):
        j = i + next(rng) % (len(candidate) - i)
        positions[i], positions[j] = positions[j], positions[i]
        pos = positions[i]
        alt = candidate[pos]
        while alt == candidate[pos]:
            alt = DNA[next(rng) % 4]
        candidate[pos] = alt
    return query, bytes(candidate)


def check_cigar(cigar, query, candidate, cost, runs):
    q = c = total = count = offset = 0
    previous = None
    for match in re.finditer(r"([1-9][0-9]*)([=XID])", cigar):
        n, op = int(match[1]), match[2]
        check(match.start() == offset and op != previous, "malformed CIGAR")
        previous, offset = op, match.end()
        count += 1
        if op == "=":
            check(query[q:q+n] == candidate[c:c+n], "false match")
        elif op == "X":
            check(all(a != b for a, b in zip(query[q:q+n], candidate[c:c+n])), "false mismatch")
            total += n
        else:
            total += n + 1
        if op != "D":
            q += n
        if op != "I":
            c += n
    check((offset, count, q, c, total) == (len(cigar), runs, len(query), len(candidate), cost),
          "truncated CIGAR, wrong endpoints, run count or affine cost")


def compact(raw):
    header, *rows = map(json.loads, raw.read_bytes().splitlines())
    for row in rows:
        query, candidate = inputs(row["trial"], header["edits"])
        cigars = []
        for arm in ARMS:
            path = row[arm]
            cigar = path.pop("cigar")
            check(len(cigar) == path["bytes"], "CIGAR byte count")
            q, c = (candidate, query) if arm == "swapped" else (query, candidate)
            check_cigar(cigar, q, c, row["cost"], path["runs"])
            cigars.append(cigar)
        row["cigars_sha256"] = sha(wk.encode(cigars))
    return [header, *rows]


def audit(meta, case, run, ref):
    header, *rows = run["rows"]
    edits = ref[5*case][3:6] if case < 10 else [EDGES[case-10], 0, 0]
    check(header["case"] == case and header["edits"] == edits and header["seed"] == SEED
          and header["workers"] == 1 and header["unit"] == "ns" and header["profile"] == "release"
          and header["wfa2"] == "2.3.5" and header["rustc"] == meta["rustc"]
          and positive(header["score_setup"]) and positive(header["path_setup"])
          and wk.digest(run["raw_sha256"]), "wrong path configuration")
    check(positive(run["peak_bytes"]) and run["peak_bytes"] <= wk.LIMIT
          and positive(run["wall_ns"]) and run["wall_ns"] <= wk.TIMEOUT * 10**9, "process budget")
    check(len(rows) == 6, "missing or extra trial")
    elapsed = header["score_setup"] + header["path_setup"]
    for trial, row in enumerate(rows):
        index = case*5 + trial - 1
        pair_id = (index if trial else 50+case) if case < 10 else case*6 + trial
        check(type(row["trial"]) is int and row["trial"] == trial and row["id"] == pair_id
              and row["status"] == "complete", "trial order, ID or status")
        q, c = inputs(trial, edits)
        digest = sha(f"id\tquery\tcandidate\n{pair_id}\t".encode() + q + b"\t" + c + b"\n")
        check(digest == row["input_sha256"], "input digest")
        if trial and case < 10:
            check(meta["singles"][index] == digest and ref[index][:3] == [trial, len(q), len(c)]
                  and row["cost"] == ref[index][-1], "pilot disagreement")
        elif trial:
            check(row["cost"] == edits[0], "edge probe disagreement")
        sub, delete, insert = edits
        check(type(row["cost"]) is int and abs(len(q)-len(c)) + int(len(q) != len(c))
              <= row["cost"] <= sub+delete+insert+bool(delete)+bool(insert), "cost bounds")
        check(wk.digest(row["cigars_sha256"]), "invalid CIGAR digest")
        for arm in ARMS:
            path = row[arm]
            ends = (len(c), len(q)) if arm == "swapped" else (len(q), len(c))
            check((path["query_end"], path["candidate_end"]) == ends
                  and positive(path["runs"]) and positive(path["bytes"])
                  and 2*path["runs"] <= path["bytes"] <= 7*path["runs"], "path endpoints or size")
            check(type(path["rescored"]) is bool, "missing score verification status")
        check(row["forward"]["rescored"] == row["profiled"]["rescored"], "inconsistent verification")
        check(all(positive(row[k]) for k in CLOCKS), "stage timing")
        elapsed += sum(row[k] for k in CLOCKS)
    check(elapsed <= run["wall_ns"], "stages exceed wall time")
    measured = rows[1:]
    owned = median(r["owned"] for r in measured)
    return dict(case=case, edits="/".join(map(str, edits)),
                **{k+"_ms": median(r[k] for r in measured)/1e6 for k in CLOCKS},
                p95_owned_ms=max(r["owned"] for r in measured)/1e6,
                cold_owned_ms=rows[0]["owned"]/1e6, setup_ms=header["path_setup"]/1e6,
                pairs_s=1e9/owned, bases_s=(len(q)+len(c))*1e9/owned,
                rescored=sum(r["forward"]["rescored"] for r in measured),
                all_rescored=sum(r[a]["rescored"] for r in rows for a in ARMS),
                cigar_bytes=median(r["forward"]["bytes"] for r in measured),
                peak_mib=run["peak_bytes"]/2**20)


def smoke(out):
    check(sys.platform in ("darwin", "linux"), "measurement requires Darwin or Linux wait4")
    wk.fresh(out)
    meta = wk.metadata(out, None, SCHEMA)
    wk.verify_header(meta, SCHEMA)
    records, ref = [meta], wk.reference()
    for case, cmd in enumerate(JOBS):
        run = wk.launch(out, cmd, compact)
        audit(meta, case, run, ref)
        records.append(run)
        print("Checked", *cmd, flush=True)
    wk.save_records(out, records)


def replay(path, save=None):
    data, meta, runs = wk.load_records(path, JOBS, SCHEMA, compact)
    ref = wk.reference()
    summary = [audit(meta, i, run, ref) for i, run in enumerate(runs)]
    if save:
        with save.open("xb") as f:
            f.write(data)
    return summary


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("smoke").add_argument("--out", required=True, type=Path)
    report = commands.add_parser("replay")
    report.add_argument("path", type=Path)
    report.add_argument("--save", type=Path)
    args = parser.parse_args()
    if args.command == "smoke":
        smoke(args.out)
    else:
        rows = replay(args.path, args.save)
        print("Development only: 50 pilot + 60 additional edge pairs, both orientations.")
        print("Replayed raw CIGARs." if args.path.is_dir() else "Compact records; no raw CIGARs.")
        print(*rows[0], sep="\t")
        for row in rows:
            print(*(round(v, 6) if isinstance(v, float) else v for v in row.values()), sep="\t")
