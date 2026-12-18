"""Epic 5 P5B: tiled long-gap feasibility and stdlib-only replay."""
import argparse
import hashlib
from pathlib import Path
from statistics import median
import tempfile

import wk_long as wk
import wk_long_excess as p3
import wk_long_metal as ordinary
from wk_long import check, encode, positive, sha


SCHEMA = "wk-long-tiled-dev-1"
SEED = 20270218
ARGS = ["--exact", "gpu::excess::chunks::long::measure", "--ignored"]
ARMS = ["wfa2", "reduce", "cap640", "tiled"]
# Longer length, gap, substitutions. Alternate orientation by input index.
EDGES = [[n, 7000, 93] for n in (25000, 50000, 100000)] + [
    [100000, 6001, 0], [100000, 10000, 93], [99999, 7000, 0],
    [100000, 7000, 638], [100000, 7000, 639],
    [100000, 7000, 640], [100000, 7000, 640]]
PANELS = {"edges": EDGES, "selected": [[100000, 7000, 93]]*64}
JOBS = [[name] for name in PANELS]
CONFIG = dict(build=ordinary.CONFIG["build"], worker=ARGS, seed=SEED, cases=EDGES, panels=PANELS)


def payload(name):
    data = bytearray(f"{name}\n10\n".encode())
    for i, (n, gap, subs) in enumerate(PANELS[name]):
        seed = SEED + (100 if name == "selected" else 0) + i
        q = hashlib.shake_256(str(seed).encode()).digest(n).translate(b"ACGT"*64)
        cut = (n-gap)//2
        c = bytearray(q[:cut]+q[cut+gap:])
        # Leave 128 bases on both sides of the cut untouched.
        for j in range(subs):
            pos = (2*j+1)*(len(c)-256)//(2*subs)
            if pos >= cut-128:
                pos += 256
            c[pos] = b"CGTA"[b"ACGT".index(c[pos])]
        if i % 2:
            q, c = c, q
        data.extend(b"%d\t%s\t%s\n" % (2**32-1-i, q, c))
    return data


def header(meta, schema):
    p3.header(meta, schema, **CONFIG)


