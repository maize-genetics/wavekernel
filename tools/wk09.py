"""Verify the WK09 replay against WK08 and export one TSV row per paired trial."""

import csv
import hashlib
import json
import math
import sys
from pathlib import Path
from statistics import median

from wk08 import check, read

HOST = ("packing", "staging", "encoding", "submission", "waiting", "readback", "decoding")


def replay(folder):
    frozen = Path(__file__).resolve().parents[1] / "docs" / "poc"
    read(folder / "smoke.jsonl", "synthetic", "smoke")
    synthetic = read(frozen / "synthetic.jsonl", "synthetic", "full")
    maize = read(frozen / "maize.jsonl", "maize_development", "full")
    baseline = [synthetic[1000, rate, 8192][0] for rate in (1, 5)] + [maize[None, None, 256][0]]
    raw = (folder / "profile.jsonl").read_bytes()
    print("profile.jsonl SHA-256", hashlib.sha256(raw).hexdigest())
    run, *records = map(json.loads, raw.splitlines())
    check(run["schema"] == "wavekernel-metal-profile-v1" and run["mode"] == "profile_metal"
          and not run["mock"] and run["backend"] == "Metal" and run["trials"] == 10
          and run["build"]["profile"] == "release" and len(records) == 66, run)
    print(run["adapter"], "cold ns", run["cold_ns"], "ns/tick", run["timestamp_period_ns"])
    for i, original in enumerate(baseline):
        first, *trials, summary = records[i * 22:(i + 1) * 22]
        work = first["workload"]
        check(first == original, f"WK08 workload, checksum, limit or costs changed: {work}")
        check(summary["type"] == "summary" and summary["valid"] and not summary["eligible"], work)
        for j, t in enumerate(trials):
            trial, pos = divmod(j, 2)
            check(t["type"] == "trial" and t["workload"] == work and not t["mock"]
                  and t["checksum"] == first["checksum"] and t["trial"] == trial
                  and t["position"] == pos and t["profiling"] == bool((trial + pos) % 2)
                  and t["repeats"] == trials[0]["repeats"] > 0 and not t["error"]
                  and not t["raw_disagreements"] and not t["disagreements"]
                  and t["gpu_completed"] == work["pairs"] * t["repeats"]
                  and t["fallback_count"] == t["fallback_ns"] == 0
                  and t["latency_ns"] == t["elapsed_ns"] / t["repeats"], t)
        rows = []
        for trial in range(10):
            off, on = sorted(trials[2 * trial:2 * trial + 2], key=lambda t: t["profiling"])
            p = on["phases"]
            check(off["phases"] is None and p["dispatches"] == on["repeats"], on)
            host = {name: p[name + "_ns"] for name in HOST}
            other = on["elapsed_ns"] - sum(host.values()) - on["fallback_ns"]
            check(other >= 0 and min(host.values()) >= 0, on)
            device = p["gpu_compute_ns"]
            invalid = p["invalid_timestamp_count"]
            check(0 <= invalid <= p["dispatches"], on)
            if run["timestamp_period_ns"] is None or invalid:
                check(device is None, on)
            else:
                check(0 < device <= host["submission"] + host["waiting"], on)
            # Preserve integer totals, not rounded per-batch medians.
            rows.append(dict(cell=work["edit_percent"] or "maize", trial=trial,
                             repeats=on["repeats"], control=off["elapsed_ns"],
                             profiled=on["elapsed_ns"], **host, recovery=on["fallback_ns"],
                             other=other, gpu_compute=device, invalid_timestamps=invalid))
        stats = summary["statistics"]
        deltas = [100 * (r["profiled"] / r["control"] - 1) for r in rows]
        check(math.isclose(median(deltas), stats["overhead_percent"]["median"], abs_tol=1e-10), work)
        print(work, first["checksum"], "repeats", rows[0]["repeats"])
        print("invalid timestamps", sum(r["invalid_timestamps"] for r in rows))
        print("median us/batch", {
            k: round(median(r[k] / r["repeats"] for r in rows) / 1000, 3)
            if all(r[k] is not None for r in rows) else None
            for k in ("control", "profiled", *HOST, "recovery", "other", "gpu_compute")
        })
        print("paired overhead %", stats["overhead_percent"], "ns", stats["overhead_ns"])
        yield from rows


if __name__ == "__main__":
    from contextlib import redirect_stdout

    with redirect_stdout(sys.stderr):
        rows = list(replay(Path(sys.argv[1])))
    writer = csv.DictWriter(sys.stdout, fieldnames=list(rows[0]), delimiter="\t", lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)
