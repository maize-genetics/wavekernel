"""Replay one WK29 ranking block, excluding the host header and telemetry."""
import json
from collections import Counter
from hashlib import sha256
from statistics import median

from wk_controls import check, compare, spread
from wk_rank import ORACLE, ORACLE_SHA, PANEL, digest, expected, read
from wk_rank_groups import ARMS as CPU, counts, p95
from wk_rank_metal import attempts, order


CONFIRMATION = "484cd170895a39c191d874a42b0338400341f53652b55040d476ad83b0b76051"
DEVELOPMENT = "b11a37d99cdf2da1d59a7f88bae61d04c3b4bb14a19ca085b88782380fd6e1b6"
BATCHES = [1, 4, 16, 24]
ARMS = CPU + [("per_query", 1), ("batched", 1)]
REQUIRED = {
    "fixed_10": ["fixed_1", "full_1", "full_4", "full_10"],
    "batched_1": ["per_query_1"] + [f"{m}_{w}" for m, w in CPU],
}


def canonical(data):
    # Plain Python equality would accept a boolean in place of a score or ID.
    return json.dumps(data, sort_keys=True, allow_nan=False)


def duration(value):
    return type(value) is int and 0 < value < 2**64


def inputs(split, manifest, refs):
    data = (PANEL / f"{split}.jsonl").read_bytes()
    check(sha256(data).hexdigest() == manifest, "changed WK24 manifest")
    groups = [json.loads(line) for line in data.splitlines()]
    index = {g["query"]: g["windows"][1]["sequences"] for g in groups}
    quota = 6 if split == "confirmation" else 12
    check(len(refs) == len(index) == len(groups) == quota * 4
          and Counter(len(g["candidates"]) for g in groups) == dict.fromkeys((4, 5, 6, 8), quota),
          "wrong ranking workload")
    info = []
    for group, r in zip(groups, refs):
        q = group["query"]
        ids = [c["id"] for c in group["candidates"]]
        costs = r["full"]
        check(group["split"] == split and group["windows"][1]["bp"] == 1000
              and len(set(ids)) == len(ids) == len(costs)
              and r == dict(query=q, ids=ids, full=costs), "changed query or candidate order")
        lengths = []
        for cid, cost in zip(ids, costs):
            founder, locus = cid.split("@")
            n = index[locus][founder]["length"]
            d = abs(n - 1000)
            check(type(cost) is int and d + bool(d) <= cost <= max(n, 1000) + bool(d),
                  "invalid inline WFA2 cost")
            lengths.append(d)
        info.append((q, ids, lengths, []))
    if split == "development":
        check(digest(ORACLE) == ORACLE_SHA and refs == [
            dict(query=r["query"], ids=r["ids"], full=r["costs"])
            for r in read(ORACLE) if r["bp"] == 1000], "changed development oracle")
    return info


def answers(info, refs, method):
    rows = []
    for r, (q, _, lengths, _) in zip(refs, info):
        out = expected(r, lengths, method)
        work = out["work"] or dict(attempts=0, length_skips=0, misses=0, recovered=0)
        rows.append(dict(query=q, winners=out["winners"], full_cost=out["full_cost"], work=work))
    return rows


