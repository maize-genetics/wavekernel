"""Capture two CPU-only development rounds and a separate trace on the M5."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

from wk29_series import power, revision, save, sha
from wk_controls import check
from wk_excess import peak_rss


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def source_patch(extra_paths=()):
    # Include the untracked example and modules, not unrelated reports or raw runs.
    paths = ["Cargo.toml", "Cargo.lock", "build.rs", "src", "examples/wk_gap_range.rs",
             "tools/run_gap_range.py", *extra_paths]
    patch = subprocess.check_output(["git", "diff", "--binary", "HEAD", "--", *paths])
    extra = subprocess.check_output(["git", "ls-files", "-oz", "--exclude-standard", "--", *paths])
    for name in filter(None, extra.split(b"\0")):
        diff = subprocess.run(["git", "diff", "--no-index", "--binary", "--", "/dev/null",
                               os.fsdecode(name)], stdout=subprocess.PIPE)
        check(diff.returncode == 1, "cannot capture untracked source")
        patch += diff.stdout
    return patch


def run(out, p2b=False):
    chip = output("sysctl", "-n", "machdep.cpu.brand_string")
    check(chip == "Apple M5", "expected local M5")
    out.mkdir(parents=True, exist_ok=False)
    patch, head = source_patch(), revision()
    (out/"source.patch").write_bytes(patch)
    subprocess.run(["cargo", "build", "--locked", "--release", "--features", "wfa2",
                    "--example", "wk_gap_range"], check=True)
    target = json.loads(output("cargo", "metadata", "--no-deps", "--format-version", "1"))
    exe = out/"wk_gap_range"
    shutil.copy2(Path(target["target_directory"])/"release/examples/wk_gap_range", exe)
    manifest = dict(revision=head, patch_sha256=sha(out/"source.patch"), binary_sha256=sha(exe),
                    chip=chip, memory_bytes=int(output("sysctl", "-n", "hw.memsize")),
                    os=output("sw_vers", "-productVersion"), power=power())
    if p2b:
        manifest["study"] = "p2b"
    save(out/"manifest.json", manifest)
    for name in ("a", "b", "trace"):
        check(revision() == head and source_patch() == patch and sha(exe) == manifest["binary_sha256"]
              and power() == manifest["power"], "source, release or power changed")
        raw, log = out/f"{name}.jsonl", out/f"{name}.log"
        command = ["/usr/bin/time", "-l", str(exe.resolve())]
        if p2b:
            command.append("--p2b")
        if name == "trace":
            command.append("--trace")
        start = time.time_ns()
        with raw.open("xb") as f, log.open("xb") as err:
            subprocess.run(command, stdout=f, stderr=err, check=True)
        end = time.time_ns()
        check(power() == manifest["power"] and 0 < peak_rss(raw) <= 2**30,
              "changed power or invalid peak RSS")
        save(out/f"{name}.json", dict(name=name, manifest=sha(out/"manifest.json"),
                                     start_ns=start, end_ns=end, raw=sha(raw), log=sha(log)))
        print(f"Saved {raw}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path, help="new directory under runs/")
    parser.add_argument("--p2b", action="store_true", help="compare adjacent cutoffs and excess caps")
    args = parser.parse_args()
    run(args.out, args.p2b)
