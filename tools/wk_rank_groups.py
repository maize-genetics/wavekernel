"""Launch or replay one P3A CPU development pilot. Never pool launches."""
import argparse
import csv
import json
import re
import subprocess
from collections import Counter, defaultdict
from itertools import product
from math import ceil
from pathlib import Path
from statistics import median

from wk_controls import compare
from wk_rank import ORACLE, ORACLE_SHA, PANEL, digest, expected, load, panel, read, require

WORKERS = [1, 4, 10]
METHODS = ["full", "running", "fixed"]
BATCHES = [1, 4, 16, 48]
ARMS = list(product(METHODS, WORKERS))


def inputs():
    info = list(panel("development"))
    require(digest(ORACLE) == ORACLE_SHA, "changed WK24 oracle")
    refs = [dict(query=r["query"], ids=r["ids"], full=r["costs"])
            for r in read(ORACLE) if r["bp"] == 1000]
    require(len(refs) == len(info) == 48 and
            all((r["query"], r["ids"]) == (q, ids) for r, (q, ids, _, _) in zip(refs, info)),
            "wrong development queries")
    header = dict(schema="wk-rank-groups-v1", split="development", bp=1000,
                  manifest=digest(PANEL / "development.jsonl"), references=refs,
                  limit=64, workers=WORKERS, methods=METHODS, batches=BATCHES,
                  warmups=2, trials=10, profile="release", wfa2="2.3.5", metal=False)
    truth = {m: [expected(r, lengths, m) for r, (_, _, lengths, _) in zip(refs, info)]
             for m in METHODS}
    return header, info, truth


def plan():
    for trace, n, trial in product([False, True], BATCHES, range(10)):
        shift = trial // 2
        order = ARMS[shift:] + ARMS[:shift]
        if trial % 2:
            order.reverse()
        for pos, (m, w) in enumerate(order):
            yield dict(trace=trace, batch=n, trial=trial, position=pos, method=m, workers=w)


def p95(xs):
    return sorted(xs)[ceil(.95 * len(xs))-1]


def counts(outcomes):
    work = Counter(length_skips=0, attempts=0, misses=0, recovered=0)
    for out in outcomes:
        work.update(out["work"] or {})
    return dict(groups=len(outcomes), ties=sum(len(o["winners"]) > 1 for o in outcomes),
                parity_errors=0, **work)


def report(records, rss):
    header, info, truth = inputs()
    rows = iter(records)
    h = next(rows)
    cold = h["setup_ns"]
    require(h == dict(header, setup_ns=cold, rustc=h["rustc"]) and h["rustc"]
            and h["metal"] is False and len(cold) == len(WORKERS)
            and all(type(t) is int and t > 0 for t in cold)
            and 0 < rss <= 2**30, "configuration, oracle or RSS")
    passes, walls, ready = defaultdict(list), defaultdict(list), defaultdict(list)
    for arm in plan():
        row = next(rows, {})
        calls = row.get("calls", [])
        n, m, w = arm["batch"], arm["method"], arm["workers"]
        key = n, m, w
        require(row == dict(arm, calls=calls) and row["trace"] is arm["trace"]
                and len(calls) * n == len(info), "paired trial coverage")
        total = 0
        for j, call in enumerate(calls):
            elapsed = call["elapsed_ns"]
            require(type(elapsed) is int and elapsed > 0 and len(call["answers"]) == n,
                    "batch size or time")
            total += elapsed
            if not arm["trace"]:
                walls[key].append(elapsed)
            for offset, answer in enumerate(call["answers"]):
                i = j*n + offset
                require(answer["query"] == info[i][0] and answer["outcome"] == truth[m][i],
                        f"query order, minimum, ties or work: {m} {info[i][0]}")
                t = answer["ready_ns"]
                if arm["trace"]:
                    require(type(t) is int and 0 < t <= elapsed, "invalid completion time")
                    ready[key, i].append(t)
                else:
                    require(t is None, "instrumented throughput trial")
        if not arm["trace"]:
            passes[key].append(total)
    require(not list(rows), "extra records")

    strata = defaultdict(list)
    for i, (query, ids, _, labels) in enumerate(info):
        for label in ["all", f"n={len(ids)}", query, *(labels or ["unlabelled"])]:
            strata[label].append(i)
    timing, latency = [], []
    for key, ts in passes.items():
        n, m, w = key
        meta = dict(batch=n, method=m, workers=w)
        vs_serial = compare(passes[n, m, 1], ts)
        timing.append(dict(
            **meta, **counts(truth[m]), setup_ms=cold[WORKERS.index(w)]/1e6,
            launch_rss_bytes=rss, pass_ms=median(ts)/1e6, pass_p95_ms=p95(ts)/1e6,
            groups_s=median(len(info)*1e9/t for t in ts),
            batch_ms=median(walls[key])/1e6, batch_p95_ms=p95(walls[key])/1e6,
            speedup_vs_serial=vs_serial["ratio"]["median"], wins_vs_serial=vs_serial["wins"],
            losses_vs_serial=vs_serial["losses"],
            wins_vs_fixed_inline=compare(passes[n, "fixed", 1], ts)["wins"],
            **{"wins_vs_"+other: compare(passes[n, other, w], ts)["wins"] for other in METHODS}))
        for label, indices in strata.items():
            times = [t for i in indices for t in ready[key, i]]
            latency.append(dict(**meta, stratum=label, **counts([truth[m][i] for i in indices]),
                                ready_ms=median(times)/1e6, ready_p95_ms=p95(times)/1e6))
    return {"timing": timing, "latency": latency}


