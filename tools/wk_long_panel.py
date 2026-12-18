"""Epic 5 P6: unscored, fixed-width maize development draw. No evaluation mode."""
import argparse
from bisect import bisect_right, insort
from collections import Counter, defaultdict
import csv
import gzip
import hashlib
import json
from pathlib import Path
import tarfile
import tempfile

import maize_gaps as gaps
import p1_panel as p1
import wk29_panel as wk
from maize_panel import K, ROOT, digest, require, write_tsv


DOC = ROOT / "docs/handoffs/epic-5"
PANEL = DOC / "P6-development"
DATA = ROOT / "data/long-p6-dev"
SALT = "wavekernel-epic5-p6-dev-v1"
CHROMS = tuple(gaps.SPLITS["development"])
PREFIX = 128
TARGET = {"strict": 16, "short": 8, "oversize": 4}
HEADER = ("id cell rank founder chrom strand q0 q1 c0 c1 left right "
          "left_block right_block query_sha256 candidate_sha256").split()
PINS = dict(wk24=gaps.LOCK, maize_gaps=wk.PRIOR_SHA, wk29=wk.PANEL_SHA, epic4=p1.LOCK)
LOCK = "16db10820ddc6d6464be3140699a04169bcfbbfbea3794ba052e9aace64f39a4"


def exclusions():
    # p1.exclusions includes WK03 challenges, WK16, all WK24 splits, both
    # gap splits and WK29 itself. Check and add Epic 4's own three cells.
    p1.check()
    spans, pairs = p1.exclusions()
    with (p1.PANEL / "manifest.tsv").open() as f:
        for row in csv.DictReader(f, delimiter="\t"):
            pairs.add(p1.fingerprint(row))
            for key, a, b in wk.spans(row):
                spans[key].append((a, b))
    for key in spans:
        spans[key] = wk.union(spans[key])
    return spans, pairs


def ledger(spans, pairs):
    intervals = [[*key, *span] for key in sorted(spans) for span in spans[key]]
    return dict(merged={f"{n}:chr{c}": len(v) for (n, c), v in spans.items()},
                pairs=len(pairs), sha256=gaps.sha(json.dumps([intervals, sorted(pairs)])))


def rank(founder, chrom, a, b):
    return gaps.sha(f"{SALT}:{founder}:{chrom}:{a}:{b}")


def nominations(rows, founder, chrom, width):
    ends = [r[1] for r in rows]
    grid = range(5000, ends[-1]-width-K+1, 10000)
    for key, a in sorted((rank(founder, chrom, a, a+width), a) for a in grid)[:PREFIX]:
        b = a + width
        yield key, a, b, rows[bisect_right(ends, a-K)], rows[bisect_right(ends, b+K-1)]


def summaries(pins, archive, *, nominate=nominations, inventory_chroms=range(1, 7)):
    wanted = {pins[f"{f}:chr{c}"]["member"]: (f, c)
              for f in gaps.FOUNDERS for c in inventory_chroms}
    jobs, inventory = {}, {}
    with tarfile.open(archive, "r|gz") as tar:
        for member in tar:
            if member.name not in wanted:
                continue
            f, c = wanted.pop(member.name)
            data = tar.extractfile(member).read()
            name = f"{f}:chr{c}"
            require(hashlib.sha256(data).hexdigest() == pins[name]["sha256"], name)
            rows = gaps.blocks(data, f, c)
            inventory[name] = sum(r[4] == gaps.ALIGN for r in rows)
            if c in CHROMS:
                jobs[f, c] = (rows[-1][1], rows[-1][3],
                              [t for w in (100000, 92500) for t in nominate(rows, f, c, w)])
    require(not wanted, "missing summary members")
    return jobs, inventory


def chromosomes(path, buffer):
    # Reuse just two buffers across the five streams. On yield, the first
    # `size` bytes belong to this record; no read-ahead into the shared buffer.
    upper = bytes(range(256)).upper()
    wanted = {f"chr{c}" for c in CHROMS}
    name, header, size = None, b"", 0
    with gzip.open(path, "rb") as f:
        for chunk in iter(lambda: f.read(512 << 10), b""):
            for i, part in enumerate(chunk.split(b">")):
                if i:
                    if name in wanted:
                        yield name, size
                    name, header, size = None, b"", 0
                if name is None:
                    line, sep, part = part.partition(b"\n")
                    header += line
                    if not sep:
                        continue
                    name = header.split()[0].decode()
                if name in wanted:
                    bases = part.translate(upper, b"\r\n")
                    require(size+len(bases) <= len(buffer), "FASTA exceeds block bounds")
                    buffer[size:size+len(bases)] = bases
                    size += len(bases)
        if name in wanted:
            yield name, size


def take(stream, chrom):
    name, size = next(stream, (None, None))
    require(name == f"chr{chrom}", f"missing or out-of-order chr{chrom}")
    return size