def capacity(device):
    g = device["granted"]
    binding = min(g["binding"], g["buffer"])
    scratch = 7*4*10643
    maximum = min(256, g["groups"], binding//scratch, binding//20, binding//12,
                  binding//50000, (2**31-2)//200000, (2**32-1)//(scratch//4))
    check(device["name"] and all(positive(v) and v <= device["adapter"][k] for k, v in g.items())
          and device["cap"] == 640 and device["pitch"] == 10643 and device["scratch"] == scratch
          and device["lanes"] == 256 <= min(g["width"], g["invocations"])
          and g["storage_buffers"] >= 4 and device["workgroup_bytes"] == 2112 <= g["storage"]
          and device["chunk"] == 64 <= maximum == device["capacity"], "unsafe tiled capacity")


def work(gap, subs):
    widths = [gap+321+e//2 for e in range(1, min(640, subs+1)+1)]
    return [sum(widths), sum((w+255)//256 for w in widths)]


def check_edges(rows, oracle):
    sizes = [len(oracle), 63, 64, 65, 129, 1]
    check([r["size"] for r in rows] == sizes, "incomplete chunk probes")
    for size, row in zip(sizes, rows):
        if size == len(oracle):
            indices = list(range(size))
        elif size == 1:
            indices = [0]
        else:
            indices = [len(oracle)-2] + [0]*(size-2) + [len(oracle)-1]
        scores = [[2**32-1-i, oracle[j][1]] for i, j in enumerate(indices)]
        misses = [i for i, j in enumerate(indices) if oracle[j][1]-EDGES[j][1] > 640]
        check(row["dispatches"] == (size+63)//64 and row["scores"] == sha(encode(scores))
              and row["misses"] == misses and type(row["recovery_ns"]) is int
              and (positive(row["recovery_ns"]) if misses else row["recovery_ns"] == 0),
              "incorrect chunk, status or recovery")


def audit(meta, name, run, device):
    p3.budget(run)
    h, *rows, retained = run["rows"]
    capacity(device)
    panel = PANELS[name]
    check(h["mode"] == name and h["device"] == device and h["arms"] == ARMS and h["unit"] == "ns"
          and h["workers"] == 10 and h["input_sha256"] == sha(payload(name))
          and h["rustc"] == meta["rustc"] and h["wfa2"] == "2.3.5"
          and len(h["setup"]) == 2 and all(map(positive, h["setup"])), "wrong input or configuration")
    oracle = [[2**32-1-i, d+1+s] for i, (_, d, s) in enumerate(panel)]
    check(encode(h["oracle"]) == encode(oracle)
          and h["work"] == [work(d, s) for _, d, s in panel], "score or tile count")
    # The last stress chunk is partial; the largest allocation stays resident.
    full_bases = 64*193000 if name == "selected" else 62*43000+2*193000
    check(retained == dict(scratch=64*298004, inputs=64*20, bases=full_bases//4,
                           results_bytes=64*12, readback=64*12), "retained buffer size")
    elapsed = sum(h["setup"])
    if name == "edges":
        check_edges(rows, oracle)
        elapsed += sum(r["recovery_ns"] for r in rows)
    else:
        check(len(rows) == 12*len(ARMS), "incomplete trials")
        digest = sha(encode(oracle))
        for i, row in enumerate(rows):
            trial, j = divmod(i, len(ARMS))
            offset = (max(0, trial-2)//2) % len(ARMS)
            order = ARMS[offset:] + ARMS[:offset]
            arm = order[~j if trial % 2 else j]
            check(row["trial"] == trial and row["arm"] == arm and row["scores"] == digest
                  and positive(row["wall"]) and row["dispatches"] == int(arm == "tiled")
                  and row["misses"] == [] and row["recovery_ns"] == 0, "trial order, score or route")
            elapsed += row["wall"]
    check(elapsed <= run["wall_ns"], "invalid process timing")


def smoke(out):
    wk.fresh(out)
    meta = p3.prepare(out, schema=SCHEMA, extra=["tools/wk_long_metal.py", "tools/wk_long_tiled.py",
                                                "tools/test_wk_long_tiled.py"], **CONFIG)
    header(meta, SCHEMA)
    runs = []
    for name in PANELS:
        with tempfile.TemporaryFile(dir=out) as f:
            f.write(payload(name))
            f.seek(0)
            run = wk.launch(out, [name], ordinary.compact, invocation=[out/"worker", *ARGS], stdin=f)
        runs.append(run)
        audit(meta, name, run, runs[0]["rows"][0]["device"])
        print("Checked", name, flush=True)
    wk.save_records(out, [meta, *runs])


def replay(path, save=None):
    data, meta, runs = wk.load_records(path, JOBS, SCHEMA, ordinary.compact, verify=header)
    for name, run in zip(PANELS, runs):
        audit(meta, name, run, runs[0]["rows"][0]["device"])
    if save:
        with save.open("xb") as f:
            f.write(data)
    return runs


def report(runs):
    for run in runs:
        h, *rows, retained = run["rows"]
        print(h["mode"], "setup ns", h["setup"], "RSS MiB", run["peak_bytes"]/2**20, retained)
        if h["mode"] == "edges":
            for r in rows:
                print(r["size"], "dispatches", r["dispatches"], "exhausted", r["misses"],
                      "recovery ms", r["recovery_ns"]/1e6)
    print("Selected development only; median/p95 ms; paired CPU/tiled, ms saved, W/L")
    times = {arm: [r["wall"]/1e6 for r in rows if r["arm"] == arm and r["trial"] >= 2]
             for arm in ARMS}
    for arm, values in times.items():
        rate = 64000/median(values)
        print(f"{arm} {median(values):.4f}/{max(values):.4f} {rate:.1f} pairs/s {rate*193000:.0f} bases/s")
        if arm != "tiled":
            pairs = list(zip(values, times["tiled"]))
            ratios = [a/b for a, b in pairs]
            print(f"  {median(ratios):.3f} {median(a-b for a, b in pairs):+.4f} "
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
