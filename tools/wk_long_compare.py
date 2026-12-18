"""Epic 6 P4: development CPU comparisons on frozen inputs; compact offline replay."""
import argparse
import ctypes.util
from dataclasses import dataclass
import gzip
import importlib.util
import json
from math import ceil
from pathlib import Path
import shutil
from statistics import median
import subprocess
import sys
import tempfile
import time

from run_gap_range import output, source_patch
import wk_long as wk
from wk_long import check, encode, positive, sha
import wk_long_cli as cli
import wk_long_panel as panel
import wk_long_workers as worker
from wk_paths import check_cigar, inputs


BUILD = ["cargo", "build", "--locked", "--release", "--features", "wfa2",
         "--bin", "wavekernel", "--message-format=json"]
TEST = ["--ignored", "--exact", "cpu::diagnostic::compare::measure", "--nocapture"]
SOURCES = ["tools/wk_long_compare.py", "tools/wk_long_cli.py", "tools/wk_long.py",
           "tools/wk_long_panel.py", "tools/wk_long_workers.py", "tools/wk_paths.py"]
PINS = {
    "synthetic": "d35b8638d1846d4e31df342edc4aea7caf9dacb2fc60cd9da081321cf8dd555f",
    "strict": worker.STRICT,
    "short": "1570dc884fdf19a6204c1a542304c13f1ee182963ab455965168ae611a2c446e",
    "oversize": "86a97570dd9ec066e1df61c0a1dd189a538d7ea85e681462116caa7e7e4c273b",
    "stream": "6d37683199fc24163f140cc089917fb920e6e5a6f6d749e2d3db5183f6c28850",
}
SCALES = {f"{n}kb": n * 1000 for n in (250, 500, 1000)}
OBJECTIVE = "global, fixed ends, match 0, mismatch 1, gap k+1, no heuristic"
CONFIG = dict(schema="wk-compare-dev-1", unit="ns", build=[BUILD, worker.BUILD], test=TEST,
              wavekernel="0.1.0", wfa2="2.3.5", seed=20261218, fixtures=wk.FIXTURES, panel=panel.LOCK,
              timeout_s=wk.TIMEOUT, limit_bytes=wk.LIMIT, objective=OBJECTIVE)


def known():
    cases = [(b"ACGT", b"ACGT", 0), (b"ACGT", b"ATGT", 1)]
    for gap in (b"T", b"TTT"):
        for at in (0, 2, 4):
            short = b"ACGA"
            long = short[:at] + gap + short[at:]
            cases.extend([(short, long, len(gap)+1), (long, short, len(gap)+1)])
    # Every base must be substituted or gapped. All substitutions attain the bound.
    cases.append((b"A"*32768, b"C"*32768, 32768))
    return cases


def generated(name):
    if name == "known":
        return known()
    n = SCALES[name]
    return [(b"A"*n, b"A"*(n-1) + b"C", 1)]


def references():
    groups = cli.expected()
    groups["stream"] = [groups["synthetic"][5]] * 128
    for name in ("known", *SCALES):
        groups[name] = [[i, len(q), len(r), cost] for i, (q, r, cost) in enumerate(generated(name))]
    return groups


def lines_for(name, refs):
    if name in panel.TARGET:
        data = (panel.DATA / "pairs.tsv").read_bytes().splitlines()[1:]
        return [data[r[0]] for r in refs]
    if name in ("synthetic", "stream"):
        lines = [b"%d\t%s\t%s" % (i, *inputs(row[0], row[3:6]))
                 for i, row in enumerate(wk.reference())]
        check(sha(b"id\tquery\tcandidate\n" + payload(lines)) == wk.FIXTURES, "synthetic export")
        return [lines[r[0]] for r in refs]
    return [b"%d\t%s\t%s" % (i, q, r) for i, (q, r, _) in enumerate(generated(name))]


def payload(lines):
    return b"\n".join(lines) + b"\n"


def input_pin(name, refs):
    if name in PINS:
        return PINS[name]
    return sha(payload(lines_for(name, refs)))