def anchor(q, c, block, i, left):
    # Offset zero only: inward shifts would change the fixed B73 width.
    x, y, u, v = block[:4]
    if block[4] != gaps.ALIGN or not x <= i <= y-K:
        return None, "exterior"
    word = q[i:i+K]
    if len(word) != K or word.translate(None, b"ACGT"):
        return None, "anchor_bases"
    center = v-(y-i) if left else u+(i-x)
    lo, hi = max(u, center-1024), min(v, center+1024+K)
    if c.find(word, lo, hi) < 0:
        return None, "anchor_absent"
    j = gaps.unique(c, word, lo, hi)
    if j is None or gaps.unique(q, word, max(x, i-1024), min(y, i+1024+K)) != i:
        return None, "anchor_ambiguous"
    return j, None


def extract(q, c, founder, chrom, task, spans):
    key, a, b, left, right = task
    if gaps.conflict(spans["B73", chrom], a, b):
        return None, "prior_b73"
    lo, reason = anchor(q, c, left, a-K, True)
    if reason:
        return None, reason
    hi, reason = anchor(q, c, right, b, False)
    if reason:
        return None, reason
    lo += K
    if hi <= lo:
        return None, "non_collinear"
    if gaps.conflict(spans[founder, chrom], lo, hi):
        return None, "prior_founder"
    query, candidate = q[a:b], c[lo:hi]
    if query.translate(None, b"ACGT") or candidate.translate(None, b"ACGT"):
        return None, "interior_bases"
    cell = "strict" if b-a == 100000 else "short"
    if hi-lo > 100000:
        cell = "oversize" if cell == "strict" and hi-lo <= 110000 else None
    return dict(rank=key, cell=cell, founder=founder, chrom=chrom, strand="+",
                q0=a, q1=b, c0=lo, c1=hi, left=q[a-K:a].decode(), right=q[b:b+K].decode(),
                left_block=left[5], right_block=right[5],
                query=query.decode(), candidate=candidate.decode()), None


def reverse_pair(row):
    return tuple(sorted(gaps.sha(row[k].translate(str.maketrans("ACGT", "TGCA"))[::-1])
                        for k in ("query", "candidate")))


def group(row):
    return f"{row['founder']}:{int(row['q1'])-int(row['q0'])}"


def select(rows, spans, pairs, counts, spool):
    selected, totals = [], Counter()
    for row in sorted(rows, key=lambda r: (list(TARGET).index(r["cell"]), r["rank"])):
        cell, count = row["cell"], counts[group(row)]
        if totals[cell] == TARGET[cell]:
            count["quota"] += 1
            continue
        spool.seek(row["offset"])
        row["query"], row["candidate"] = spool.readline().decode().rstrip("\n").split("\t")
        for k in ("query", "candidate"):
            row[k+"_sha256"] = gaps.sha(row[k])
        fp = p1.fingerprint(row)
        if fp in pairs or reverse_pair(row) in pairs:
            count["duplicate"] += 1
        elif any(gaps.conflict(spans[k], a+K, b-K) for k, a, b in wk.spans(row)):
            count["overlap"] += 1
        else:
            for k, a, b in wk.spans(row):
                insort(spans[k], (a, b))
            pairs.add(fp)
            totals[cell] += 1
            count["selected_"+cell] += 1
            selected.append(dict(row, id=len(selected)))
    return selected, {k: n-totals[k] for k, n in TARGET.items()}


def distribution(lengths, width):
    return dict(n=len(lengths), min=min(lengths), max=max(lengths),
                shorter=sum(n < width for n in lengths), equal=lengths.count(width),
                longer=sum(n > width for n in lengths), above_cap=sum(n > 100000 for n in lengths))


def collect(files, jobs, spans, spool):
    q, c = (bytearray(max(job[i] for job in jobs.values())) for i in (0, 1))
    streams = {f: chromosomes(files[f], c) for f in gaps.FOUNDERS}
    queries = chromosomes(files["B73"], q)
    counts, lengths, candidates = defaultdict(Counter), defaultdict(list), []
    for chrom in CHROMS:
        qsize = take(queries, chrom)
        for founder in gaps.FOUNDERS:
            csize = take(streams[founder], chrom)
            nq, nc, tasks = jobs.pop((founder, chrom))
            require((qsize, csize) == (nq, nc), "FASTA vs summary lengths")
            for task in tasks:
                g = f"{founder}:{task[2]-task[1]}"
                count = counts[g]
                count["nominated"] += 1
                row, reason = extract(q, c, founder, chrom, task, spans)
                if reason:
                    count[reason] += 1
                    continue
                lengths[g].append(row["c1"]-row["c0"])
                if row["cell"]:
                    row["offset"] = spool.tell()
                    spool.write((row.pop("query")+"\t"+row.pop("candidate")+"\n").encode())
                    candidates.append(row)
                else:
                    count["out_of_range"] += 1
        print("Extracted chr", chrom, flush=True)
    queries.close()
    for stream in streams.values():
        stream.close()
    return candidates, counts, lengths


