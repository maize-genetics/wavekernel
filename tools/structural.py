"""Validate Experiment 2 rounds and emit a CSV of per-batch medians."""

import argparse
import csv
import sys
from datetime import datetime, timezone
from pathlib import Path
from statistics import median

from wk_controls import cell, check, load


def replay(rows, round_number, *, comparisons=None):
    header, before, *samples, after = rows
    methods = [dict(engine="pool")] + [
        dict(engine="metal", extension="two_bit", limit=k) for k in (128, 288)
    ]
    check(header["schema"] == "wavekernel-structural-v1"
          and header["round"] == round_number and header["seed"] == 0x3200 + round_number
          and header["backend"] == "Metal" and header["build"]["profile"] == "release"
          and header["parity_verified"] and not header["mock"]
          and header["engine_workers"] == dict(single=1, pool=10, metal_recovery=4)
          and header["methods"] == methods and header["trials"] == 10
          and header["warmups"] == 2 and header["backbone_bp"] == 2000
          and len(header["plan"]) == (7 if header["large"] else 61), "unexpected run")
    if header["large"]:
        primary = [dict(kind="control", background_percent=1, pairs=50000)]
        primary.extend(dict(kind="insertion", bp=bp, background_percent=1, pairs=50000)
                       for bp in (10, 50, 100, 200, 300, 500))
        check(header["plan"] == (primary if round_number == 1 else primary[::-1]),
              "unexpected primary plan")
    check(before["point"] == "before" and after["point"] == "after", "missing telemetry")
    workloads = [r for r in samples if r["type"] == "workload"]
    check(len(workloads) == len(header["plan"]), "incomplete run")
    records = iter(samples)
    scores = {}
    results = []
    for work, row in zip(header["plan"], workloads):
        check(row["control"] == dict(cell=work, seed=header["seed"]), "wrong workload")
        arms = cell(records, header, row, [], "ordinary")
        if comparisons is not None:
            for limit in (128, 288):
                arm = arms[f"two_bit_{limit}"]
                stats = arm["vs"]["pool"]
                comparisons.setdefault((work.get("bp", 0), limit), []).append(dict(
                    round=round_number, cpu_ms=arms["pool"]["ns"]["median"] / 1e6,
                    gpu_path_ms=arm["ns"]["median"] / 1e6,
                    speedup=stats["ratio"]["median"], wins=stats["wins"], losses=stats["losses"],
                    fallback=arm["recovered"], pairs=work["pairs"]))
        costs = row["optimal_costs"]
        kind, rate, n = work["kind"], work["background_percent"], work["pairs"]
        bp = work.get("bp")
        if bp is not None:
            check(min(costs) >= bp + 1 and (rate or max(costs) == bp + 1), "gap cost")
            check(costs == scores.setdefault((rate, bp), costs), "asymmetric pair scores")
        result = dict(round=round_number, kind=kind, background_pct=rate, bp=bp,
                      blocks=work.get("blocks"), pairs=n, median_cost=median(costs))
        for name, arm in arms.items():
            result[name + "_ms"] = round(arm["ns"]["median"] / 1e6, 4)
            if name != "pool":
                result[name + "_completed"] = arm["completed"]
                result[name + "_fallback_pct"] = round(100 * arm["recovered"] / n, 2)
                result[name + "_fallback_ms"] = round(arm["recovery_ns"]["median"] / 1e6, 4)
        results.append(result)
    check(next(records, None) is None, "extra records")
    return results


def verdict(rounds):
    """Apply Experiment 1's rule separately to each GPU limit."""
    check([r["round"] for r in rounds] == [1, 2], "need two independent rounds")
    if any(r["fallback"] == r["pairs"] for r in rounds):
        return "All fallback"
    if all(r["wins"] >= 8 for r in rounds):
        return "GPU"
    if all(r["losses"] >= 8 for r in rounds):
        return "CPU"
    return "Unclear"