def optional():
    report = {}
    for name, exe, module in (("ksw2", "ksw2", "ksw2"), ("parasail", "parasail_aligner", "parasail"),
                              ("minimap2", "minimap2", "mappy")):
        detected = [shutil.which(exe), ctypes.util.find_library(name),
                    importlib.util.find_spec(module) is not None]
        report[name] = dict(status="untested", detected=detected,
                            reason="requires verified adapter" if any(detected) else "not detected")
    report["wfa-gpu"] = dict(status="deferred", reason="WK27: same-host NVIDIA required")
    return report


@dataclass(frozen=True)
class Adapter:
    kind: str
    mode: str

    @property
    def name(self):
        return f"{self.kind}-{self.mode}"

    @property
    def command(self):
        if self.kind in ("api", "native"):
            return ["control", *TEST]
        suffix = ".fa.gz" if self.kind == "gzip" else ".fa"
        return ["wavekernel", "align", "--query", "q"+suffix, "--reference", "r"+suffix,
                "--output", "out.tsv"] + (["--cigar"] if self.mode == "path" else [])

    def invocation(self, tmp, binaries, workers, size, limit):
        exe, *args = self.command
        if exe == "wavekernel":
            args = [tmp / a if a.endswith((".fa", ".gz", ".tsv")) else a for a in args]
            args += ["--threads", str(workers), "--batch-size", str(size), "--max-bases", str(limit)]
        return [binaries[exe], *args]


ARMS = {f"{kind}-{mode}": Adapter(kind, mode) for mode in ("score", "path")
        for kind in ("api", "plain", "gzip", "native")}


