"""Freeze one WK29 build, run one operator-attested process, or replay the archive."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

import wk29
import wk29_overlap
import wk29_panel
import wk29_rank
import wk_controls
from check_maize_gaps import check as regression_inputs
from wk_controls import check, load
from wk_excess import peak_rss


ORDER = ("control-a", "control-b", "control-c", "eval-a", "eval-b")
REST_NS = 300 * 10**9
PROTOCOL = Path("docs/handoffs/epic-3/WK29-freeze.md")


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def save(path, value):
    with path.open("x") as f:
        json.dump(value, f, indent=2, allow_nan=False)
        f.write("\n")


def revision():
    return subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()


def patch():
    paths = ["src", "tests", "tools", "Cargo.toml", "Cargo.lock", "build.rs",
             "testdata/golden/wk29-gaps", str(PROTOCOL)]
    result = subprocess.check_output(["git", "diff", "--binary", "HEAD", "--", *paths])
    extra = subprocess.check_output(["git", "ls-files", "--others", "--exclude-standard",
                                     "-z", "--", *paths])
    for name in extra.split(b"\0"):
        if name:
            diff = subprocess.run(["git", "diff", "--no-index", "--binary", "--",
                                   "/dev/null", os.fsdecode(name)], stdout=subprocess.PIPE)
            check(diff.returncode == 1, "cannot capture untracked source")
            result += diff.stdout
    return result


def power():
    source = subprocess.check_output(["pmset", "-g", "batt"], text=True).splitlines()[0].strip()
    settings = subprocess.check_output(["pmset", "-g", "custom"], text=True).strip()
    check(source and settings, "missing power configuration")
    return dict(power_source=source, power_settings=settings)


def prepare(out, exe, host, preflight):
    check(host.strip() and exe.is_file() and os.access(exe, os.X_OK), "missing executable or host")
    dry = load(preflight)
    wk29.audit(dry, diagnostic=True)
    h = dry[0]
    check(h["binary_sha256"] == sha(exe) and h["revision"] == revision()
          and h["host_label"] == host and 0 < peak_rss(preflight) <= 2**30,
          "preflight host, revision, release or RSS mismatch")
    machine = {k: h[k] for k in ("chip", "adapter", "backend", "adapter_limits", "device_limits",
                                "os", "memory_bytes", "versions", "build")}
    inputs = dict(independent=wk29_panel.check(with_data=True),
                  regression=regression_inputs(with_data=True)["splits"]["evaluation"],
                  synthetic=wk29_overlap.CHECKSUMS, ranking=wk29_rank.CONFIRMATION)
    settings = power()
    out.mkdir(parents=True, exist_ok=False)
    shutil.copy2(exe, out/"wavekernel")
    (out/"source.patch").write_bytes(patch())
    save(out/"plan.json", dict(order=ORDER, host=host, revision=revision(), machine=machine,
                               power=settings, inputs=inputs, preflight_sha256=sha(preflight),
                               binary_sha256=sha(out/"wavekernel"), patch_sha256=sha(out/"source.patch"),
                               protocol_sha256=sha(PROTOCOL), prepared_ns=time.time_ns()))


def read_plan(out):
    plan = json.loads((out/"plan.json").read_text())
    check(plan["order"] == list(ORDER) and plan["protocol_sha256"] == sha(PROTOCOL)
          and plan["patch_sha256"] == sha(out/"source.patch"), "changed freeze or source patch")
    return plan


def verify(out, plan, names):
    """Require complete, distinct launches and immutable raw files, including logs."""
    prior = plan["prepared_ns"]
    runs, peaks = [], []
    for name in names:
        receipt = json.loads((out/f"{name}.json").read_text())
        raw, log = out/f"{name}.jsonl", out/f"{name}.log"
        check(receipt["plan"] == sha(out/"plan.json") and receipt["name"] == name
              and receipt["status"] == 0 and receipt["jsonl"] == sha(raw)
              and receipt["log"] == sha(log), f"failed or changed {name}")
        run = load(raw)
        h = run[0]
        check(receipt["start_ns"] >= prior + REST_NS
              and receipt["start_ns"] <= h["session"] < receipt["end_ns"]
              and h["rested"] is True and h["binary_sha256"] == plan["binary_sha256"]
              and h["host_label"] == plan["host"]
              and all(h[k] == v for k, v in plan["machine"].items())
              and (h["mode"] == "metal_variance" if name.startswith("control")
                   else h["mode"] == "wk29_rank" and h["revision"] == plan["revision"]),
              f"invalid time, build, host or attestation: {name}")
        prior = receipt["end_ns"]
        runs.append(run)
        peaks.append(peak_rss(raw))
        check(0 < peaks[-1] <= 2**30, "over-budget launch")
    return runs, peaks, prior


def launch(out, name):
    check(os.environ.get("WK_RESTED") == "1", "operator must attest awake idle time with WK_RESTED=1")
    plan = read_plan(out)
    index = ORDER.index(name)
    exe = out/"wavekernel"
    check(sha(exe) == plan["binary_sha256"] and revision() == plan["revision"]
          and hashlib.sha256(patch()).hexdigest() == plan["patch_sha256"],
          "changed executable or checkout; do not mix builds")
    check(not any((out/f"{s}.jsonl").exists() for s in ORDER[index:]), "already launched or out of order")
    runs, _, previous = verify(out, plan, ORDER[:index])
    check(power() == plan["power"] and all(
        all(obs.get(k) == v for k, v in plan["power"].items())
        for run in runs for obs in run if obs["type"] == "telemetry"),
        "power configuration changed; keep evidence and do not mix series")
    if index >= 3:
        states = wk_controls.report(runs[:3])["stability"]
        check(states and set(states.values()) <= {"pool", wk_controls.BASELINE},
              "WK21 unstable or untested; keep controls and leave confirmation closed")
    start = time.time_ns()
    check(start >= previous + REST_NS, "less than five minutes since preparation or previous exit")
    raw, log = out/f"{name}.jsonl", out/f"{name}.log"
    flag = "--metal-variance" if index < 3 else "--wk29"
    with raw.open("xb") as output, log.open("xb") as errors:
        result = subprocess.run(["/usr/bin/time", "-l", str(exe.resolve()), "bench",
                                 flag, "--parity-verified"], stdout=output, stderr=errors,
                                env=dict(os.environ, WK_BENCH_HOST=plan["host"]))
    end = time.time_ns()
    save(out/f"{name}.json", dict(name=name, plan=sha(out/"plan.json"), start_ns=start,
                                  end_ns=end, status=result.returncode, jsonl=sha(raw), log=sha(log)))
    check(result.returncode == 0, f"{name} failed; retain the log, do not overwrite")
    print(f"Saved {name}; no other launch started.")


def replay(out):
    plan = read_plan(out)
    runs, peaks, _ = verify(out, plan, ORDER)
    check(all(runs[0][1].get(k) == v for k, v in plan["power"].items()),
          "initial power configuration differs from freeze")
    report = wk29.series(runs[:3], runs[3:], peaks)
    report["controls"] = wk_controls.report(runs[:3])
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    tasks = parser.add_subparsers(dest="action", required=True)
    freeze = tasks.add_parser("prepare")
    freeze.add_argument("out", type=Path)
    freeze.add_argument("--exe", type=Path, required=True)
    freeze.add_argument("--host", required=True)
    freeze.add_argument("--check", type=Path, required=True)
    start = tasks.add_parser("launch")
    start.add_argument("out", type=Path)
    start.add_argument("name", choices=ORDER)
    tasks.add_parser("replay").add_argument("out", type=Path)
    args = parser.parse_args()
    if args.action == "prepare":
        prepare(args.out, args.exe, args.host, args.check)
    elif args.action == "launch":
        launch(args.out, args.name)
    else:
        print(json.dumps(replay(args.out), indent=2, allow_nan=False))