def launch(folder, exe, flag="--groups"):
    """macOS only. Record build inputs and power outside the timed process."""
    def command(*args):
        return subprocess.check_output(args, text=True).strip()

    def power():
        return dict(source=command("pmset", "-g", "batt").splitlines()[0],
                    settings=command("pmset", "-g", "custom"))

    folder.mkdir(parents=True)
    sources = ["Cargo.toml", "Cargo.lock", "build.rs", "src", "examples/wk_rank.rs",
               "examples/wk_rank", "tools/wk_rank_groups.py", "tools/wk_rank_metal.py",
               "tests/parity.rs"]
    with (folder / "source.patch").open("xb") as patch:
        subprocess.run(["git", "diff", "HEAD", "--", *sources], stdout=patch, check=True)
        for path in command("git", "ls-files", "--others", "--exclude-standard",
                            "--", *sources).splitlines():
            diff = subprocess.run(["git", "diff", "--no-index", "/dev/null", path], stdout=patch)
            require(diff.returncode == 1, "untracked source diff")
    host = dict(revision=command("git", "rev-parse", "HEAD"), binary_sha256=digest(exe),
                chip=command("sysctl", "-n", "machdep.cpu.brand_string"),
                memory_bytes=int(command("sysctl", "-n", "hw.memsize")),
                os=command("sw_vers"), before=power(), rested=False)
    with (folder / "raw.jsonl").open("xb") as raw, (folder / "time.log").open("xb") as log:
        subprocess.run(["/usr/bin/time", "-l", exe, flag], stdout=raw, stderr=log, check=True)
    host["after"] = power()
    (folder / "host.json").write_text(json.dumps(host, indent=2) + "\n")
    with (folder / "SHA256SUMS").open("x") as f:
        for name in ["host.json", "source.patch", "raw.jsonl", "time.log"]:
            print(digest(folder / name), name, sep="  ", file=f)


def load_launch(folder):
    names = ["host.json", "source.patch", "raw.jsonl", "time.log"]
    require((folder / "SHA256SUMS").read_text().splitlines() ==
            [f"{digest(folder / name)}  {name}" for name in names], "changed launch files")
    host = json.loads((folder / "host.json").read_text())
    require(host["revision"] and re.fullmatch("[0-9a-f]{64}", host["binary_sha256"])
            and host["chip"] and host["memory_bytes"] > 0 and host["os"]
            and host["before"] and host["after"] and host["rested"] is False, "host metadata")
    rss = re.search(r"(\d+) +maximum resident set size", (folder / "time.log").read_text())
    require(rss, "missing macOS peak RSS")
    return load(folder / "raw.jsonl"), int(rss[1]), host


def replay(folder):
    rows, rss, _ = load_launch(folder)
    return report(rows, rss)


def write_tables(folder, tables):
    folder.mkdir()
    for name, rows in tables.items():
        with (folder / f"{name}.tsv").open("x") as f:
            writer = csv.DictWriter(f, fieldnames=rows[0], delimiter="\t", lineterminator="\n")
            writer.writeheader()
            writer.writerows(rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--launch", type=Path, help="release wk_rank executable; new folder only")
    parser.add_argument("--out", type=Path, help="new TSV report directory")
    args = parser.parse_args()
    if args.launch:
        launch(args.folder, args.launch)
    tables = replay(args.folder)
    if args.out:
        write_tables(args.out, tables)
    print("Verified one CPU development pilot. Independent confirmation untested.")