def settings(name):
    limit = SCALES.get(name, 110000 if name == "oversize" else 100000)
    return dict(batch=min(16, 8000000 // limit), max_bases=limit)


def schedule(matched):
    # Gate every implementation/output before performance work. No timed gate rows.
    for name in ("known", "synthetic", "strict", "short", "oversize", "stream", *SCALES):
        multi = name in ("synthetic", "strict", "short", "stream")
        for workers in ((1, 4, 10) if multi else (1,)):
            count = 3 if name in ("synthetic", "short", "stream") else 1
            trials = range(-2, 10) if matched and multi else range(count)
            for trial in trials:
                for mode in ("score", "path"):
                    arms = [a for a in ARMS.values() if a.mode == mode and
                            (a.kind != "native" or workers == 1 and trial == 0)]
                    offset = (trial // 2) % len(arms)
                    order = arms[offset:] + arms[:offset]
                    for arm in reversed(order) if trial % 2 else order:
                        yield name, workers, trial, arm


def read_control(path, arm, workers, size, digest, lines, refs):
    raw = path.read_bytes().splitlines()
    header, = [json.loads(s[3:]) for s in raw if s.startswith(b"P4 ")]
    rows, = [json.loads(s[5:]) for s in raw if s.startswith(b"ROWS ")]
    stages = header.pop("stages")
    check(header == dict(arm=arm.name, workers=workers, batch=size, unit="ns", input=digest)
          and len(rows) == len(refs), "worker configuration or count")
    rescored = []
    results = []
    for i, (row, ref, line) in enumerate(zip(rows, refs, lines)):
        check(row[:2] == [i, ref[-1]], f"wrong score or order at {i}")
        if arm.mode == "path":
            _, _, qend, rend, recheck, runs, cigar = row
            check([qend, rend] == ref[1:3] and type(recheck) is bool, f"path metadata at {i}")
            _, q, r = line.split(b"\t")
            check_cigar(cigar, q, r, row[1], runs)
            if recheck:
                rescored.append(i)
        else:
            check(len(row) == 2, "unexpected path")
        results.append([i, *ref])
    return dict(stages=stages, rescored=rescored, results=sha(encode(results)))


def launch(tmp, binaries, spec, lines, refs, digest):
    name, workers, trial, arm = spec
    size = settings(name)["batch"]
    command = arm.invocation(tmp, binaries, workers, size, settings(name)["max_bases"])
    with tempfile.TemporaryFile() as stdin:
        if arm.kind in ("api", "native"):
            stdin.write(encode([arm.name, workers, size]) + b"\n" + payload(lines))
            stdin.seek(0)
            def parse(raw):
                return read_control(raw, arm, workers, size, digest, lines, refs)
        else:
            dest = tmp / "out.tsv"
            def parse(raw):
                check(not raw.stat().st_size, "unexpected stdout")
                result = cli.verify_tsv(dest, lines, refs, arm.mode == "path")
                return dict(results=result, output=panel.digest(dest))
        run = wk.launch(tmp, ["child"], parse, invocation=command, stdin=stdin)
    run.update(run.pop("rows"))
    if arm.kind in ("plain", "gzip"):
        run["stages"] = dict(elapsed=run["wall_ns"])
        run["raw_sha256"] = run.pop("output")
        dest.unlink()
    (tmp / "child.jsonl").unlink()
    (tmp / "child.log").unlink()
    return dict(panel=name, workers=workers, trial=trial, arm=arm.name, input=digest,
                status="compatible" if name == "known" else "complete", **run)


def audit(row, spec, refs, digest, recoveries):
    name, workers, trial, arm = spec
    check((row["panel"], row["workers"], row["trial"], row["arm"], row["input"])
          == (name, workers, trial, arm.name, digest), "trial order or input")
    check(row["status"] == ("compatible" if name == "known" else "complete") and wk.digest(row["raw_sha256"])
          and row["results"] == sha(encode([[i, *ref] for i, ref in enumerate(refs)])),
          "invalid status or ordered results")
    wall, s = row["wall_ns"], row["stages"]
    check(positive(wall) and wall <= wk.TIMEOUT * 10**9 and positive(row["peak_bytes"])
          and row["peak_bytes"] <= wk.LIMIT, "process budget")
    if arm.kind in ("gzip", "plain"):
        check(s == dict(elapsed=wall) and "rescored" not in row, "CLI wall scope")
        return
    check(all(positive(s[k]) for k in ("setup", "elapsed", "serialize"))
          and s["setup"] + s["elapsed"] + s["serialize"] <= wall, "stage time")
    native = arm.kind == "native"
    for k in ("compute", "convert", "validate"):
        required = native and (k != "validate" or arm.mode == "path")
        check(positive(s[k]) if required else s[k] == 0, "native timing")
    check(s["compute"] + s["convert"] + s["validate"] <= s["elapsed"], "native elapsed")
    ids = row.get("rescored")
    check(isinstance(ids, list) and ids == sorted(set(ids))
          and all(type(i) is int and 0 <= i < len(refs) for i in ids), "missing rechecks")
    if arm.mode == "path":
        check(recoveries.setdefault(name, ids) == ids, "changed rechecks")
    else:
        check(not ids, "unexpected recheck")


def prepare(tmp, name, refs):
    lines = lines_for(name, refs)
    check(sha(payload(lines)) == input_pin(name, refs), "input pin")
    for line, ref in zip(lines, refs):
        ident, q, r = line.split(b"\t")
        check([int(ident), len(q), len(r)] == ref[:3], "input order or length")
    for path, side in zip(cli.inputs(tmp, "src", lines), ("q", "r")):
        path.rename(tmp / (side + ".fa"))
        data = (tmp / (side + ".fa")).read_bytes()
        (tmp / (side + ".fa.gz")).write_bytes(gzip.compress(data, mtime=0))
    return lines


def build(args):
    rows = subprocess.check_output(args).splitlines()
    exe, = [Path(r["executable"]) for r in map(json.loads, rows) if r.get("executable")]
    return exe


def run(out, matched):
    check(out.resolve().parent == cli.DOC and not out.exists(), "use a fresh Epic 6 filename")
    panel.check(data=panel.DATA)
    groups = references()
    patch = source_patch(SOURCES)
    binaries = dict(wavekernel=build(BUILD), control=build(worker.BUILD))
    check(output("cargo", "pkgid", "biodiff-wfa2-sys").endswith("@" + CONFIG["wfa2"])
          and output("cargo", "pkgid", "wavekernel").endswith("#" + CONFIG["wavekernel"]),
          "changed package versions; review adapter configuration")
    check(source_patch(SOURCES) == patch, "source changed during build")
    meta = dict(CONFIG, run_id=out.stem, command=sys.argv, started_ns=time.time_ns(),
                host=wk.host_info(), rustc=output("rustc", "-V"), matched=matched,
                revision=output("git", "rev-parse", "HEAD"), patch_sha256=sha(patch),
                lock_sha256=panel.digest(wk.ROOT / "Cargo.lock"), optional=optional(),
                binaries={k: panel.digest(v) for k, v in binaries.items()},
                commands={k: a.command for k, a in ARMS.items()},
                settings={k: settings(k) for k in groups})
    with out.open("xb") as f, tempfile.TemporaryDirectory() as scratch:
        def save(row):
            f.write(encode(row) + b"\n")
            f.flush()
        save(meta)
        previous, recoveries = None, {}
        for spec in schedule(matched):
            name, workers, trial, arm = spec
            refs = groups[name]
            tmp = Path(scratch) / name
            if name != previous:
                tmp.mkdir()
                lines = prepare(tmp, name, refs)
                digest = input_pin(name, refs)
                previous = name
                print(name, len(refs), "pairs", flush=True)
            try:
                row = launch(tmp, binaries, spec, lines, refs, digest)
                audit(row, spec, refs, digest, recoveries)
                save(row)
            except Exception as exc:
                save(dict(panel=name, workers=workers, trial=trial, arm=arm.name, error=str(exc),
                          status="timeout" if isinstance(exc, TimeoutError) else "failed",
                          logs={p.name: p.read_text(errors="replace") for p in tmp.glob("*.log")}))
                raise
        save(dict(sha256=sha(out.read_bytes())))


def summary(rows, groups):
    times, peaks = {}, {}
    for r in rows:
        if r["trial"] < 0 or r["panel"] == "known":
            continue
        key = r["panel"], r["workers"], r["arm"]
        times.setdefault(key, []).append(r["stages"]["elapsed"])
        peaks[key] = max(peaks.get(key, 0), r["peak_bytes"])
    print("panel workers arm n median_ms p95_ms peak_MiB pairs/s bases/s plain_minus_arm_ms")
    for (name, workers, arm), ns in times.items():
        refs = groups[name]
        base = times[name, workers, "plain-" + ARMS[arm].mode]
        saved = "-" if ARMS[arm].kind == "native" else f"{median(x-y for x,y in zip(base, ns))/1e6:.3f}"
        sec = median(ns) / 1e9
        print(name, workers, arm, len(ns), f"{sec*1000:.3f}",
              f"{sorted(ns)[ceil(.95*len(ns))-1]/1e6:.3f}",
              f"{peaks[name, workers, arm]/2**20:.2f}", f"{len(refs)/sec:.2f}",
              f"{sum(q+r for _,q,r,_ in refs)/sec:.0f}", saved)


def replay(path):
    *body, seal = path.read_bytes().splitlines(keepends=True)
    check(json.loads(seal) == dict(sha256=sha(b"".join(body))), "checksum or incomplete run")
    meta, *rows = map(json.loads, body)
    check(all(meta.get(k) == v for k, v in CONFIG.items()) and type(meta["matched"]) is bool
          and meta["commands"] == {k: a.command for k, a in ARMS.items()}
          and meta["host"]["power"] and meta["rustc"] and len(meta["revision"]) == 40
          and set(meta["binaries"]) == {"control", "wavekernel"}
          and all(map(wk.digest, [meta["lock_sha256"], meta["patch_sha256"], *meta["binaries"].values()])),
          "run configuration")
    groups = references()
    check(meta["settings"] == {k: settings(k) for k in groups}, "panel settings")
    tools = meta["optional"]
    check(set(tools) == {"ksw2", "parasail", "minimap2", "wfa-gpu"}
          and tools["wfa-gpu"]["status"] == "deferred"
          and all(tools[k]["status"] == "untested" and tools[k]["reason"] ==
                  ("requires verified adapter" if any(tools[k]["detected"]) else "not detected")
                  for k in ("ksw2", "parasail", "minimap2")), "unsupported external comparison")
    pins = {k: input_pin(k, v) for k, v in groups.items()}
    specs = list(schedule(meta["matched"]))
    check(len(rows) == len(specs), "missing or extra trials")
    recoveries = {}
    for row, spec in zip(rows, specs):
        audit(row, spec, groups[spec[0]], pins[spec[0]], recoveries)
    print("Development only; compact replay, no raw CIGARs.", len(rows), "complete, 0 failures.")
    for name, info in meta["optional"].items():
        print(name, info["status"], info["reason"])
    summary(rows, groups)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["run", "replay"])
    parser.add_argument("path", type=Path)
    parser.add_argument("--matched", action="store_true", help="two warmups + ten trials on multi-worker panels")
    args = parser.parse_args()
    if args.command == "run":
        run(args.path, args.matched)
    replay(args.path)
