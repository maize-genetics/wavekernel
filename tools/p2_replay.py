"""Epic 4 P2 v1. Rebuild the development matrix and audit without bases or Metal."""
import json
import re
from collections import Counter
from statistics import median

from maize_panel import ROOT, digest, require
from p1_replay import conditions, vector_hash
from wk_excess import peak_rss
from wk_gap_range import order, paired, verdict
from wk_tiled import ARMS, CAP, LANES, inputs, read_test
from wk_work_order import distribution


SCRATCH = 298004
SIZES = (16, 32, 64, 128, 256, 512, 1024)
DISTINCT = (1, 8, 16, 32, 35, 64, 99)


def excess(job):
    _, a, b, cost = job
    return cost - abs(a-b)


def balanced(jobs):
    """Nested distinct prefixes. Minimize squared marginal count residuals."""
    def bins(job):
        _, a, b, _ = job
        e = excess(job)
        return list(enumerate((a > b, (abs(a-b)-1)//1000, min(a, b)//100,
                               sum(e >= k for k in (10, 40, 100, 200, 350)))))
    labels = list(map(bins, jobs))
    total = Counter(label for row in labels for label in row)
    used = Counter()
    n = len(jobs)
    remaining = list(range(n))
    for size in range(1, n+1):
        # Adding one to a bin changes squared error by 2*residual+1.
        i = min(remaining, key=lambda i: sum(n*used[k]-size*total[k] for k in labels[i]))
        used.update(labels[i])
        remaining.remove(i)
        yield i


