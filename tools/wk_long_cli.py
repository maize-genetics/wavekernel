"""Epic 6 P3: compare the release FASTA command with direct CPU calls; replay offline."""
import argparse
import gzip
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from run_gap_range import output, source_patch
import wk_long as wk
from wk_long import check, encode, sha
import wk_long_maize as maize
import wk_long_panel as panel
from wk_paths import check_cigar


DOC = wk.ROOT / "docs/handoffs/epic-6"
BUILD = ["cargo", "build", "--locked", "--release", "--features", "wfa2",
         "--bin", "wavekernel", "--example", "wk_long", "--message-format=json"]
SOURCES = ["examples/wk_long.rs", "examples/wk_long", "tools/wk_long_cli.py", "tests/align.rs"]
STREAM = (128, 512, 2048)
OPTIONS = ["--threads", "4", "--batch-size", "16"]
HEADER = "pair_id query_id reference_id query_len reference_len cost query_end reference_end".split()


def expected():
    # Neither the direct worker nor the command receives any oracle costs.
    synthetic = [[i, row[1], row[2], row[-1]] for i, row in enumerate(wk.reference())]
    development = maize.replay(panel.DOC / "P6-maize.jsonl")
    groups = {"synthetic": synthetic}
    for cell in panel.TARGET:
        groups[cell] = [[r["id"], r["q"], r["c"], r["cost"]] for r in development if r["cell"] == cell]
    return groups


def control(tmp, exe, name, line, ref):
    ident, q, r = line.split(b"\t")
    check([int(ident), len(q), len(r)] == ref[:3], "input order or length")
    # The existing single-pair worker calls CpuScorer and CpuAligner separately.
    with tempfile.TemporaryFile() as stdin:
        stdin.write(line + b"\n")
        stdin.seek(0)
        trial = wk.launch(tmp, [name], lambda raw: json.loads(raw.read_bytes()),
                          invocation=[exe, "maize-dev", ident.decode()], stdin=stdin)
    row = trial.pop("rows")
    path = row["path"]
    check([row["id"], path["query_end"], path["candidate_end"], row["cost"]] == ref
          and row["status"] == "complete" and row["path_cost"] == row["cost"]
          and row["unit"] == "ns" and row["wfa2"] == "2.3.5"
          and row["query_sha256"] == sha(q) and row["candidate_sha256"] == sha(r), name)
    check_cigar(path["cigar"], q, r, row["cost"], path["runs"])
    trial.update(result=ref, cigar_sha256=sha(path["cigar"].encode()), rescored=path["rescored"])
    return trial


def inputs(tmp, name, lines):
    files = []
    for side, prefix in enumerate(("q", "r"), start=1):
        path = tmp / f"{name}-{prefix}.fa"
        with path.open("xb") as f:
            for line in lines:
                fields = line.split(b"\t")
                f.write(b">" + prefix.encode() + fields[0] + b"\n" + fields[side] + b"\n")
        files.append(path)
    return files


def verify_tsv(raw, lines, refs, cigar):
    rows = raw.read_text(encoding="utf-8").splitlines()
    check(len(rows) == len(refs) + 1 and rows[0].split("\t") == HEADER + (["cigar"] if cigar else []),
          "TSV header or count")
    results = []
    for i, (line, ref, row) in enumerate(zip(lines, refs, rows[1:])):
        ident, qlen, rlen, cost = ref
        fields = row.split("\t")
        check(len(fields) == 8 + int(cigar) and fields[:8] == list(map(str, [
            i, f"q{ident}", f"r{ident}", qlen, rlen, cost, qlen, rlen])), f"TSV mismatch {i}")
        if cigar:
            _, q, r = line.split(b"\t")
            ops = fields[-1]
            check_cigar(ops, q, r, cost, sum(ops.count(op) for op in "=XID"))
        results.append([i, *ref])
    return sha(encode(results))


def launch_group(tmp, exe, name, lines, refs):
    if name.startswith("stream"):
        files = inputs(tmp, name, lines[:1])
        for path in files:
            member = gzip.compress(path.read_bytes(), mtime=0)
            with path.open("wb") as f:
                for _ in lines:
                    f.write(member)
    else:
        files = inputs(tmp, name, lines)
    digests = [panel.digest(path) for path in files]
    for cigar in (False, True):
        args = ["align", "--query", files[0], "--reference", files[1], *OPTIONS]
        if name == "oversize":
            args.extend(["--max-bases", "110000"])
        if cigar:
            args.append("--cigar")
        label = name + ("-path" if cigar else "-score")
        trial = wk.launch(tmp, [label], lambda raw: verify_tsv(raw, lines, refs, cigar),
                          invocation=[exe, *args])
        trial.update(name=label, inputs=digests, pairs=len(refs), status="complete")
        yield trial


