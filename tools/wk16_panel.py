"""Prepare the matched-length WK16 panel without invoking any scorer."""

import hashlib
import json
import sys
import tarfile
from bisect import bisect_right
from collections import Counter, defaultdict
from fractions import Fraction
from pathlib import Path

from check_maize import check, rows
from maize_panel import (ARCHIVE, DRYAD_URL, EDTA, K, ROOT, annotate, digest,
                         fasta, gc, grid, position, require, write_tsv, FLANK_SHA256)


FOLDER = ROOT / "testdata/golden/maize-v2"
OLD = ROOT / "testdata/golden/maize"
FOUNDERS = ("B97", "Ki11")
NAMES = ("B73", *FOUNDERS)
CHROMS = range(1, 9)
LENGTHS = (150, 1000)
PREFIX = 2048
QUOTA = 12
REASONS = ("old_panel", "b73", "region", "anchor", "interior", "overlap",
           "unmatched", "unvisited", "selected")
NEW = {
    "B97": "10c6f1358a88422cf894260c476b9e53d46cc9c5f62488e7f87226ba5faabf3c",
    "Ki11": "51bc519c67803c21004b635f7300df4a644ccfe13ec7b2fa0ee1c393b75339b8",
}


def split(chrom):
    return "performance" if chrom <= 4 else "evaluation"


def previous():
    spans = defaultdict(set)
    for filename in ("manifest.tsv", "challenges.tsv"):
        for r in rows(OLD / filename):
            spans[int(r["chr"])].add((int(r["b73_start"]) - K, int(r["b73_end"]) + K))
    return spans


def sources(cache, extra, archive):
    pins = {name: sha for sha, name in (s.split() for s in (ROOT / "tools/maize.sha256").read_text().splitlines())}
    files = {"Dryad": archive, "EDTA": cache / EDTA, "grid": cache / "flanks-2048.tsv"}
    pins["flanks-2048.tsv"] = FLANK_SHA256
    urls = {"Dryad": DRYAD_URL, "grid": "WK03:maize_flanks/2048",
            "EDTA": f"https://download.maizegdb.org/Zm-B73-REFERENCE-NAM-5.0/{EDTA}"}
    for name in NAMES:
        build = f"Zm-{name}-REFERENCE-NAM-{'5.0' if name == 'B73' else '1.0'}"
        files[name] = (cache if name == "B73" else extra) / f"{build}.fa.gz"
        urls[name] = f"https://download.maizegdb.org/{build}/{build}.fa.gz"
        if name in NEW:
            pins[files[name].name] = NEW[name]
    records = []
    for key, path in files.items():
        expected = pins[ARCHIVE if key == "Dryad" else path.name]
        require(digest(path) == expected, path)
        records.append((key, urls[key], expected, "."))
    return files, records


def regions(archive, groups, records):
    members = {f"./summarised_AnchorWave_Regions/B73_{f}_regions/chr{c}_B73_{f}_summarised_regions.tsv":
               (f, c) for f in FOUNDERS for c in CHROMS}
    sizes = {}
    with tarfile.open(archive, "r|gz") as tar:
        for member in tar:
            if member.name not in members:
                continue
            f, chrom = members.pop(member.name)
            data = tar.extractfile(member).read()
            records.append((f"{f}:chr{chrom}", DRYAD_URL, hashlib.sha256(data).hexdigest(), member.name))
            lines = data.decode("ascii").splitlines()
            require(lines[0].split() == (f"B73_Chr B73_StartPos B73_EndPos {f}_Chr "
                    f"{f}_StartPos {f}_EndPos Reformat_Type AW_Block").split(), member.name)
            x = y = 0
            ends, blocks = [], []
            for line in lines[1:]:
                c, a, b, d, lo, hi, kind, block = line.split()
                a, b, lo, hi = map(position, (a, b, lo, hi))
                require(c == d == str(chrom) and x+1 == a <= b and y+1 == lo <= hi, block)
                x, y = b, hi
                ends.append(b)
                blocks.append((a-1, b, lo-1, hi, kind, block))
            require(sizes.setdefault(("B73", chrom), x) == x, chrom)
            sizes[f, chrom] = y
            for w in groups[chrom, 1000]:
                a, b, lo, hi, kind, block = blocks[bisect_right(ends, w.start-K)]
                if kind == "alignable_region" and b >= w.start+1000+K:
                    w.regions[f] = (a, b, lo, hi, block)
    require(not members, "missing Dryad member")
    return sizes


def unique(seq, word, start, end):
    hit = seq.find(word, start, end)
    rc = word.translate(bytes.maketrans(b"ACGT", b"TGCA"))[::-1]
    if hit < 0 or seq.find(word, hit+1, end) >= 0 or seq.find(rc, start, end) >= 0:
        return None
    return hit


def extract(w, name, bases):
    if name == "B73":
        offsets = (w.start-K, w.start+425-K, w.start+575, w.start+1000)
        words = tuple(bases[i:i+K] for i in offsets)
        for a, b, *_ in w.regions.values():
            if any(unique(bases, word, a, b) != pos for word, pos in zip(words, offsets)):
                return "anchor"
        w.hits = words
    else:
        _, _, a, b, _ = w.regions[name]
        offsets = tuple(unique(bases, word, a, b) for word in w.hits)
        if None in offsets:
            return "anchor"
    a, b, c, d = offsets
    if not (a+K <= b and b+K < c and c+K <= d):
        return "anchor"
    if set(bases[a+K:d]) - set(b"ACGT"):
        return "interior"
    for size, span in [(1000, (a+K, d)), (150, (b+K, c))]:
        w.spans[name, size] = span
        w.sequences[name, size] = bases[slice(*span)].decode("ascii")
    return ""


