"""Epic 5 P5A: ordinary Metal development trials and device-free replay."""
import argparse
import hashlib
import json
from pathlib import Path
from statistics import median
import tempfile

import wk_long as wk
import wk_long_excess as p3
from wk_long import check, encode, positive, sha


SCHEMA = "wk-long-metal-dev-1"
SEED = 20266218
ARMS = ["wfa2", "reduce", "byte", "two_bit"]
ARGS = ["--exact", "cpu::diagnostic::metal::measure", "--ignored"]
# (length, edit, argument). S is resolved from the first empty-batch probe.
# Exercise misses at both ends, with bypasses interleaved. No oracle costs
# or labels are passed to the scorer.
EDGES = [
    [100000, "subs", "S+1"], [100000, "subs", 0], [100000, "point", 99999],
    [100000, "gap", "S-1"], [100000, "reverse", "S"],
    [100000, "point", 65535], [100000, "point", 65536], [99997, "point", 99996],
    [100000, "subs", "S-1"], [100000, "subs", "S"],
    [100000, "reverse", "S-1"], [100000, "gap", "S"],
    [0, "subs", 0], [3, "gap", 3], [65535, "point", 65534],
    [65536, "point", 65535], [100000, "subs", "S+1"],
]
# Name -> number of pairs, matched CPU / recovery workers. Nested prefixes.
PANELS = {"empty": [0, 1], "single": [1, 1], "edges": [len(EDGES), 1],
          **{f"bound{n}": [n, 10] for n in (8, 32, 64, 128)},
          "inline128": [128, 1], "low128": [128, 10]}
JOBS = [[k] for k in PANELS]
CONFIG = dict(build=["gpu,wfa2" if arg == "wfa2" else arg for arg in p3.BUILD],
              worker=ARGS, seed=SEED, cases=EDGES, panels=PANELS)


