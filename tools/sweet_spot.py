"""Validate two Experiment 1 launches and write a paired timing TSV and heatmap."""
import argparse
import csv
import gzip
import itertools
import re
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path
from statistics import median
from xml.sax.saxutils import escape

from wk08 import check
from wk_controls import compare, load


SIZES = (1000, 10000, 50000, 100000)
LENGTHS = (150, 500, 1000, 2000, 5000, 10000, 25000)
RATES = (10, 50, 100, 200, 500, 1000, 1500)
METHODS = ["cpu4", "cpu10", "gpu128", "gpu288"]
GRID = list(itertools.product(SIZES, LENGTHS, RATES))


def deferred(n, length, rate):
    if n * length > 500_000_000:
        return "query base budget"
    if length * rate > {1000: 300, 10000: 200}.get(n, 100) * 10000:
        return "nominal edit budget"
    return None


def observations(row, n):
    times = {method: [] for method in METHODS}
    repeats = {}
    misses = dict(cpu4=0, cpu10=0, gpu128=row["over_128"], gpu288=row["over_288"])
    check(0 <= misses["gpu288"] <= misses["gpu128"] <= n, "invalid oracle counts")
    check(len(row["trials"]) == 40, "incomplete trial list")
    for i in range(10):
        offset = i // 2 % 4
        order = METHODS[offset:] + METHODS[:offset]
        if i % 2:
            order.reverse()
        for j, method in enumerate(order):
            record = row["trials"][4*i + j]
            check((record["trial"], record["method"]) == (i, method), "wrong trial order")
            m = record["metrics"]
            k = m["repeats"]
            completed = n - misses[method] if method.startswith("gpu") else 0
            check(k == repeats.setdefault(method, k) and 1 <= k <= 4096
                  and m["error"] is None and m["raw_disagreements"] == m["disagreements"] == 0
                  and m["gpu_completed"] == completed * k
                  and m["fallback_count"] == misses[method] * k
                  and bool(m["fallback_ns"]) == bool(misses[method])
                  and 0 <= m["fallback_ns"] <= m["elapsed_ns"] and m["elapsed_ns"] > 0,
                  f"invalid metrics: {method} trial {i}")
            times[method].append(m["elapsed_ns"] / k)
    return times, misses


def read(rows, rnd):
    h, before, *cells, after = rows
    check(h["type"] == "run" and h["schema"] == "wavekernel-sweet-spot-v1"
          and h["mode"] == "sweet_spot" and h["round"] == rnd and h["seed"] == 0x3100 + rnd
          and h["source"] == "synthetic" and h["timing"] == "paired_host_end_to_end"
          and h["build"]["profile"] == "release" and h["backend"] == "Metal"
          and h["parity_verified"] and not h["mock"] and h["methods"] == METHODS
          and h["engine_workers"] == dict(single=1, pool=[4, 10], metal_recovery=4)
          and h["encoding"] == "two_bit" and h["lanes"] == 64 and h["pairs_per_workgroup"] == 1
          and h["limits"] == [128, 288] and h["warmups"] == 2 and h["trials"] == 10
          and re.fullmatch("[a-f0-9]{64}", h["binary_sha256"]), "wrong experiment configuration")
    check(len(cells) == len(GRID), "incomplete grid")
    for point, rec in (("before", before), ("after", after)):
        check(rec["type"] == "telemetry" and rec["point"] == point, "missing telemetry")
        check(rec["power_source"] and rec["power_settings"], "unavailable power data")
    results = {}
    for key, row in zip(GRID if rnd == 1 else reversed(GRID), cells):
        n, length, rate = key
        check(row["cell"] == dict(layout="grouped", pairs=n, length=length, edit_bps=rate),
              f"wrong cell: {key}")
        skip = None if h["full"] else deferred(*key)
        if skip:
            check(row["type"] == "deferred" and row["reason"] == skip, f"unexpected skip: {key}")
            continue
        check(row["type"] == "cell" and not row["mock"] and row["seed"] == h["seed"]
              and re.fullmatch("[a-f0-9]{64}", row["checksum"]), f"invalid input: {key}")
        results[key] = (*observations(row, n), row["checksum"])
    return results


def outcome(stats, eligible):
    if not eligible:
        return "all_fallback"
    if all(s["wins"] >= 8 for s in stats):
        return "GPU"
    if all(s["losses"] >= 8 for s in stats):
        return "CPU"
    return "inconclusive"


