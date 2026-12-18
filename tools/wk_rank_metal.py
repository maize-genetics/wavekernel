"""P3B: verify the dispatch probe and, if eligible, one paired ranking pilot."""
import argparse
from collections import defaultdict
from pathlib import Path
from statistics import median

from wk_rank_groups import (BATCHES, WORKERS, compare, counts, inputs, launch, load_launch,
                            p95, require, write_tables)

ARMS = [("fixed", w) for w in WORKERS] + [("per_query", 1), ("batched", 1)]
PHASES = ["packing", "staging", "encoding", "submission", "waiting", "readback", "decoding"]


def attempts(refs, info, size):
    """Rebuild batch boundaries and every expected inclusive-S status from WK24."""
    result = []
    for i, (r, (_, _, lengths, _)) in enumerate(zip(refs, info)):
        if i % size == 0:
            result.append([])
        costs = r["full"]
        for d, cost in zip(lengths[1:], costs[1:]):
            if not d or d + 1 <= costs[0]:
                result[-1].append(cost if cost <= 64 else None)
    return result


def order(arms, trial):
    i = (trial // 2) % len(arms)
    rotated = arms[i:] + arms[:i]
    return rotated[::-1] if trial % 2 else rotated


def probe(stream, expected, n):
    samples = {False: [], True: []}
    for trial in range(10):
        for flat in order([False, True], trial):
            r = next(stream, {})
            require(r.get("type") == "dispatch" and r["trial"] == trial and r["flat"] is flat
                    and r["raw"] == expected, "dispatch order or raw status")
            p = r["phases"]
            wall = r["elapsed_ns"]
            phases = [p[k+"_ns"] for k in PHASES]
            require(p["dispatches"] == (1 if flat else n) and p["gpu_compute_ns"] is None
                    and p["invalid_timestamp_count"] == 0 and type(wall) is int
                    and all(type(x) is int and x >= 0 for x in phases)
                    and 0 < sum(phases) <= wall, "dispatch phases")
            samples[flat].append(r)
    split, flat = [[r["elapsed_ns"] for r in rows] for rows in samples.values()]
    paired = compare(split, flat)
    gate = next(stream, {})
    material = paired["wins"] >= 8
    require(gate.get("type") == "gate" and gate["material"] is material, "dispatch gate")
    rows = []
    for single, records in samples.items():
        walls = [r["elapsed_ns"] for r in records]
        rows.append(dict(layout="flat" if single else "split", dispatches=1 if single else n,
                         attempts=len(expected), completed=len(expected)-expected.count(None),
                         median_ms=median(walls)/1e6, p95_ms=p95(walls)/1e6,
                         **{k+"_ms": median(r["phases"][k+"_ns"] for r in records)/1e6
                            for k in PHASES}, flat_wins=paired["wins"], material=material))
    return rows, material


def ranking(stream, refs, info, truth, rss, gpu_ns):
    setup = next(stream, {})
    require(setup.get("type") == "setup" and setup["workers"] == WORKERS
            and setup["batches"] == BATCHES and len(setup["cpu_ns"]) == 3
            and all(type(t) is int and t > 0 for t in setup["cpu_ns"]+[setup["ranker_ns"]]),
            "ranking setup")
    answers = [dict(query=q, outcome=out, ready_ns=None) for (q, *_), out in zip(info, truth)]
    work = counts(truth)
    timing, strata = [], []
    for size in BATCHES:
        passes, walls = defaultdict(list), defaultdict(list)
        single = attempts(refs, info, 1)
        layouts = dict(fixed=[], per_query=single, batched=attempts(refs, info, size))
        for trial in range(10):
            for position, arm in enumerate(order(ARMS, trial)):
                method, w = arm
                row = next(stream, {})
                calls = row.get("calls", [])
                require(row == dict(type="ranking", batch=size, trial=trial, position=position,
                                    method=method, workers=w, calls=calls, raw=layouts[method])
                        and len(calls)*size == len(info), "ranking trial coverage or raw status")
                total = 0
                for j, c in enumerate(calls):
                    elapsed = c["elapsed_ns"]
                    require(type(elapsed) is int and elapsed > 0 and
                            c["answers"] == answers[j*size:(j+1)*size],
                            "query order, minimum, ties, work or wall")
                    walls[arm].append(elapsed)
                    total += elapsed
                passes[arm].append(total)
        for arm, ts in passes.items():
            m, w = arm
            meta = dict(batch=size, method=m, workers=w)
            setup_ns = (setup["cpu_ns"][WORKERS.index(w)] if m == "fixed"
                        else gpu_ns+setup["ranker_ns"])
            comparisons = {}
            for control in ARMS[:-1]:
                label = "fixed_"+str(control[1]) if control[0] == "fixed" else control[0]
                c = compare(passes[control], ts)
                comparisons.update({f"ratio_vs_{label}": c["ratio"]["median"],
                                    f"wins_vs_{label}": c["wins"], f"losses_vs_{label}": c["losses"]})
            timing.append(dict(**meta, **work, launch_rss_bytes=rss, setup_ms=setup_ns/1e6,
                               pass_ms=median(ts)/1e6, pass_p95_ms=p95(ts)/1e6,
                               groups_s=median(len(info)*1e9/t for t in ts),
                               batch_ms=median(walls[arm])/1e6, batch_p95_ms=p95(walls[arm])/1e6,
                               gpu_calls=len(layouts[m]),
                               gpu_completed=0 if m == "fixed" else work["attempts"]-work["misses"],
                               **comparisons))
            for n in (4, 5, 6, 8):
                indices = [i for i, (_, ids, _, _) in enumerate(info) if len(ids) == n]
                # All queries in a synchronous call return together.
                returns = [walls[arm][(t*len(info)+i)//size] for i in indices for t in range(10)]
                strata.append(dict(**meta, fanout=n, **counts([truth[i] for i in indices]),
                                   return_ms=median(returns)/1e6, return_p95_ms=p95(returns)/1e6))
    return dict(timing=timing, fanout=strata)


def report(records, rss, host):
    base, info, truth = inputs()
    stream = iter(records)
    h = next(stream)
    full = h["schema"] == "wk-rank-metal-v1"
    require(h["schema"] in ("wk-rank-dispatch-v1", "wk-rank-metal-v1")
            and all(h[k] == base[k] for k in ("manifest", "split", "bp", "references", "limit",
                                               "profile", "trials", "warmups", "wfa2"))
            and h["backend"] == "Metal" and h["adapter"] == host["chip"] == "Apple M5"
            and h["lanes"] == 64 and h["pairs_per_group"] == 1 and h["extension"] == "two_bit"
            and h["wgpu"] == "31.0.1" and h["rustc"] and h["setup_ns"] > 0 and 0 < rss <= 2**30,
            "invalid launch, backend or oracle")
    refs = base["references"]
    raw, = attempts(refs, info, len(info))
    dispatch, passed = probe(stream, raw, sum(map(bool, attempts(refs, info, 1))))
    tables = dict(dispatch=dispatch)
    if full and passed:
        tables.update(ranking(stream, refs, info, truth["fixed"], rss, h["setup_ns"]))
    require(not list(stream), "unexpected extra records")
    return tables


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--launch", type=Path, help="release wk_rank executable; new folder only")
    parser.add_argument("--probe-only", action="store_true", help="launch just the dispatch probe")
    parser.add_argument("--out", type=Path, help="new TSV report directory")
    args = parser.parse_args()
    if args.launch:
        launch(args.folder, args.launch, "--metal-dispatch" if args.probe_only else "--metal-groups")
    tables = report(*load_launch(args.folder))
    if args.out:
        write_tables(args.out, tables)
    print("Verified dispatch probe:", tables["dispatch"][0]["flat_wins"], "of 10 flat wins.")
    print("Verified paired ranking pilot." if "timing" in tables else "No ranking comparison.")