def candidates(files, records):
    old = previous()
    groups = grid(files["grid"])
    for key in list(groups):
        if key[0] not in CHROMS or key[1] != 1000:
            del groups[key]
    sizes = regions(files["Dryad"], groups, records)
    for (chrom, _), group in groups.items():
        require(len(group) == PREFIX, chrom)
        for w in group:
            if any(a < w.start+1000+K and w.start-K < b for a, b in old[chrom]):
                w.reason = "old_panel"
            elif (w.hits["B73_left"] != f"chr{chrom}:{w.start-K}:+"
                  or w.hits["B73_right"] != f"chr{chrom}:{w.start+1000}:+"):
                w.reason = "b73"
            elif len(w.regions) != 2:
                w.reason = "region"
    for name in NAMES:
        for contig, bases in fasta(files[name]):
            if contig not in {f"chr{c}" for c in CHROMS}:
                continue
            chrom = int(contig[3:])
            require(sizes.pop((name, chrom)) == len(bases), (name, chrom))
            for w in groups[chrom, 1000]:
                if not w.reason:
                    w.reason = extract(w, name, bases)
    require(not sizes, "missing assembly contig")
    annotate(files["EDTA"], groups)
    return groups


def overlap(x, y):
    for name in NAMES:
        a, b = x.spans[name, 1000]
        c, d = y.spans[name, 1000]
        if a-K < d+K and c-K < b+K:
            return True
    return False


def matched(x, y):
    for size in LENGTHS:
        for f in FOUNDERS:
            seqs = [w.sequences[n, size] for w in (x, y) for n in ("B73", f)]
            if max(map(len, seqs))-min(map(len, seqs)) > size//20:
                return False
            if max(map(gc, seqs))-min(map(gc, seqs)) > Fraction(1, 20):
                return False
    return True


def select(group):
    pairs, waiting, counts = [], [], Counter()
    for y in group:
        if len(pairs) == QUOTA:
            counts["unvisited"] += 1
        elif y.reason:
            counts[y.reason] += 1
        elif any(overlap(y, w) for w, _ in pairs):
            counts["overlap"] += 1
        else:
            x = next((w for w in waiting if not overlap(w, y) and matched(w, y)), None)
            if x is None:
                waiting.append(y)
                continue
            pairs.extend([(x, y), (y, x)])
            waiting.remove(x)
            keep = [w for w in waiting if not overlap(x, w) and not overlap(y, w)]
            counts["overlap"] += len(waiting) - len(keep)
            waiting = keep
    counts["unmatched"], counts["selected"] = len(waiting), len(pairs)
    require(sum(counts.values()) == PREFIX, "exclusions")
    return pairs, counts


def window(w, d, size):
    a, b = w.spans["B73", size]
    annotations = {}
    for lo, hi, kind in w.annotations:
        if 5 * (min(b, hi)-max(a, lo)) >= 4*size:
            annotations.setdefault("repeat_rich", [lo, hi, kind])
        if ((kind.endswith("transposon") or kind in ("helitron", "LINE_element"))
                and (a < lo < b or a < hi < b)):
            annotations.setdefault("te_boundary", [lo, hi, kind])
    seqs = {}
    for name in NAMES:
        seq = w.sequences[name, size]
        seqs[name] = dict(span=w.spans[name, size], bases=seq, strand="+",
                          sha256=hashlib.sha256(seq.encode()).hexdigest())
    return dict(split=split(w.chrom), chrom=w.chrom, locus=w.key, decoy=d.key, length=size,
                sequences=seqs, regions=w.regions, anchors=[s.decode() for s in w.hits],
                annotations=annotations)


def prepare(cache, extra, archive, out):
    check(OLD)
    files, records = sources(cache, extra, archive)
    groups = candidates(files, records)
    exclusions, windows = [], []
    for chrom in CHROMS:
        pairs, counts = select(groups[chrom, 1000])
        exclusions.extend((split(chrom), chrom, r, counts[r]) for r in REASONS)
        for w, d in sorted(pairs, key=lambda pair: pair[0].start):
            windows.extend(window(w, d, size) for size in LENGTHS)
    out.mkdir(parents=True, exist_ok=False)
    (out / "protocol.md").write_bytes((FOLDER / "protocol.md").read_bytes())
    (out / "manifest.jsonl").write_text("".join(json.dumps(w, sort_keys=True, separators=(",", ":"))
                                                 + "\n" for w in windows))
    write_tsv(out / "exclusions.tsv", ["split", "chr", "reason", "count"], exclusions)
    write_tsv(out / "sources.tsv", ["id", "url", "sha256", "member"], sorted(records))
    sums = "".join(f"{digest(p)}  {p.name}\n" for p in sorted(out.iterdir()))
    (out / "SHA256SUMS").write_text(sums)
    print(f"Prepared {len(windows)//2} matched loci, no scores")


if __name__ == "__main__":
    prepare(*map(Path, sys.argv[1:]))