def protocol():
    panels = inputs()
    mixed, enriched = [panels[k][1] for k in ("mixed", "gap_6001_10000")]
    sources = mixed + enriched
    distinct = list(balanced(sources))
    cases = []

    def add(kind, indices, original=False):
        jobs = [[sources[i][0] if original else pos, i] for pos, i in enumerate(indices)]
        cases.append(dict(name=f"{kind}-{len(jobs)}", jobs=jobs))

    for n in (1, 8, 35):
        add("pilot-mixed", range(n), True)
    add("pilot-enriched", range(35, 99), True)
    for n in DISTINCT:
        add("distinct", distinct[:n])

    # Midpoints of 16 excess quantiles, restored to source order. In mixed
    # use the nearby e=61 source for the matched single-replacement probe.
    blocks = {}
    for kind, pool in (("mixed", range(35)), ("enriched", range(35, 99))):
        ranked = sorted(pool, key=lambda i: excess(sources[i]))
        block = [ranked[(2*i+1)*len(pool)//32] for i in range(16)]
        if kind == "mixed":
            by_id = {job[0]: i for i, job in enumerate(mixed)}
            block[block.index(by_id[1712])] = by_id[1341]
        blocks[kind] = sorted(block)
    for n in SIZES:
        for kind, block in blocks.items():
            indices = block * (n//16)
            add("constructed-"+kind, indices)
            if kind == "mixed" and n in (32, 64, 128):
                indices[indices.index(by_id[1341])] = by_id[1449]
                add("constructed-tail", indices)

    # AC vs GT repeats. Costs here are assertions checked against inline WFA2,
    # never a substitute for scoring. Include misses on both sides of 256.
    edges = [by_id[348]] * 259
    for i, (m, d) in enumerate(((638, 6142), (639, 6143), (640, 6144))):
        for a, b in ((m, m+d), (m+d, m)):
            sources.append([len(sources)-99, a, b, d+m+1])
    edges[:3] = [99, 103, 101]
    edges[254:] = [100, 104, 103, 102, 104]
    add("constructed-cap", edges)
    return dict(schema="wavekernel-p2-dev-v1", unit="ns", rounds=["a", "b"],
                workers=10, cap=CAP, lanes=LANES, max_chunk=256, warmups=2, trials=10,
                order=[order(i, ARMS) for i in range(12)], cargo_lock=digest(ROOT/"Cargo.lock"),
                checksums=[panels[k][0]["checksum"] for k in ("mixed", "gap_6001_10000")],
                sources=sources, cases=cases)


def model(jobs, chunk):
    """No prefix shortcuts (checked on device inputs). Count attempted layers only."""
    tiles, layers, cells, misses = [], 0, 0, []
    for i, job in enumerate(jobs):
        _, a, b, _ = job
        d, e = abs(a-b), excess(job)
        bound = min(CAP, min(a, b)+1)
        require(6001 <= d <= 10000 and max(a, b) <= 14000 and 1 <= e <= min(a, b)+1,
                "invalid target or oracle")
        if e > bound:
            misses.append(i)
        attempted = min(e, bound)
        widths = [d+1+bound//2+t//2 for t in range(1, attempted+1)]
        layers += attempted
        cells += sum(widths)
        tiles.append(sum((w+LANES-1)//LANES for w in widths))
    n = len(jobs)
    bases = [4*((sum(a+b for _, a, b, _ in jobs[i:i+chunk])+15)//16) for i in range(0, n, chunk)]
    return dict(n=n, dispatches=len(bases), tiles=sum(tiles), longest_tiles=max(tiles),
                layers=layers, cells=cells, misses=misses, retries=len(misses),
                scratch_traffic_bytes=SCRATCH*n+24*cells, scratch_required=SCRATCH*min(chunk, n),
                upload_bytes=sum(bases)+20*n, readback_bytes=12*n, largest_payload=max(bases),
                query_longer=sum(a > b for _, a, b, _ in jobs),
                median_d=median(abs(a-b) for _, a, b, _ in jobs),
                median_short=median(min(a, b) for _, a, b, _ in jobs),
                median_e=median(map(excess, jobs)), max_e=max(map(excess, jobs)))


def capacity(limits):
    require(all(type(v) is int and v > 0 for v in limits.values())
            and limits["storage"] >= 2112 and min(limits["x"], limits["invocations"]) >= LANES
            and min(limits["bindings"], limits["buffers"]) >= 4, "unsupported pipeline")
    # Scratch dominates all other bindings at these admitted lengths.
    chunk = min(256, limits["groups"], min(limits["buffer"], limits["binding"])//SCRATCH)
    require(chunk > 0, "unsupported scratch")
    return chunk


def audit(records, plan, lock):
    require(len(records) == 2+25*len(plan["cases"]), "incomplete or extra records")
    header, oracle, *rows = records
    chunk = capacity(header["limits"])
    require(header["type"] == "p2" and header["unit"] == "ns" and header["profile"] == "release"
            and header["adapter"] == "Apple M5" and header["plan"] == lock
            and header["workers"] == 10 and header["cap"] == CAP and header["lanes"] == LANES
            and header["chunk"] == chunk and header["scratch_per_pair"] == SCRATCH
            and header["workgroup_bytes"] == 2112 and header["rustc"] == plan["rustc"]
            and header["wgpu"] and header["wfa2"] and header["session"] > 0
            and set(header["cold_ns"]) == {"single", "pool", "metal"}
            and all(type(t) is int and t > 0 for t in header["cold_ns"].values()), "changed configuration")
    require(oracle == dict(type="oracle", sources=plan["sources"]), "changed ordered WFA2 oracle")
    rows = iter(rows)
    high_count = high_payload = 0
    cells = {}
    for case in plan["cases"]:
        name = case["name"]
        jobs = [[i, *plan["sources"][source][1:]] for i, source in case["jobs"]]
        scores = vector_hash([[i, cost] for i, _, _, cost in jobs])
        work = model(jobs, chunk)
        n = len(jobs)
        times = {arm: [] for arm in ARMS}
        recovery = []
        for repeat, arms in enumerate(plan["order"]):
            for arm in arms:
                row = next(rows)
                ns, retry = row["elapsed_ns"], row["recovery_ns"]
                misses = work["misses"] if arm == "metal" else []
                require(type(ns) is int and ns > 0 and type(retry) is int
                        and (0 < retry <= ns if misses else retry == 0)
                        and row == dict(type="call", case=name, repeat=repeat, arm=arm,
                                        elapsed_ns=ns, recovery_ns=retry, scores=scores, misses=misses,
                                        dispatches=work["dispatches"] if arm == "metal" else 0),
                        f"{name}: time, order, parity or recovery")
                if repeat >= 2:
                    times[arm].append(ns)
                    if arm == "metal":
                        recovery.append(retry)
        high_count = max(high_count, min(chunk, n))
        high_payload = max(high_payload, work["largest_payload"])
        retained = dict(scratch=SCRATCH*high_count, bases=high_payload, inputs=20*high_count,
                        results=12*high_count, readback=12*high_count)
        require(next(rows) == dict(type="retained", case=name, **retained), "wrong high-water buffers")
        timing = {arm: dict(**distribution(xs), pairs_s=median(n*1e9/x for x in xs))
                  for arm, xs in times.items()}
        timing.update(paired=paired(times["cpu"], times["metal"]), recovery_ms=median(recovery)/1e6)
        cells[name] = dict(model=work, retained=retained, timing=timing)
    return cells


def verify(out, plan, lock, name, prior):
    receipt = json.loads((out/f"{name}.json").read_text())
    raw = out/f"{name}.txt"
    require(receipt["plan"] == lock and receipt["name"] == name and receipt["status"] == 0
            and receipt["raw"] == digest(raw) and receipt["log"] == digest(out/f"{name}.log")
            and receipt["machine"] == plan["machine"], "changed launch")
    for key in ("before", "after"):
        conditions(receipt[key], True)
    records = read_test(raw)
    rss = peak_rss(raw)
    require(0 < rss <= 2**30 and prior <= receipt["start_ns"] <= records[0]["session"] < receipt["end_ns"],
            "RSS budget or launch order")
    cells = audit(records, plan, lock)
    return dict(**records[0], peak_rss_bytes=rss), cells, receipt["end_ns"]


def replay(out):
    plan = json.loads((out/"plan.json").read_text())
    lock = digest(out/"plan.json")
    require(lock == (out/"plan.sha256").read_text().strip()
            and all(plan[k] == v for k, v in protocol().items())
            and plan["binary"] == digest(out/"pilot") and plan["patch"] == digest(out/"source.patch")
            and re.fullmatch("[0-9a-f]{40}", plan["revision"]) and plan["rustc"]
            and plan["machine"]["chip"] == "Apple M5" and plan["machine"]["memory_bytes"] == 24*2**30
            and plan["machine"]["model"] and plan["machine"]["os"], "changed P2 freeze")
    prior = plan["prepared_ns"]
    launches, rounds = [], []
    for name in plan["rounds"]:
        header, cells, prior = verify(out, plan, lock, name, prior)
        launches.append(header)
        rounds.append(cells)
    def config(h):
        return {k: v for k, v in h.items() if k not in ("session", "cold_ns", "peak_rss_bytes")}
    require(config(launches[0]) == config(launches[1]), "changed device or release")
    results = {}
    for name, cell in rounds[0].items():
        timings = [r[name]["timing"] for r in rounds]
        results[name] = dict(model=cell["model"], retained=cell["retained"], rounds=timings,
                             pilot=verdict([t["paired"] for t in timings]))
    return dict(schema=plan["schema"], plan=lock, launches=launches, cells=results,
                confirmation="untested", parity_errors=0)
