"""Audit one WK29 synthetic block. Launch stability and decisions belong to the series."""
import hashlib
import json
import re
from statistics import median

from wk_controls import check, compare, spread
from wk_overlap import CONTROLS, METHODS, SPLITS, ownership, phases


MODE = "overlap_confirmation"
N = 8192
PLAN = {
    name: {MODE: dict(edit_bps=bps, seed=seed, insertion=gaps)}
    for name, bps, seed, gaps in (
        ("2kb_1pct", 100, 0x2901, False),
        ("2kb_5pct", 500, 0x2905, False),
        ("2kb_13pct", 1300, 0x2913, False),
        ("synthetic_gaps", 500, 0x2905, True),
    )
}
# Inputs::prepare TSV and compact JSON array of ordered inline WFA2 costs.
# Reproduce with the untimed overlap_confirmation_oracles Rust test.
CHECKSUMS = {
    "2kb_1pct": "286d852530789c9ce8c8f4cd49298895983e979ef9b132969a51fa43d6188fe6",
    "2kb_5pct": "7433b6d006cf8ce87e4d707ad14f5f327152df621abc437223a91aa594e7eb31",
    "2kb_13pct": "120ff5d6c81b3f8e16a00ff0a352bfb34166e9bc8527ffbdf5bcdb5dd9915f85",
    "synthetic_gaps": "1ab890a5c1640c4a735f9a516676aaaeeb293933306034dcdf8ccfbfc4516c9d",
}
ORACLES = {
    "2kb_1pct": "9eabb85e78278fad883e73014568132425a5b780853780738928e3290aafe5cd",
    "2kb_5pct": "ee5866cee9721dd0a62d5638e6887bf1fe540c0bd6257f446db2487bb8cd753e",
    "2kb_13pct": "efa8d503c2492b95716e08931c12d861792d59c5dd378ca906bbeee834890c19",
    "synthetic_gaps": "86ee03173de1075e9626acb125a01aa497a0d1bb88d3096941fc0ad95e18ec4e",
}
EMPTY_SCREEN = dict(screened=0, query_bases=0, covered_bases=0, masked_seeds=0, capped=0,
                    weak=0, shifted=0, low_coverage=0)


def canonical(value):
    # Unlike Python ==, distinguish JSON booleans from 0 and 1.
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)


def validate_header(h, diagnostic):
    fixed = dict(type="run", schema="wavekernel-adaptive-v1", mode=MODE, source="synthetic",
                 mock=False, parity_verified=True, rested=not diagnostic, workers=10, trials=10, warmups=2,
                 methods=METHODS, plan=list(PLAN.values()), timing="paired_host_end_to_end",
                 engine_workers=dict(single=1, pool=10, metal_recovery=10, split_shared_pool=10),
                 limits=[288], max_pairs=N, max_bases=40*2**20, encoding="two_bit",
                 lanes=64, pairs_per_workgroup=1, workgroup_storage_bytes={"288": 16256},
                 backend="Metal", adapter="Apple M5", chip="Apple M5")
    check(canonical({k: h[k] for k in fixed}) == canonical(fixed)
          and not any(h.get(k) for k in ("diagnostic", "profiling", "offline_only", "error"))
          and h.get("seed") is None and h.get("gpu_execution_ns") is None
          and h["device_limits"]["max_compute_workgroup_storage_size"] >= 16256
          and h["build"]["profile"] == "release"
          and all(h["build"][k] is True for k in ("gpu", "wfa2", "maize"))
          and h["versions"]["biodiff-wfa2-sys"] == "2.3.5"
          and h["versions"]["wgpu"] and h["versions"]["rustc"] and h["os"] and h["host_label"]
          and re.fullmatch("[0-9a-f]{40}", h["revision"]) and isinstance(h["modified"], str)
          and re.fullmatch("[0-9a-f]{64}", h["binary_sha256"])
          and set(h["cold_ns"]) == {"single", "pool", "recovery", "metal_288"}
          and all(type(t) is int and t > 0
                  for t in (h["session"], h["memory_bytes"], *h["cold_ns"].values())),
          "invalid overlap confirmation configuration")