def run(out):
    check(out.resolve().parent == DOC and not out.exists(), "use a new file in docs/handoffs/epic-6")
    panel.check(data=panel.DATA)
    groups = expected()
    patch = source_patch(SOURCES)
    build = subprocess.check_output(BUILD)
    binaries = {r["target"]["name"]: Path(r["executable"])
                for r in map(json.loads, build.splitlines()) if r.get("executable")}
    check(source_patch(SOURCES) == patch, "source changed during build")
    worker = binaries["wk_long"]
    fixtures = subprocess.check_output([worker, "fixtures"], timeout=wk.TIMEOUT)
    check(sha(fixtures) == wk.FIXTURES, "synthetic input changed")
    synthetic = fixtures.splitlines()[1:]
    dev = (panel.DATA / "pairs.tsv").read_bytes().splitlines()[1:]
    meta = dict(schema="wk-cli-dev-1", run_id=out.stem, command=sys.argv, build=BUILD,
                host=wk.host_info(), started_ns=time.time_ns(), unit="ns", options=OPTIONS,
                revision=output("git", "rev-parse", "HEAD"), rustc=output("rustc", "-V"),
                patch_sha256=sha(patch), lock_sha256=panel.digest(wk.ROOT / "Cargo.lock"),
                binaries={k: panel.digest(v) for k, v in binaries.items()}, seed=20261218,
                timeout_s=wk.TIMEOUT, limit_bytes=wk.LIMIT, fixtures=wk.FIXTURES, panel=panel.LOCK)
    with out.open("xb") as f, tempfile.TemporaryDirectory() as scratch:
        tmp = Path(scratch)

        def save(record):
            f.write(encode(record) + b"\n")
            f.flush()

        save(meta)
        try:
            for name, refs in groups.items():
                lines = [synthetic[r[0]] if name == "synthetic" else dev[r[0]] for r in refs]
                for line, ref in zip(lines, refs):
                    save(control(tmp, worker, f"{name}-{ref[0]}", line, ref))
                for trial in launch_group(tmp, binaries["wavekernel"], name, lines, refs):
                    save(trial)
                print(name, len(refs), "direct + CLI checks passed", flush=True)
            for n in STREAM:
                for trial in launch_group(tmp, binaries["wavekernel"], f"stream{n}",
                                          [synthetic[5]] * n, [groups["synthetic"][5]] * n):
                    save(trial)
        except Exception as exc:
            save(dict(error=str(exc), logs={p.name: p.read_text(errors="replace")
                                           for p in tmp.glob("*.log") if p.stat().st_size}))
            raise
        save(dict(sha256=sha(out.read_bytes())))


def replay(path):
    *lines, seal = path.read_bytes().splitlines(keepends=True)
    check(json.loads(seal) == dict(sha256=sha(b"".join(lines))), "checksum")
    meta, *runs = map(json.loads, lines)
    check(meta["schema"] == "wk-cli-dev-1" and meta["build"] == BUILD and meta["options"] == OPTIONS
          and meta["unit"] == "ns" and meta["seed"] == 20261218 and meta["panel"] == panel.LOCK
          and meta["fixtures"] == wk.FIXTURES and meta["timeout_s"] == wk.TIMEOUT
          and meta["limit_bytes"] == wk.LIMIT and meta["host"]["power"] and meta["rustc"]
          and set(meta["binaries"]) == {"wavekernel", "wk_long"}
          and all(map(wk.digest, [meta["patch_sha256"], meta["lock_sha256"], *meta["binaries"].values()])),
          "wrong build or inputs")
    groups = expected()
    check(len(runs) == 78 + 2 * (len(groups) + len(STREAM)), "missing trial")
    for r in runs:
        check(wk.positive(r["wall_ns"]) and r["wall_ns"] <= wk.TIMEOUT * 10**9
              and wk.positive(r["peak_bytes"]) and r["peak_bytes"] <= wk.LIMIT
              and wk.digest(r["raw_sha256"]), "process budget or output digest")
    print("Compact checks only; no CIGAR replay. Times include command startup and stdout.")
    for n in STREAM:
        groups[f"stream{n}"] = [groups["synthetic"][5]] * n
    trials = iter(runs)
    for name, refs in groups.items():
        if not name.startswith("stream"):
            for ref in refs:
                r = next(trials)
                check(r["result"] == ref and wk.digest(r["cigar_sha256"])
                      and type(r["rescored"]) is bool, "direct control")
        results = sha(encode([[i, *ref] for i, ref in enumerate(refs)]))
        hashes = None
        for mode in ("score", "path"):
            r = next(trials)
            check(r["name"] == f"{name}-{mode}" and r["pairs"] == len(refs) and r["status"] == "complete"
                  and r["rows"] == results and len(r["inputs"]) == 2 and all(map(wk.digest, r["inputs"]))
                  and hashes in (None, r["inputs"]), "command results or inputs")
            hashes = r["inputs"]
            sec = r["wall_ns"] / 1e9
            print(r["name"], f'{sec:.4f} s, {r["peak_bytes"]/2**20:.2f} MiB, '
                  f'{len(refs)/sec:.1f} pairs/s, {sum(q+c for _, q, c, _ in refs)/sec:.0f} bases/s')


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["run", "replay"])
    parser.add_argument("path", type=Path)
    args = parser.parse_args()
    if args.command == "run":
        run(args.path)
    replay(args.path)