def cell(stream, size, refs, info, truth, setup):
    n = len(info)
    candidates = sum(len(r["ids"]) for r in refs)
    raw = {}
    for method, width in (("per_query", 1), ("batched", size)):
        raw[method] = [[[i, cost] for i, cost in enumerate(batch)]
                       for batch in attempts(refs, info, width)]
    times = {f"{m}_{w}": [] for m, w in ARMS}
    walls = {name: [] for name in times}
    for warmup, count in ((True, 2), (False, 10)):
        for t in range(count):
            for pos, (m, w) in enumerate(order(ARMS, t)):
                name = f"{m}_{w}"
                row = next(stream, {})
                calls = row.get("calls", [])
                elapsed = row.get("elapsed_ns")
                target = truth["fixed" if m in raw else m]
                expected_calls = [dict(elapsed_ns=c.get("elapsed_ns"),
                                       answers=target[j*size:(j+1)*size])
                                  for j, c in enumerate(calls)]
                want = dict(type="trial", batch=size, warmup=warmup, trial=t, position=pos,
                            method=m, workers=w, elapsed_ns=elapsed, calls=expected_calls,
                            raw=raw.get(m, []), verified=True)
                check(len(calls) == (n + size - 1)//size and canonical(row) == canonical(want),
                      f"ranking coverage, order, result, work or raw status: {size}/{t}/{name}")
                durations = [c["elapsed_ns"] for c in calls]
                check(duration(elapsed) and all(map(duration, durations))
                      and sum(durations) <= elapsed, "invalid ranking wall time")
                if not warmup:
                    times[name].append(elapsed)
                    walls[name].extend(durations)

    fanout = {}
    for size_class in (4, 5, 6, 8):
        indices = [i for i, r in enumerate(refs) if len(r["ids"]) == size_class]
        fanout[str(size_class)] = {
            m: counts([outcomes[i] for i in indices]) for m, outcomes in truth.items()}
    arms = {}
    for m, w in ARMS:
        name = f"{m}_{w}"
        ts = times[name]
        gpu = m in raw
        work = counts(truth["fixed" if gpu else m])
        submitted = work["attempts"] if gpu else 0
        completed = submitted - work["misses"] if gpu else 0
        arms[name] = dict(
            method=m, workers=w, **work, candidates=candidates,
            exact_cpu=candidates if m == "full" else n + work["recovered"],
            bounded_cpu=0 if gpu else work["attempts"], gpu=submitted, gpu_completed=completed,
            gpu_calls=sum(map(bool, raw.get(m, []))), eligible=not gpu or completed > 0,
            setup_ns=setup["ranker"] + setup["metal"] if gpu else setup[f"cpu_{w}"],
            ns=spread(ts), p95_ns=max(ts), max_ns=max(ts),
            groups_per_second=median(n * 1e9 / t for t in ts),
            call_ns=dict(median=median(walls[name]), p95=p95(walls[name]), max=max(walls[name])),
            vs={})
    for name, arm in arms.items():
        for control, other in arms.items():
            if name != control:
                arm["vs"][control] = dict(compare(times[control], times[name]),
                                          eligible=arm["eligible"] and other["eligible"])
    return dict(batch=size, arms=arms, required=REQUIRED, fanout=fanout)


def audit(rows, confirmation=True):
    """Validate all warmups and trials. Cross-round checks use oracle_sha256."""
    try:
        return _audit(rows, confirmation)
    except (KeyError, TypeError, IndexError, AttributeError, OverflowError) as e:
        raise ValueError(f"malformed ranking record: {e}") from e


def _audit(rows, confirmation):
    stream = iter(rows)
    plan = next(stream, {})
    split, manifest = (("confirmation", CONFIRMATION) if confirmation
                       else ("development", DEVELOPMENT))
    refs = plan.get("oracle", [])
    setup = plan.get("setup_ns", {})
    want = dict(type="rank_plan", split=split, manifest=manifest, bp=1000, oracle=refs,
                arms=ARMS, batches=BATCHES, warmups=2, trials=10, setup_ns=setup,
                limit=64, lanes=64, pairs_per_group=1, extension="two_bit",
                adapter="Apple M5", backend="Metal")
    check(canonical(plan) == canonical(want) and set(setup) == {
        "cpu_1", "cpu_4", "cpu_10", "ranker", "metal"} and all(map(duration, setup.values())),
        "invalid ranking plan or cold setup")
    info = inputs(split, manifest, refs)
    truth = {m: answers(info, refs, m) for m in ("full", "running", "fixed")}
    cells = {f"batch_{n}": cell(stream, n, refs, info, truth, setup) for n in BATCHES}
    check(not list(stream), "extra ranking rows")
    return dict(split=split, manifest=manifest, setup_ns=setup,
                oracle_sha256=sha256(canonical(refs).encode()).hexdigest(), cells=cells)