def summarize(runs):
    first, second = [read(rows, i) for i, rows in enumerate(runs, 1)]
    headers = [rows[0] for rows in runs]
    check(headers[0]["session"] != headers[1]["session"], "duplicate launch")
    a, b = [{k: v for k, v in h.items() if k not in ("cold_ns", "round", "seed", "session")}
            for h in headers]
    check(a == b, "different binaries or settings")
    power = {(t["power_source"], t["power_settings"]) for rows in runs for t in (rows[1], rows[-1])}
    check(len(power) == 1, "power changed; do not combine launches")
    results = {}
    for key in GRID:
        n, length, rate = key
        row = results[key] = dict(pairs=n, length_bp=length, edit_percent=rate/100)
        if key not in first:
            row.update(vs_cpu4="deferred", vs_cpu10="deferred", reason=deferred(*key))
            continue
        rounds = first[key], second[key]
        check(rounds[0][2] != rounds[1][2], f"repeated input: {key}")
        for i, (times, misses, _) in enumerate(rounds, 1):
            for method in METHODS:
                row[f"{method}_ms_{i}"] = round(median(times[method]) / 1e6, 6)
            for gpu in METHODS[2:]:
                row[f"{gpu}_fallback_{i}"] = misses[gpu]
        for cpu in METHODS[:2]:
            winners = []
            for gpu in METHODS[2:]:
                stats = [compare(t[cpu], t[gpu]) for t, _, _ in rounds]
                label = f"{gpu}_vs_{cpu}"
                row[label] = outcome(stats, all(m[gpu] < n for _, m, _ in rounds))
                for i, s in enumerate(stats, 1):
                    row[f"{label}_speedup_{i}"] = round(s["ratio"]["median"], 4)
                    row[f"{label}_wins_{i}"] = s["wins"]
                    row[f"{label}_losses_{i}"] = s["losses"]
                if row[label] == "GPU":
                    winners.append(gpu[3:])
            if winners:
                verdict = "+".join(winners)
            elif all(row[f"{g}_vs_{cpu}"] == "CPU" for g in METHODS[2:]):
                verdict = "CPU"
            else:
                verdict = "inconclusive"
            row[f"vs_{cpu}"] = verdict
    return results


def heatmap(results, host, date):
    colors = {"CPU": "#d7e4f5", "128": "#00735c", "288": "#006974",
              "128+288": "#114939", "inconclusive": "#fae8bc", "deferred": "#eff1f4"}
    labels = {"inconclusive": "?", "deferred": "–", "128+288": "Both"}
    svg = ['<svg xmlns="http://www.w3.org/2000/svg" width="1360" height="1010" '
           'viewBox="0 0 1360 1010" font-family="Helvetica Neue,Arial,sans-serif">',
           '<rect width="100%" height="100%" fill="white"/>']

    def text(x, y, s, size=18, align="start", bold=False, color="#153148"):
        svg.append(f'<text x="{x}" y="{y}" font-size="{size}" fill="{color}" text-anchor="{align}" '
                   f'font-weight="{700 if bold else 400}">{escape(str(s))}</text>')

    text(42, 52, "When did the GPU beat 10 CPU workers?", 36, bold=True)
    text(42, 87, "WaveKernel   /   Two-bit Metal vs. WFA2   /   End-to-end time including CPU recovery", 22)
    for x, key, description in [(42, "CPU", "CPU beat both"), (249, "128", "GPU 128"), (411, "288", "GPU 288"),
                                (574, "128+288", "Both GPU limits"), (805, "inconclusive", "Inconclusive"),
                                (1022, "deferred", "Not measured")]:
        svg.append(f'<rect x="{x}" y="113" width="24" height="22" fill="{colors[key]}"/>')
        text(x+33, 131, description)
    for k, n in enumerate(SIZES):
        x, y = 42 + k % 2 * 654, 183 + k // 2 * 375
        text(x, y, f"{n:,} pairs", 24, bold=True)
        text(x+612, y, "Nominal edit rate", 17, "end")
        text(x, y+37, "Bases", bold=True)
        for j, rate in enumerate(RATES):
            text(x+116+j*76, y+37, f"{rate/100:g}%", align="middle", bold=True)
        for i, length in enumerate(LENGTHS):
            top = y+49+i*41
            text(x+67, top+25, f"{length:,}", align="end")
            for j, rate in enumerate(RATES):
                left = x+80+j*76
                verdict = results[n, length, rate]["vs_cpu10"]
                svg.append(f'<rect x="{left}" y="{top}" width="72" height="37" fill="{colors[verdict]}"/>')
                color = "white" if verdict in ("128", "288", "128+288") else "#153148"
                text(left+36, top+25, labels.get(verdict, verdict), 18, "middle", True, color)
    text(42, 935, "128 and 288 are GPU score limits. A win needs a time ratio above 1.05 in at least 8 of 10 trials in each of two rounds.", 19)
    text(42, 971, f"Source: WaveKernel Experiment 1   /   {host}   /   {date} UTC   /   Synthetic DNA, independent seeds per round", 18)
    return "\n".join(svg + ["</svg>"]) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", nargs=2, type=Path)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    runs = [load(path) for path in args.files]
    results = summarize(runs)
    args.out.mkdir(parents=True, exist_ok=True)
    for cpu in METHODS[:2]:
        print(cpu, dict(Counter(r[f"vs_{cpu}"] for r in results.values())))
    with (args.out / "timings.tsv").open("w", newline="") as f:
        fields = list(dict.fromkeys(k for row in results.values() for k in row))
        writer = csv.DictWriter(f, fields, delimiter="\t", lineterminator="\n")
        writer.writeheader()
        writer.writerows(results.values())
    header = runs[0][0]
    date = datetime.fromtimestamp(header["session"]/1e9, timezone.utc).date()
    (args.out / "heatmap.svg").write_text(heatmap(results, header["adapter"], date))
    for i, path in enumerate(args.files, 1):
        if path.suffix != ".gz":
            (args.out / f"round-{i}.jsonl.gz").write_bytes(gzip.compress(path.read_bytes(), mtime=0))


if __name__ == "__main__":
    main()