def generate(cache, panel, data):
    require(not panel.exists() and not data.exists(), "use fresh panel and data directories")
    require(ROOT / "data" in data.resolve().parents, "keep raw sequences in data/")
    pins, files = gaps.sources(cache, ROOT / "data/wk16",
                               ROOT / "testdata/summarised_AnchorWave_Regions.tar.gz")
    spans, pairs = exclusions()
    prior = ledger(spans, pairs)
    jobs, inventory = summaries(pins, files["Dryad"])
    # Don't retain all eligible sequences while waiting for global hash order.
    with tempfile.TemporaryFile(dir=ROOT / "data") as spool:
        candidates, counts, lengths = collect(files, jobs, spans, spool)
        selected, shortfall = select(candidates, spans, pairs, counts, spool)
    require(all(sum(c.values()) == 2*c["nominated"] for c in counts.values()), "accounting")
    panel.mkdir(parents=True)
    data.mkdir(parents=True)
    write_tsv(data / "pairs.tsv", wk.BASES, ([r[k] for k in wk.BASES] for r in selected))
    write_tsv(panel / "manifest.tsv", HEADER, ([r[k] for k in HEADER] for r in selected))
    summary = dict(salt=SALT, locks=PINS, prior=prior, alignable=inventory,
                   prefix=PREFIX, target=TARGET, shortfall=shortfall, counts=counts,
                   partner_bp={k: distribution(v, int(k.split(":")[1])) for k, v in lengths.items()},
                   manifest=digest(panel / "manifest.tsv"), inputs=digest(data / "pairs.tsv"))
    (panel / "summary.json").write_text(json.dumps(summary, indent=2, sort_keys=True)+"\n")
    print("Summary lock:", digest(panel / "summary.json"), "shortfall:", shortfall)


def check(panel=PANEL, data=None):
    require(digest(panel / "summary.json") == LOCK, "changed P6 summary")
    summary = json.loads((panel / "summary.json").read_text())
    spans, pairs = exclusions()
    require(summary["prior"] == ledger(spans, pairs) and summary["locks"] == PINS
            and summary["salt"] == SALT and summary["prefix"] == PREFIX
            and summary["target"] == TARGET, "prior ledger or sampling rule changed")
    require(digest(panel / "manifest.tsv") == summary["manifest"], "changed P6 manifest")
    with (panel / "manifest.tsv").open() as f:
        reader = csv.DictReader(f, delimiter="\t")
        require(reader.fieldnames == HEADER, "manifest columns")
        rows = list(reader)
    expected = [k for k, n in TARGET.items() for _ in range(n-summary["shortfall"][k])]
    require([r["cell"] for r in rows] == expected, "strata or shortfall")
    for i, r in enumerate(rows):
        f, c, cell = r["founder"], int(r["chrom"]), r["cell"]
        a, b = int(r["q0"]), int(r["q1"])
        nq, nc = wk.lengths(r)
        require(r["id"] == str(i) and f in gaps.FOUNDERS and c in CHROMS and r["strand"] == "+"
                and a >= 5000 and (a-5000) % 10000 == 0 and rank(f, c, a, b) == r["rank"]
                and (not i or rows[i-1]["cell"] != cell or rows[i-1]["rank"] < r["rank"]),
                "development ID, split or rank")
        require(nq == (92500 if cell == "short" else 100000)
                and (100000 < nc <= 110000 if cell == "oversize" else 0 < nc <= 100000),
                "wrong stratum length")
        require(all(len(r[k]) == K and not set(r[k])-set("ACGT") and r[k+"_block"]
                    for k in ("left", "right")), "anchor")
        fp = p1.fingerprint(r)
        require(fp not in pairs, "duplicate or swapped")
        pairs.add(fp)
        for key, start, end in wk.spans(r):
            require(start >= 0, "negative anchor")
            spans[key].append((start, end))
    # Independent sorted sweep, not the sampler's predecessor search.
    for key, intervals in spans.items():
        intervals.sort()
        require(all(b <= c for (_, b), (c, _) in zip(intervals, intervals[1:])), f"overlap {key}")
    if data:
        wk.check_data(data / "pairs.tsv", summary["inputs"], rows)
        with (data / "pairs.tsv").open() as f:
            for r in csv.DictReader(f, delimiter="\t"):
                require(reverse_pair(r) not in pairs - {p1.fingerprint(rows[int(r["id"])])},
                        "reverse complement duplicate")
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    gen = commands.add_parser("generate")
    gen.add_argument("cache", type=Path)
    gen.add_argument("--panel", required=True, type=Path)
    verify = commands.add_parser("check")
    verify.add_argument("--panel", default=PANEL, type=Path)
    verify.add_argument("--with-data", action="store_true")
    for cmd in (gen, verify):
        cmd.add_argument("--data", type=Path, default=DATA)
    args = parser.parse_args()
    if args.command == "generate":
        generate(args.cache, args.panel, args.data)
    with_data = args.command == "generate" or args.with_data
    print("Checked development loci:", len(check(args.panel, args.data if with_data else None)))