def fixtures(name, limit):
    n, workers = PANELS[name]
    cases = EDGES if name == "edges" else [[100000, "subs", 100 if name == "low128" else "S"]]*n
    base = 1000 if name == "edges" else 2000 if name == "low128" else 0
    data = bytearray(f"{workers}\n".encode())
    manifest = []
    for i, (length, kind, arg) in enumerate(cases):
        k = {"S": limit, "S-1": limit-1, "S+1": limit+1}.get(arg, arg)
        seed = SEED + base + i
        ident = (0xffffffff - (base+i)*2654435761) & 0xffffffff
        q = hashlib.shake_256(str(seed).encode()).digest(length).translate(b"ACGT"*64)
        c = bytearray(q)
        if kind in ("gap", "reverse"):
            cut = (length-k)//2
            del c[cut:cut+k]
            if kind == "reverse":
                q, c = c, q
            cost = k + 1
        else:
            positions = [arg] if kind == "point" else [
                (2*j+1)*length//(2*k) for j in range(k)]
            for pos in positions:
                c[pos] = b"CGTA"[b"ACGT".index(c[pos])]
            cost = len(positions)
        data.extend(b"%d\t%s\t%s\n" % (ident, q, c))
        # Check these fixture targets against WFA2; never assume the planted
        # path on arbitrary sequences is optimal.
        manifest.append([ident, len(q), len(c), cost])
    return data, manifest


def compact(raw):
    h, *rows = [json.loads(line[3:]) for line in raw.read_bytes().splitlines()
                if line.startswith(b"P5 ")]
    for row in rows:
        if "scratch" in row:  # P5B's final retained-buffer record
            continue
        row["scores"] = sha(encode(row.pop("results")))
        if "raw" in row and row["trial"] != 12:
            row["raw_sha256"] = sha(encode(row.pop("raw")))
    return [h, *rows]


def header(meta, schema):
    p3.header(meta, schema, **CONFIG)


def capacity(device):
    g = device["granted"]
    check(device["name"] and all(positive(v) and v <= device["adapter"][k] for k, v in g.items()),
          "invalid grant")
    s = max(0, ((g["storage"]-64)//28-3)//2)//32*32
    row = (2*s+3)*4
    size = ((3*row+15)//16 + 2*((2*row+15)//16) + 1)*16
    check(0 < s < 2000 and device["limit"] == s and device["workgroup_bytes"] == size
          and size <= g["storage"] and device["pairs_per_group"] == 1
          and device["lanes"] == 64 <= min(g["width"], g["invocations"])
          and g["storage_buffers"] >= 3, "invalid shader capacity")
    # One synchronous submission, no global scratch or query data. Require
    # even the largest byte panel to fit in one dispatch on this grant.
    binding = min(g["binding"], g["buffer"], 2**31-2)
    check(min(g["groups"], binding//20, binding//12, binding//200000) >= 128,
          "insufficient batch capacity")
    return s


def check_trace(row, raw, manifest):
    t = row["trace"]
    p = t["phases"]
    n = len(raw)
    bases = sum(sum(manifest[i][1:3]) for i, _, _ in raw)
    per_word = 4 if row["arm"] == "byte" else 16
    check(t["copies"] == dict(input_bytes=20*n, base_bytes=4*((bases+per_word-1)//per_word),
                              score_bytes=12*n, timestamp_bytes=0)
          and p["dispatches"] == int(n > 0) and p["gpu_compute_ns"] is None
          and p["invalid_timestamp_count"] == 0, "wrong transfers or dispatch count")
    stages = [p[k+"_ns"] for k in ("packing", "staging", "encoding", "submission", "waiting",
                                     "readback", "decoding")]
    check(all(type(v) is int and v >= 0 for v in stages + [t["gpu_ns"], t["merge_ns"], t["bypass_ns"]])
          and (sum(stages) > 0) == bool(n) and sum(stages) <= t["gpu_ns"]
          and (t["bypass_ns"] > 0) == bool(row["bypassed"])
          and t["gpu_ns"]+t["merge_ns"]+t["bypass_ns"]+row["recovery_ns"] <= row["wall"],
          "invalid phase timing")


def audit(meta, name, run, device):
    p3.budget(run)
    h, *rows = run["rows"]
    limit = capacity(device)
    data, manifest = fixtures(name, limit)
    check(h["device"] == device and h["workers"] == PANELS[name][1] and h["unit"] == "ns"
          and h["arms"] == ARMS and h["rustc"] == meta["rustc"] and h["wfa2"] == "2.3.5"
          and len(h["setup"]) == 3 and all(map(positive, h["setup"]))
          and h["input_sha256"] == sha(data), "wrong configuration or input")
    oracle = [[ident, cost] for ident, _, _, cost in manifest]
    check(encode(h["oracle"]) == encode(oracle), "fixture cost or ID disagreement")
    raw = [[i, ident, cost if cost <= limit else None]
           for i, (ident, q, c, cost) in enumerate(manifest) if abs(q-c) < limit]
    misses = sum(c is None for _, _, c in raw)
    scores, statuses = sha(encode(oracle)), sha(encode(raw))
    trials = [12] if not manifest else range(13)
    check(len(rows) == len(trials)*len(ARMS), "incomplete trials")
    for pos, row in enumerate(rows):
        t, j = divmod(pos, len(ARMS))
        trial = trials[t]
        offset = ((trial-2)//2) % len(ARMS) if 2 <= trial < 12 else 0
        order = ARMS[offset:] + ARMS[:offset]
        arm = order[~j if trial % 2 else j]
        check(row["arm"] == arm and row["trial"] == trial and row["scores"] == scores
              and positive(row["wall"]), "trial order, results or time")
        gpu = arm in ARMS[2:]
        check(("trace" in row) == (gpu and trial == 12)
              and ("raw" in row) == (gpu and trial == 12)
              and ("raw_sha256" in row) == (gpu and trial != 12), "unexpected route fields")
        if gpu:
            check(row["completed"] == len(raw)-misses and row["bypassed"] == len(oracle)-len(raw)
                  and row["recovered"] == misses and type(row["recovery_ns"]) is int
                  and 0 <= row["recovery_ns"] <= row["wall"]
                  and bool(row["recovery_ns"]) == bool(misses), "missing recovery or bypass")
            if trial == 12:
                check(encode(row["raw"]) == encode(raw), "raw status mismatch")
                check_trace(row, raw, manifest)
            else:
                check(row["raw_sha256"] == statuses, "raw status mismatch")
    check(sum(h["setup"])+sum(r["wall"] for r in rows) <= run["wall_ns"], "process time")


def smoke(out):
    wk.fresh(out)
    meta = p3.prepare(out, schema=SCHEMA, extra=["tools/wk_long_metal.py",
                                                "tools/test_wk_long_metal.py"], **CONFIG)
    header(meta, SCHEMA)
    device = None
    runs = []
    for name in PANELS:
        with tempfile.TemporaryFile(dir=out) as f:
            f.write(fixtures(name, capacity(device) if device else 0)[0])
            f.seek(0)
            run = wk.launch(out, [name], compact, invocation=[out/"worker", *ARGS], stdin=f)
        if device is None:
            device = run["rows"][0]["device"]
            print(device, flush=True)
        audit(meta, name, run, device)
        runs.append(run)
        print("Checked", name, flush=True)
    wk.save_records(out, [meta, *runs])


def replay(path, save=None):
    data, meta, runs = wk.load_records(path, JOBS, SCHEMA, compact, verify=header)
    device = runs[0]["rows"][0]["device"]
    for name, run in zip(PANELS, runs):
        audit(meta, name, run, device)
    if save:
        with save.open("xb") as f:
            f.write(data)
    return runs


def report(runs):
    print("Synthetic development only; median/p95 ms; paired control/Metal, ms saved, W/L")
    device = runs[0]["rows"][0]["device"]
    print(device)
    for name, run in zip(PANELS, runs):
        h, *rows = run["rows"]
        print(name, "workers", h["workers"], "RSS MiB", round(run["peak_bytes"]/2**20, 2),
              "setup ms (CPU/byte/packed)", [round(v/1e6, 4) for v in h["setup"]])
        if name == "empty":
            continue
        n = len(h["oracle"])
        bases = sum(q+c for _, q, c, _ in fixtures(name, device["limit"])[1])
        times = {arm: [r["wall"]/1e6 for r in rows if r["arm"] == arm and 2 <= r["trial"] < 12]
                 for arm in ARMS}
        for arm, values in times.items():
            rate = 1000/median(values)
            print(f"  {arm} {median(values):.4f}/{max(values):.4f} {n*rate:.1f} pairs/s "
                  f"{bases*rate:.0f} bases/s")
            if arm in ARMS[2:]:
                trace = next(r for r in rows if r["arm"] == arm and r["trial"] == 12)
                print("    complete/bypass/recover", trace["completed"], trace["bypassed"],
                      trace["recovered"], "host trace ns", trace["trace"])
                for control in ARMS[:2]:
                    paired = list(zip(times[control], values))
                    ratios = [a/b for a, b in paired]
                    print(f"    {control} {median(ratios):.3f} "
                          f"{median(a-b for a, b in paired):+.4f} "
                          f"{sum(r > 1.05 for r in ratios)}/{sum(r < 1/1.05 for r in ratios)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("smoke").add_argument("--out", type=Path, required=True)
    reader = commands.add_parser("replay")
    reader.add_argument("path", type=Path)
    reader.add_argument("--save", type=Path)
    args = parser.parse_args()
    if args.action == "smoke":
        smoke(args.out)
    else:
        report(replay(args.path, args.save))
