"""Prepare pinned, disjoint maize prescreen inputs. No aligner or timing data."""
import argparse
import csv
import gzip
import hashlib
import json
import tarfile
from bisect import bisect_left, bisect_right, insort
from collections import Counter, defaultdict
from pathlib import Path

from check_wk24 import PANEL, LOCK, read
from maize_panel import K, ROOT, digest, fasta, position, require, write_tsv
from wk16_panel import unique
from wk24_panel import FOUNDERS, prior_spans


SPLITS = {"development": range(1, 5), "evaluation": range(5, 7)}
BINS = ((50, 287), (288, 999), (1000, 3999), (4000, 6000), (6001, 10000))
CELLS = [f"gap_{a}_{b}" for a, b in BINS] + ["complex", "repeat", "ordinary", "mixed"]
TARGET = {cell: 2048 if cell == "mixed" else 64 for cell in CELLS}
GOLD = ROOT / "testdata/golden/maize-gaps"
DATA = ROOT / "data/maize-gaps"
ALIGN = "alignable_region"
SALT = "wk-gap-v1"
HEADER = "cell id chrom founder q0 q1 c0 c1 left right blocks event repeat query_sha256 candidate_sha256".split()


def sha(s):
    return hashlib.sha256(s.encode("ascii")).hexdigest()


def pinned(name):
    require(digest(PANEL / "SHA256SUMS") == LOCK, "WK24 lock")
    expected = dict(line.split()[::-1] for line in (PANEL / "SHA256SUMS").read_text().splitlines())
    require(digest(PANEL / name) == expected[name], name)
    return PANEL / name


def sources(cache, extra, archive):
    with pinned("sources.tsv").open() as f:
        pins = {r["id"]: r for r in csv.DictReader(f, delimiter="\t")}
    files = {"Dryad": archive}
    for name in ("B73", *FOUNDERS, "EDTA"):
        folder = extra if name in ("B97", "Ki11") else cache
        files[name] = folder / pins[name]["url"].split("/")[-1]
    for name, path in files.items():
        require(digest(path) == pins[name]["sha256"], str(path))
    return pins, files


def exclusions():
    seen = prior_spans()
    for split in SPLITS:
        for r in read(pinned(f"{split}.jsonl")):
            for name, v in r["windows"][-1]["sequences"].items():
                a, b = v["span"]
                seen[name, r["chrom"]].add((a-K, b+K))
    return defaultdict(list, {k: sorted(v) for k, v in seen.items()})


def conflict(intervals, a, b):
    i = bisect_left(intervals, (b+K,))
    return i > 0 and intervals[i-1][1] > a-K


def blocks(data, founder, chrom):
    lines = data.decode("ascii").splitlines()
    require(lines[0].split()[3] == founder + "_Chr", founder)
    x = y = 0
    out = []
    for line in lines[1:]:
        c, a, b, d, e, f, kind, key = line.split()
        a, b, e, f = map(position, (a, b, e, f))
        require(c == d == str(chrom) and x+1 == a <= b and y+1 == e <= f, key)
        out.append((x, b, y, f, kind, key))
        x, y = b, f
    return out


def nominations(rows, founder, chrom, salt=SALT):
    # Hash before extraction, limiting only the prefix in each source stratum.
    insertions = ("structural_insertion_inB73", "structural_insertion_in" + founder)
    pools = defaultdict(list)

    def offer(kind, i, j, a, b, event):
        left, right = rows[i], rows[j]
        if left[4] != ALIGN or right[4] != ALIGN or a-K < left[0] or b+K > right[1]:
            return
        rank = sha(f"{salt}:{kind}:{founder}:{chrom}:{a}:{b}")
        pools[kind].append((rank, kind, a, b, left, right, event))

    for i in range(1, len(rows)-1):
        a, b, e, f, kind, key = rows[i]
        d = abs((b-a)-(f-e))
        if kind in insertions and 50 <= d <= 10000:
            cell = next(k for k, (_, hi) in zip(CELLS, BINS) if d <= hi)
            offer(cell, i-1, i+1, a-2000, b+2000, kind + ":" + key)
        elif kind == "unalignable" and d <= 100 and 300 <= min(b-a, f-e) <= 4000:
            offer("complex", i-1, i+1, a-2000, b+2000, kind + ":" + key)
        if kind in insertions and i+3 < len(rows) and rows[i+2][4] in insertions:
            u, v, w, z, other, key2 = rows[i+2]
            if (other != kind and max(v-a, z-e) <= 7000
                    and max(b-a, f-e) >= 288 and abs((v-a)-(z-e)) <= 100):
                offer("complex", i-1, i+3, a-2000, v+2000, key + "+" + key2)
    ends = [r[1] for r in rows]
    for a in range(5000, ends[-1]-4000-K, 10000):
        b = a + 4000
        i, j = bisect_right(ends, a-K), bisect_right(ends, b+K-1)
        # No interior event or length criterion for mixed nominations.
        offer("mixed", i, j, a, b, ".")
        if i == j:
            offer("control", i, j, a, b, ".")
    for kind, pool in pools.items():
        n = 1400 if kind == "mixed" else 400 if kind == "control" else 120
        yield from sorted(pool)[:n]


