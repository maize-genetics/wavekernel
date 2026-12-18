"""P2B: replay adjacent length cutoffs and inclusive excess caps on development only."""
import argparse
import hashlib
import json
from pathlib import Path
from statistics import median

from wk_controls import check
from wk_gap_range import archive, audit_trials, paired, verdict
from wk_prescreen import metadata
from wk_work_order import ORACLE, distribution


WORK = ("mixed", "swapped", "synthetic")
RULES = {str(d): dict(minimum=d, cap_below_4000=None) for d in (6001, 4000, 2000, 1000)}
RULES.update({f"cap{c}": dict(minimum=1000, cap_below_4000=c) for c in (64, 128, 256)})
PREVIOUS = {"4000": "6001", "2000": "4000", "1000": "2000",
            "cap64": "1000", "cap128": "1000", "cap256": "1000"}
SWAPPED = "4e4ac6fdb0d0eecf5ef855b6e23326748a788f2027177319915a9abe04e38c37"
SYNTHETIC = "71a172cdae8aec0cef964777c2e375861804d87482398b7c3509ae75263cb29d"
# Short length, absolute difference and exact WFA2 cost, each in both orientations.
CASES = [(256, 999, 1000), (512, 1000, 1001), (768, 1200, 1225), (1024, 1500, 1758),
         (384, 1999, 2064), (512, 2000, 2130), (1024, 2800, 3057), (768, 3999, 4377),
         (384, 4000, 4065)]


def attempts(panel):
    lengths, costs, ids, _ = panel
    result = {}
    for name, rule in RULES.items():
        cap = rule["cap_below_4000"]
        targets = [i for i in ids if rule["minimum"] <= abs(lengths[i][0]-lengths[i][1]) <= 10000
                   and max(lengths[i]) <= 14000]
        restarts = 0
        if cap is not None:
            for i in targets:
                d = abs(lengths[i][0]-lengths[i][1])
                restarts += d < 4000 and costs[i] > d + cap
        result[name] = dict(excess=len(targets), restarts=restarts)
    return result


def panels(rows):
    info, sizes = metadata("development")
    hashes = [info["mixed"]["sha256"], SWAPPED, SYNTHETIC]
    lengths = [sizes["mixed"], [(b, a) for a, b in sizes["mixed"]],
               [pair for m, d, _ in CASES for pair in ((m, m+d), (m+d, m))]]
    result = {}
    check(len(rows) == len(WORK), "incomplete panels")
    for r, name, digest, pairs in zip(rows, WORK, hashes, lengths):
        costs = r["optimal_costs"]
        check(r["type"] == "workload" and r["work"] == name and r["checksum"] == digest
              and r["lengths"] == [list(p) for p in pairs], "changed input, lengths or orientation")
        if name == "synthetic":
            check(costs == [c for _, _, c in CASES for _ in range(2)], "changed synthetic costs")
        else:
            check(hashlib.sha256(json.dumps(costs).encode()).hexdigest() == ORACLE, "changed WFA2 oracle")
        changed = [i for i, (a, b) in enumerate(pairs) if 1000 <= abs(a-b) < 4000 and max(a, b) <= 14000]
        result[name] = pairs, costs, list(range(len(pairs))), changed
    return result


def audit(run, traced):
    check(len(run) == 7 + 2*len(WORK)*12*len(RULES), "incomplete or extra records")
    h = run[0]
    check(h["type"] == "run" and h["schema"] == "wavekernel-gap-crossover-v1"
          and h["traced"] is traced and h["session"] > 0 and h["profile"] == "release"
          and h["wfa2"] == "2.3.5" and h["rustc"] and h["arms"] == list(RULES.values())
          and h["workers"] == [4, 10] and h["trials"] == 10 and h["warmups"] == 2
          and h["max_pairs"] == 8192 and h["max_bases"] == 40*1024*1024
          and h["max_difference"] == 10000 and h["max_length"] == 14000, "unexpected configuration")
    inputs = panels(run[2:5])
    counts = {name: attempts(panel) for name, panel in inputs.items()}
    return audit_trials(run, traced, inputs, 5, RULES, counts)


def timing(times, n):
    result = {}
    for name, xs in times.items():
        row = dict(**distribution(xs), pairs_s=median(n*1e9/x for x in xs))
        if name in PREVIOUS:
            # Compare against every preceding uncapped cutoff, never another cap.
            row["vs"] = {c: paired(times[c], xs) for c in result if RULES[c]["cap_below_4000"] is None}
        result[name] = row
    return result


def diagnostics(samples, panel):
    lengths, costs, ids, changed = panel
    phases = {arm: {key: median(m[key] for _, m in rows) for key in rows[0][1]}
              for arm, rows in samples.items()}
    # Group only after verifying the scores. Sum work per trial, not batch latency.
    bins = {}
    for lo, hi in [(288, 999), (1000, 1999), (2000, 3999)]:
        group = [i for i in ids if lo <= abs(lengths[i][0]-lengths[i][1]) <= hi]
        for low, high in [(0, 64), (65, 128), (129, 256), (257, 14001)]:
            subset = [i for i in group if low <= costs[i]-abs(lengths[i][0]-lengths[i][1]) <= high]
            if subset:
                work = {arm: median(sum(d[i] for i in subset) for d, _ in rows)/1e6
                        for arm, rows in samples.items()}
                bins[f"{lo}-{hi}:e{low}-{high}"] = dict(n=len(subset), worker_ms=work)
    jobs = []
    for i in changed:
        d = abs(lengths[i][0]-lengths[i][1])
        times = {arm: [durations[i] for durations, _ in rows] for arm, rows in samples.items()}
        arm = "1000" if d < 2000 else "2000"
        control = times[PREVIOUS[arm]]
        jobs.append(dict(id=i, difference=d, excess=costs[i]-d, step=arm,
                         times={a: distribution(xs) for a, xs in times.items()},
                         vs_previous=paired(control, times[arm]),
                         worst_saved_ms=min(a-b for a, b in zip(control, times[arm]))/1e6))
    return dict(phases=phases, bins=bins, changed=jobs)


def replay(out):
    evidence, data, inputs, hashes = archive(out, audit, "p2b")
    cells = {}
    for work, panel in inputs.items():
        n = len(panel[2])
        counts = attempts(panel)
        for row in counts.values():
            row["wfa2"] = n - row["excess"] + row["restarts"]
        for p in (4, 10):
            samples = {name: {arm: group[work, p, arm] for arm in RULES} for name, group in data.items()}
            rounds = [timing(samples[name], n) for name in ("a", "b")]
            decisions = {arm: {c: verdict([r[arm]["vs"][c] for r in rounds])
                               for c in rounds[0][arm]["vs"]} for arm in PREVIOUS}
            cells[f"{work}_{p}"] = dict(pairs=n, attempts=counts, rounds=rounds, comparisons=decisions,
                                        diagnostic=diagnostics(samples["trace"], panel))
    return dict(**evidence, cells=cells, previous=PREVIOUS, parity_errors=0, input_sha256=hashes)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    print(json.dumps(replay(parser.parse_args().out), indent=2, allow_nan=False))