def heatmap(comparisons, host, date):
    from xml.sax.saxutils import escape

    colors = {"GPU": "#00735c", "CPU": "#d7e4f5", "Unclear": "#fae8bc", "All fallback": "#e8ecef"}
    ink, muted = "#153148", "#486277"
    svg = ['<svg xmlns="http://www.w3.org/2000/svg" width="1360" height="904" '
           'viewBox="0 0 1360 904" font-family="Helvetica Neue,Arial,sans-serif" '
           'role="img" aria-labelledby="title desc">',
           '<title id="title">When did the GPU beat 10 CPU workers?</title>',
           '<desc id="desc">Paired speedups and CPU fallback by insertion size, '
           'GPU score limit and independent round. Tabular results are in timings.tsv.</desc>']

    def box(x, y, w, h, fill):
        svg.append(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{fill}"/>')

    def text(x, y, value, size=19, color=ink, bold=False, center=False):
        svg.append(f'<text x="{x}" y="{y}" fill="{color}" font-size="{size}" '
                   f'font-weight="{700 if bold else 400}" text-anchor="{"middle" if center else "start"}">'
                   f'{escape(str(value))}</text>')

    box(0, 0, 1360, 904, "white")
    text(42, 53, "When did the GPU beat 10 CPU workers?", 37, bold=True)
    text(42, 91, "WaveKernel   /   Experiment 2   /   50,000 pairs per batch   /   2,000 bp backgrounds with 1% substitutions", 22, muted)
    for x, (label, color) in zip([42, 271, 504, 800], colors.items()):
        box(x, 119, 26, 22, color)
        text(x + 37, 137, {"GPU": "GPU faster", "CPU": "CPU faster", "Unclear": "No consistent win",
                           "All fallback": "CPU rescored every pair"}[label])
    lengths = sorted({bp for bp, _ in comparisons})
    text(42, 194, "Insertion (bp)", 21, bold=True)
    for j, bp in enumerate(lengths):
        text(301 + 156*j, 194, bp, 23, bold=True, center=True)
    for i, limit in enumerate((128, 288)):
        top = 213 + 256*i
        text(42, top+34, f"GPU limit {limit}", 23, bold=True)
        for row, name in enumerate(["Speedup · R1", "Speedup · R2", "Fallback · R1", "Fallback · R2"]):
            text(42, top+85+row*41, name, 19, muted)
        for j, bp in enumerate(lengths):
            runs = comparisons[bp, limit]
            label = verdict(runs)
            x = 226 + 156*j
            box(x, top, 150, 52, colors[label])
            text(x+75, top+34, label, 21, "white" if label == "GPU" else ink, True, True)
            for r, run in enumerate(runs):
                box(x, top+56+41*r, 150, 40, "#f2f6f9")
                text(x+75, top+85+41*r, f'{run["speedup"]:.2f}×', 22, ink, True, True)
                pct = 100 * run["fallback"] / run["pairs"]
                text(x+75, top+167+41*r, f"{pct:.2f}%" if 0 < pct < 100 else f"{pct:.0f}%",
                     19, muted, center=True)
    box(42, 723, 1270, 2, "#d7e4ec")
    text(42, 760, "Above 1× favors the GPU. Speedup is the median paired CPU time divided by GPU time, including CPU fallback.", 20)
    text(42, 795, "R1 and R2 use fresh sequences. A win requires a time ratio above 1.05 in at least 8 of 10 trials in each round.")
    text(42, 829, "Fallback is the share of pairs rescored by four CPU workers. A fully recovered batch cannot establish a GPU win.")
    text(42, 873, f"Source: WaveKernel Experiment 2   /   {host}   /   {date} UTC   /   Two-bit Metal vs. WFA2   /   128 and 288 are score limits.", 18, muted)
    return "\n".join(svg + ["</svg>"]) + "\n"


def write_report(folder, comparisons, header):
    date = datetime.fromtimestamp(header["session"] / 1e9, timezone.utc).date()
    chart = heatmap(comparisons, header["adapter"], date)
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "heatmap.svg").write_text(chart, encoding="utf-8")
    with (folder / "timings.tsv").open("w", newline="") as stream:
        fields = ["bp", "limit", "verdict", *comparisons[0, 128][0]]
        table = csv.DictWriter(stream, fieldnames=fields, delimiter="\t", lineterminator="\n")
        table.writeheader()
        for (bp, limit), runs in sorted(comparisons.items()):
            for run in runs:
                table.writerow(dict(bp=bp, limit=limit, verdict=verdict(runs), **run))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rounds", nargs=2, type=Path)
    parser.add_argument("--report-dir", type=Path, help="write primary heatmap and paired timings")
    args = parser.parse_args()
    first, second = map(load, args.rounds)
    a, b = first[0], second[0]
    check(a["plan"] == b["plan"][::-1] and a["session"] != b["session"]
          and all(a[k] == b[k] for k in ("large", "adapter", "binary_sha256", "os")),
          "rounds must be independent reversed runs of the same configuration")
    check(not args.report_dir or a["large"], "heatmap requires the 50,000-pair runs")
    comparisons = {} if args.report_dir else None
    results = replay(first, 1, comparisons=comparisons) + replay(second, 2, comparisons=comparisons)[::-1]
    if args.report_dir:
        write_report(args.report_dir, comparisons, a)
    writer = csv.DictWriter(sys.stdout, fieldnames=results[0].keys(), lineterminator="\n")
    writer.writeheader()
    writer.writerows(results)


if __name__ == "__main__":
    main()