def anchor(q, c, block, at, left):
    # Check exact forward-only uniqueness in both local search bands.
    x, y, u, v = block[:4]
    for offset in (0, 47, 94, 141):
        i = at + (offset if left else -offset)
        if i < x or i+K > y:
            continue
        word = q[i:i+K]
        if set(word) - set(b"ACGT"):
            continue
        center = v-(y-i) if left else u+(i-x)
        j = unique(c, word, max(u, center-1024), min(v, center+1024+K))
        if j is not None and unique(q, word, max(x, i-1024), min(y, i+1024+K)) == i:
            return i, j, word.decode("ascii")


def extract(q, c, founder, chrom, item, counts):
    rank, kind, start, end, l, r, event = item
    left = anchor(q, c, l, start-K, True)
    right = anchor(q, c, r, end, False)
    if not left or not right:
        counts["anchor"] += 1
        return
    a, e, lo = left
    a, e = a+K, e+K
    b, f, hi = right
    if not 1000 <= f-e <= 14000:
        counts["size"] += 1
        return
    d = abs((b-a)-(f-e))
    if kind.startswith("gap"):
        kind = next((k for k, (x, y) in zip(CELLS, BINS) if x <= d <= y), None)
    if not kind or (kind in ("complex", "control") and d > 100):
        counts["delta"] += 1
        return
    # bytes.translate validates both natural interiors without padding.
    if q[a:b].translate(None, b"ACGT") or c[e:f].translate(None, b"ACGT"):
        counts["ambiguous"] += 1
        return
    return dict(rank=rank, cell=kind, chrom=chrom, founder=founder,
                q0=a, q1=b, c0=e, c1=f, left=lo, right=hi,
                blocks=l[5]+":"+r[5], event=event, repeat=0,
                query=q[a:b].decode(), candidate=c[e:f].decode())


def collect(files, pins, counts, *, salt=SALT, chroms=range(1, 7)):
    wanted = {pins[f"{f}:chr{c}"]["member"]: (f, c) for f in FOUNDERS for c in chroms}
    jobs = {}
    with tarfile.open(files["Dryad"], "r|gz") as tar:
        for member in tar:
            if member.name in wanted:
                f, c = wanted.pop(member.name)
                data = tar.extractfile(member).read()
                require(hashlib.sha256(data).hexdigest() == pins[f"{f}:chr{c}"]["sha256"], member.name)
                rows = blocks(data, f, c)
                jobs[f, c] = (rows[-1][1], rows[-1][3], list(nominations(rows, f, c, salt)))
    require(not wanted, "missing summaries")
    names = {f"chr{c}": c for c in chroms}
    queries = {names[n]: q for n, q in fasta(files["B73"]) if n in names}
    result = defaultdict(list)
    for founder in FOUNDERS:
        for contig, bases in fasta(files[founder]):
            if contig not in names:
                continue
            c = names[contig]
            q = queries[c]
            nq, nc, tasks = jobs.pop((founder, c))
            require((len(q), len(bases)) == (nq, nc), contig)
            split = "development" if c <= 4 else "evaluation"
            for task in tasks:
                counts[split]["nominated"] += 1
                row = extract(q, bases, founder, c, task, counts[split])
                if row:
                    result[c].append(row)
        print("Extracted", founder, flush=True)
    require(not jobs, "missing chromosomes")
    return result