def misses(method, costs, bypass):
    if method in ("single", "pool"):
        return []
    if method in SPLITS["static"]:
        return [i for i in range(N//2, N) if costs[i] > 288]
    return [i for i, c in enumerate(costs) if c > 288 and (method == "metal" or i not in bypass)]


def call_metrics(c, method, counts, elapsed):
    fields = {"cpu_assigned", "gpu_assigned", "recovered", "buckets", "stages", "intervals",
              "grouping_ns", "copy_ns", "cpu_ns", "overlap_ns", "drain_ns", "retry_ns",
              "recovery_ns", "restore_ns", "elapsed_ns"}
    if method in SPLITS["length"]:
        fields.add("screen")
        check(canonical(c["screen"]) == canonical(EMPTY_SCREEN), "unexpected screening")
    check(set(c) == fields and canonical(c["buckets"]) == "[0,0,0,0]"
          and all(type(c[k]) is int for k in ("cpu_assigned", "gpu_assigned", "recovered"))
          and set(c["intervals"]) == {"cpu", "dispatch", "scope"}
          and isinstance(c["stages"], list)
          and all(set(s) == {"limit", "submitted", "misses", "dispatch_ns"}
                  and all(type(v) is int for v in s.values()) for s in c["stages"]),
          "unexpected route, instrumentation or stage")
    p = phases(c, method, counts, elapsed)
    # The P2 host intervals exclude setup and all recovery/restoration.
    spans = [v for v in c["intervals"].values() if v is not None]
    check(c["grouping_ns"] + c["copy_ns"] <= min(a for a, b in spans)
          and max(b for a, b in spans) + c["restore_ns"] + c["recovery_ns"] <= c["elapsed_ns"],
          "work outside call or inside owner intervals")
    if method in ("single", "pool"):
        check(c["grouping_ns"] == c["copy_ns"] == c["restore_ns"] == 0, "invalid CPU phases")
    return dict(p, grouping=c["grouping_ns"], copy=c["copy_ns"], elapsed=c["elapsed_ns"])


def cell(rows, name, work):
    w = next(rows)
    costs = w["optimal_costs"]
    check(set(w) == {"type", "work", "checksum", "optimal_costs"} and w["type"] == "workload"
          and canonical(w["work"]) == canonical(work) and w["checksum"] == CHECKSUMS[name]
          and len(costs) == N and hashlib.sha256(canonical(costs).encode()).hexdigest() == ORACLES[name],
          "changed workload, checksum or ordered WFA2 costs")
    # The generation test checks these exact bypass positions against the affine bound.
    bypass = set(range(0, N, 16)) if work[MODE]["insertion"] else set()
    counts = {m: ownership(m, costs, len(bypass)) for m in METHODS}
    raw = {m: misses(m, costs, bypass) for m in METHODS}
    times = {m: [] for m in METHODS}
    metrics = {m: [] for m in METHODS}
    for trial in range(10):
        i = trial // 2
        order = METHODS[i:] + METHODS[:i]
        if trial % 2:
            order.reverse()
        for pos, m in enumerate(order):
            t = next(rows)
            check(set(t) == {"type", "checksum", "trial", "position", "method", "elapsed_ns",
                             "verified", "raw_miss_ids", "calls"}
                  and t["type"] == "trial" and t["checksum"] == w["checksum"]
                  and type(t["trial"]) is type(t["position"]) is type(t["elapsed_ns"]) is int
                  and (t["trial"], t["position"], t["method"]) == (trial, pos, m)
                  and t["verified"] is True and len(t["calls"]) == 1
                  and t["raw_miss_ids"] == raw[m] and all(type(x) is int for x in t["raw_miss_ids"]),
                  "wrong trial, order, input, parity or ordered raw misses")
            times[m].append(t["elapsed_ns"])
            metrics[m].append(call_metrics(t["calls"][0], m, counts[m], t["elapsed_ns"]))
    arms = {}
    for m, ts in times.items():
        cpu, gpu, recovered = counts[m]
        both = bool(cpu and gpu)
        eligible = m in ("single", "pool") or (gpu > recovered and (m == "metal" or both))
        arms[m] = dict(ns=spread(ts), max_ns=max(ts), p95_ns=max(ts),
                       pairs_per_second=median(N*1e9/t for t in ts), workers=1 if m == "single" else 10,
                       cpu=cpu, gpu=gpu, recovered=recovered, gpu_completed=gpu-recovered,
                       two_owners=both, eligible=eligible, parity_errors=0,
                       median_call={k+"_ns": median(p[k] for p in metrics[m]) for k in metrics[m][0]})
    for m, arm in arms.items():
        arm["vs"] = {k: dict(compare(times[k], times[m]), eligible=arm["eligible"] and a["eligible"])
                     for k, a in arms.items() if k != m}
    required = {conc: [seq, *CONTROLS] for seq, conc in SPLITS.values()}
    return dict(work=w["work"], checksum=w["checksum"], arms=arms, required=required)


def audit(run, *, diagnostic=False):
    """Check a complete block. Pair eligibility covers ownership and completions;
    the caller must still gate on power, RSS, WK21 stability and both launches.
    """
    check(len(run) == 3 + len(PLAN)*(1+10*len(METHODS)), "missing or extra records")
    h, before, *body, after = run
    try:
        validate_header(h, diagnostic)
        for obs, point in ((before, "before"), (after, "after")):
            check(obs["type"] == "telemetry" and obs["condition"] == "ordinary"
                  and obs["point"] == point, "missing telemetry")
        rows = iter(body)
        cells = {name: cell(rows, name, work) for name, work in PLAN.items()}
    except (KeyError, TypeError, IndexError, AttributeError, OverflowError) as e:
        raise ValueError(f"malformed overlap record: {e}") from e
    return dict(session=h["session"], cold_ns=h["cold_ns"], cells=cells)