def annotate(path, candidates):
    index = {}
    for c, rows in candidates.items():
        rows.sort(key=lambda x: x["q0"])
        index[f"B73_chr{c}"] = ([r["q0"] for r in rows], rows)
    with gzip.open(path, "rt") as f:
        for line in f:
            if line.startswith("#"):
                continue
            name, _, kind, start, end, *_ = line.split("\t")
            if name not in index or kind == "target_site_duplication":
                continue
            starts, rows = index[name]
            a, b = int(start)-1, int(end)
            for r in rows[bisect_right(starts, a-14000):bisect_left(starts, b)]:
                if 5*(min(r["q1"], b)-max(r["q0"], a)) >= 4*(r["q1"]-r["q0"]):
                    r["repeat"] = 1


def select(rows, seen, counts):
    selected = defaultdict(list)
    # Draw mixed first; targeted enrichment must not deplete its population.
    for r in sorted(rows, key=lambda r: (r["cell"] != "mixed", r["rank"])):
        cell = r["cell"]
        if cell == "control":
            cell = r["cell"] = "repeat" if r["repeat"] else "ordinary"
        spans = [(seen[name, r["chrom"]], r[k+"0"], r[k+"1"])
                 for name, k in (("B73", "q"), (r["founder"], "c"))]
        if len(selected[cell]) >= TARGET[cell]:
            counts["quota"] += 1
        elif any(conflict(*s) for s in spans):
            counts["overlap"] += 1
        else:
            for intervals, a, b in spans:
                insort(intervals, (a-K, b+K))
            r["id"] = len(selected[cell])
            selected[cell].append(r)
            counts["selected"] += 1
    return selected


def generate(args):
    for folder in (args.out, args.data):
        require(not folder.exists() or not any(folder.iterdir()), f"need empty output: {folder}")
    pins, files = sources(args.cache, args.extra, args.archive)
    seen = exclusions()
    counts = defaultdict(Counter)
    candidates = collect(files, pins, counts)
    annotate(files["EDTA"], candidates)
    args.out.mkdir(parents=True, exist_ok=True)
    args.data.mkdir(parents=True, exist_ok=True)
    summary = {"source_lock": LOCK, "target": TARGET, "counts": counts, "splits": {}}
    for split, chroms in SPLITS.items():
        selected = select([r for c in chroms for r in candidates[c]], seen, counts[split])
        info = summary["splits"][split] = {}
        manifest = []
        for cell in CELLS:
            path = args.data / f"{split}-{cell}.tsv"
            rows = selected[cell]
            require(rows, f"empty {split} {cell}")
            write_tsv(path, ["id", "query", "candidate"],
                      ((r["id"], r["query"], r["candidate"]) for r in rows))
            info[cell] = dict(n=len(rows), shortfall=TARGET[cell]-len(rows), sha256=digest(path),
                              b73_longer=sum(len(r["query"]) > len(r["candidate"]) for r in rows),
                              founder_longer=sum(len(r["query"]) < len(r["candidate"]) for r in rows))
            for r in rows:
                for k in ("query", "candidate"):
                    r[k+"_sha256"] = sha(r[k])
                manifest.append([r[k] for k in HEADER])
        write_tsv(args.out / f"{split}.tsv", HEADER, manifest)
        print(split, counts[split], {k: v["n"] for k, v in info.items()})
    (args.out / "summary.json").write_text(json.dumps(summary, indent=2, sort_keys=True)+"\n")
    files = sorted(args.out.iterdir())
    (args.out / "SHA256SUMS").write_text("".join(f"{digest(p)}  {p.name}\n" for p in files))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("cache", type=Path)
    p.add_argument("--extra", type=Path, default=ROOT / "data/wk16")
    p.add_argument("--archive", type=Path, default=ROOT / "testdata/summarised_AnchorWave_Regions.tar.gz")
    p.add_argument("--out", type=Path, default=GOLD / "panel")
    p.add_argument("--data", type=Path, default=DATA)
    generate(p.parse_args())
