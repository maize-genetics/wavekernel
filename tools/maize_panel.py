"""Build the WK02 primary panel from verified sources, without a scorer."""

import argparse
import csv
import gzip
import hashlib
import tarfile
from bisect import bisect_left, bisect_right
from collections import Counter, defaultdict
from dataclasses import dataclass, field
from decimal import Decimal
from fractions import Fraction
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SEED = "wavekernel-maize-v1"
K = 31
FOUNDERS = ("CML247", "Oh43")
NAMES = ("B73", *FOUNDERS)
ARCHIVE = "summarised_AnchorWave_Regions.tar.gz"
DRYAD_URL = "https://datadryad.org/api/v2/files/2722505/download"
EDTA = "B73.PLATINUM.pseudomolecules-v1.fasta.mod.EDTA.TEanno.gff3.gz"
FLANK_SHA256 = "61a7b7942ea9d414bc30a6db388dd67791b32101d73d2201a43ebc126a03ef8e"
REASONS = ("region", "ambiguous_b73", "flank", "orientation", "interior",
           "overlap", "unmatched", "unvisited")
HEADER = ("seed split locus_id decoy_id length_bp chr b73_source b73_contig "
          "b73_start b73_end query query_sha256 founder founder_source "
          "founder_contig founder_start founder_end strand candidate "
          "candidate_sha256 region_id").split()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for part in iter(lambda: f.read(1024 * 1024), b""):
            h.update(part)
    return h.hexdigest()


def write_tsv(path, header, rows):
    with path.open("w", newline="", encoding="utf-8") as f:
        writer = csv.writer(f, delimiter="\t", lineterminator="\n", quoting=csv.QUOTE_NONE)
        writer.writerow(header)
        writer.writerows(rows)


def sources(cache, archive):
    files, rows = {}, []
    for line in (ROOT / "tools/maize.sha256").read_text().splitlines():
        sha, filename = line.split()
        path = archive if filename == ARCHIVE else cache / filename
        require(digest(path) == sha, f"checksum mismatch: {path}")
        if filename == ARCHIVE:
            name, build = "AW", "Dryad-265581"
            url = DRYAD_URL
        else:
            name = "EDTA" if filename == EDTA else filename.split("-")[1]
            build = "Zm-B73-REFERENCE-NAM-5.0" if name == "EDTA" else filename[:-6]
            url = f"https://download.maizegdb.org/{build}/{filename}"
        files[name] = path
        rows.append((name, build, url, sha, ".", "1-based-closed" if name == "EDTA" else "."))
    return files, rows


@dataclass
class Window:
    chrom: int
    start: int
    length: int
    hits: dict
    regions: dict = field(default_factory=dict)
    insertions: dict = field(default_factory=dict)
    annotations: list = field(default_factory=list)
    sequences: dict = field(default_factory=dict)
    spans: dict = field(default_factory=dict)
    reason: str = ""

    @property
    def key(self):
        return f"B73v5:{self.chrom}:{self.start}:{self.length}"

    @property
    def split(self):
        return "development" if self.chrom < 9 else "holdout"

    def validate_hits(self):
        if len(self.regions) != 2:
            return "region"
        if self.hits["B73_left"] == "ambiguous_b73":
            return "ambiguous_b73"
        for name in NAMES:
            hits = [self.hits[f"{name}_{side}"].split(":") for side in ("left", "right")]
            if any(len(h) != 3 or h[0] != f"chr{self.chrom}" for h in hits):
                return "flank"
            a, b = (int(h[1]) for h in hits)
            if name == "B73":
                require((a, b) == (self.start - K, self.start + self.length), self.key)
            else:
                lo, hi, _ = self.regions[name]
                if min(a, b) < lo or max(a, b) + K > hi:
                    return "flank"
            self.spans[name] = (a + K, b)
        # Both coordinate axes in these summaries advance in the same direction.
        if any(self.hits[f"{n}_{side}"].split(":")[2] != "+"
               for n in NAMES for side in ("left", "right")):
            return "orientation"
        if any(a > b for a, b in self.spans.values()):
            return "orientation"
        if any(a == b for a, b in self.spans.values()):
            return "interior"
        return ""


def grid(path):
    require(digest(path) == FLANK_SHA256, "regenerate the verified 2048-start flank cache")
    groups = defaultdict(list)
    with path.open() as f:
        for row in csv.DictReader(f, delimiter="\t"):
            _, chrom, start, length = row["locus_id"].split(":")
            w = Window(int(chrom), int(start), int(length), row)
            group = groups[w.chrom, w.length]
            require(w.key == row["locus_id"] and int(row["rank"]) == len(group) + 1, w.key)
            group.append(w)
    require(len(groups) == 20, "missing stratum")
    return groups


def position(token):
    # Some entries are printed in scientific notation. Never round coordinates.
    value = Decimal(token)
    require(value == int(value), token)
    return int(value)


def nominate(archive, groups, records):
    sizes = {}
    members = {
        f"./summarised_AnchorWave_Regions/B73_{n}_regions/chr{c}_B73_{n}_summarised_regions.tsv": (n, c)
        for n in FOUNDERS for c in range(1, 11)
    }
    with tarfile.open(archive, "r|gz") as tar:
        for member in tar:
            if member.name not in members:
                continue
            name, chrom = members.pop(member.name)
            data = tar.extractfile(member).read()
            source = f"{name}:chr{chrom}"
            records.append((source, "Dryad-265581", DRYAD_URL, hashlib.sha256(data).hexdigest(),
                            member.name, "1-based-closed"))
            lines = data.decode("ascii").splitlines()
            require(lines[0].split() == (f"B73_Chr B73_StartPos B73_EndPos {name}_Chr "
                    f"{name}_StartPos {name}_EndPos Reformat_Type AW_Block").split(), source)
            ends, blocks = [], []
            x = y = 0
            for line in lines[1:]:
                c, a, b, d, e, f, kind, block = line.split()
                a, b, e, f = map(position, (a, b, e, f))
                require(c == d == str(chrom) and x + 1 == a <= b and y + 1 == e <= f, block)
                x, y = b, f
                ends.append(b)
                blocks.append((e - 1, f, f"{source}:{block}", kind))
            require(sizes.setdefault(("B73", chrom), x) == x, source)
            sizes[name, chrom] = y
            for length in (150, 1000):
                for w in groups[chrom, length]:
                    i = bisect_right(ends, w.start - K)
                    if ends[i] >= w.start + length + K and blocks[i][3] == "alignable_region":
                        w.regions[name] = blocks[i][:3]
                    # A structural insertion must never qualify for the primary
                    # panel. Retain two adjacent alignable blocks solely for the
                    # separate, annotation-backed TE challenge below.
                    elif (i + 2 < len(blocks)
                          and [b[3] for b in blocks[i:i+3]] ==
                          ["alignable_region", "structural_insertion_inB73", "alignable_region"]
                          and w.start <= ends[i] < ends[i+1] <= w.start + length
                          and ends[i+2] >= w.start + length + K
                          and blocks[i+1][1] - blocks[i+1][0] == 1):
                        w.insertions[name] = (ends[i], ends[i+1])
                        w.regions[name] = (blocks[i][0], blocks[i+2][1], blocks[i+1][2])
    require(not members, "missing region members")
    return sizes


def fasta(path):
    # Split in chunks, not tens of millions of individual FASTA lines.
    with gzip.open(path, "rb") as f:
        tail = bytearray()
        for chunk in iter(lambda: f.read(4 << 20), b""):
            parts = chunk.split(b">")
            tail.extend(parts[0])
            for part in parts[1:]:
                if tail:
                    yield record(tail)
                tail = bytearray(part)
        yield record(tail)


def record(raw):
    i = raw.index(b"\n")
    return raw[:i].split()[0].decode(), raw[i+1:].translate(None, b"\r\n").upper()


def extract(files, groups, sizes):
    needed = defaultdict(list)
    anchors = {}
    for group in groups.values():
        for w in group:
            w.reason = w.validate_hits()
            if not w.reason:
                needed[w.chrom].append(w)
    for name in NAMES:
        for contig, bases in fasta(files[name]):
            if not contig.startswith("chr"):
                continue
            chrom = int(contig[3:])
            require(len(bases) == sizes[name, chrom], f"wrong length: {name} {contig}")
            for w in needed[chrom]:
                a, b = w.spans[name]
                flanks = (bases[a-K:a], bases[b:b+K])
                require(anchors.setdefault(w.key, flanks) == flanks, f"anchor mismatch: {w.key}")
                seq = bases[a:b].decode()
                if set(seq) - set("ACGT"):
                    w.reason = "interior"
                w.sequences[name] = seq
    for windows in needed.values():
        for w in windows:
            require(set(w.sequences) == set(NAMES), f"missing sequence: {w.key}")


def overlap(x, y):
    if x.chrom != y.chrom:
        return False
    for n in NAMES:
        a, b = x.spans[n]
        c, d = y.spans[n]
        if a - K < d + K and c - K < b + K:
            return True
    return False


def gc(seq):
    return Fraction(seq.count("G") + seq.count("C"), len(seq))


def matched(x, y):
    for founder in FOUNDERS:
        seqs = [w.sequences[n] for w in (x, y) for n in ("B73", founder)]
        lens = list(map(len, seqs))
        if max(lens) - min(lens) > x.length // 20:
            return False
        fractions = [gc(s) for s in seqs]
        if max(fractions) - min(fractions) > Fraction(1, 20):
            return False
    return True


def select(groups, sizes):
    committed, pairs, exclusions = [], [], []
    for (chrom, length), group in sorted(groups.items()):
        waiting, counts = [], Counter()
        total = (sizes["B73", chrom] - K - length) // 100
        quota = 10
        for rank, y in enumerate(group, 1):
            if y.insertions or y.reason:
                counts["region" if y.insertions else y.reason] += 1
                continue
            if any(overlap(y, z) for z in committed):
                counts["overlap"] += 1
                continue
            x = next((w for w in waiting if not overlap(w, y) and matched(w, y)), None)
            if x is None:
                waiting.append(y)
                continue
            pairs.extend([(x, y), (y, x)])
            committed.extend([x, y])
            waiting.remove(x)
            keep = [w for w in waiting if not overlap(x, w) and not overlap(y, w)]
            counts["overlap"] += len(waiting) - len(keep)
            waiting = keep
            quota -= 2
            if not quota:
                break
        require(not quota, f"extend grid prefix for chr{chrom} length {length}; do not resample")
        counts["unmatched"] = len(waiting)
        counts["unvisited"] = total - rank
        require(sum(counts.values()) + 10 == total, "exclusion counts do not reconcile")
        exclusions.extend((group[0].split, chrom, length, r, counts[r]) for r in REASONS)
    return pairs, exclusions


def manifest(pairs, founders=FOUNDERS):
    for w, decoy in sorted(pairs, key=lambda p: (p[0].chrom, p[0].length, p[0].start)):
        q = w.sequences["B73"]
        for name in founders:
            seq = w.sequences[name]
            yield [SEED, w.split, w.key, decoy.key, w.length, w.chrom, "B73",
                   f"chr{w.chrom}", *w.spans["B73"], q, hashlib.sha256(q.encode()).hexdigest(),
                   name, name, f"chr{w.chrom}", *w.spans[name], "+", seq,
                   hashlib.sha256(seq.encode()).hexdigest(), w.regions[name][2]]


def annotate(path, groups):
    # Intersect the ranked windows with B73 EDTA features without loading
    # the full annotation into memory. GFF3 is 1-based inclusive.
    targets = {}
    for chrom in range(1, 11):
        windows = sorted((w for size in (150, 1000) for w in groups[chrom, size]
                          if not w.reason), key=lambda w: w.start)
        targets[f"B73_chr{chrom}"] = ([w.start for w in windows], windows)
    with gzip.open(path, "rt") as f:
        for line in f:
            if line.startswith("#"):
                continue
            contig, _, kind, start, end, *_ = line.split("\t")
            if contig not in targets or kind == "target_site_duplication":
                continue
            starts, windows = targets[contig]
            a, b = int(start) - 1, int(end)
            for w in windows[bisect_right(starts, a - 1000):bisect_left(starts, b)]:
                if a < w.start + w.length:
                    w.annotations.append((a, b, kind))


def challenge_label(w, name):
    for a, b, kind in w.annotations:
        if name in w.insertions:
            lo, hi = w.insertions[name]
            if not (kind.endswith("transposon") or kind in ("helitron", "LINE_element")):
                continue
            # Reciprocal coverage, not just an incidental overlap.
            if 5 * (min(hi, b) - max(lo, a)) >= 4 * max(hi - lo, b - a):
                return "TE_presence_absence", f"{kind}:{a}-{b}", f"{lo}-{hi}"
        elif not w.insertions:
            covered = min(w.start + w.length, b) - max(w.start, a)
            if 5 * covered >= 4 * w.length:
                return "repeat_rich", f"{kind}:{a}-{b}", "."
    return None


def challenges(groups, pairs):
    used = [w for w, _ in pairs]
    for _, windows in sorted(groups.items()):
        available = [w for w in windows if not w.reason and not any(overlap(w, z) for z in used)]
        for category in ("TE_presence_absence", "repeat_rich"):
            for name in FOUNDERS:
                for w in available:
                    label = challenge_label(w, name)
                    if not label or label[0] != category or any(overlap(w, z) for z in used):
                        continue
                    # Match the unrelated candidate to the B73 query. The
                    # natural TE deletion is intentionally not length-matched.
                    decoy = next((d for d in available if not d.insertions
                                  and not overlap(d, w)
                                  and abs(len(d.sequences[name]) - w.length) <= w.length // 20
                                  and not any(overlap(d, z) for z in used)
                                  and abs(gc(d.sequences[name]) - gc(w.sequences["B73"])) <= Fraction(1, 20)), None)
                    if decoy is None:
                        continue
                    used.extend([w, decoy])
                    for role, x, y in [("query", w, decoy), ("decoy", decoy, w)]:
                        row = next(manifest([(x, y)], (name,)))
                        yield [*label, role, *row]
                    break


def freeze(out):
    generator = digest(Path(__file__))
    scanner = digest(ROOT / "examples/maize_flanks.rs")
    (out / "README.md").write_text(f"""# Frozen maize inputs v1

Generated without alignment scores. Do not edit these files by hand.
Chromosomes 9 and 10 are reserved for WK08, including challenge rows.
See the [protocol](../../../docs/maize-controls.md) and
[source and build instructions](../../../docs/handoffs/WK03.md).

FASTA `chrN`, GFF `B73_chrN` and summary `N` refer to the same chromosome.
Manifest coordinates are zero-based half-open, excluding both 31-base anchors.
Use `(decoy_id, founder)` to look up the other candidate in the same file.
Only `role=query` rows define challenge comparisons. Repeat and TE annotations
refer to the query. No verified duplicated-locus annotation was available.

Prepared with Rust 1.96.1 (locked dependencies) and Python 3.9.6.
From the repository root with `cache`, `archive` and a new `out` directory:

```sh
cargo run --locked --release --features maize --example maize_flanks -- "$cache" 2048
python3 tools/maize_panel.py "$cache" "$archive" "$out"
(cd "$out" && shasum -a 256 -c SHA256SUMS)
```

- Generator SHA-256: `{generator}`
- Scanner SHA-256: `{scanner}`
- Ranked flank cache SHA-256: `{FLANK_SHA256}`
""")
    sums = [f"{digest(p)}  {p.name}\n" for p in sorted(out.iterdir())]
    (out / "SHA256SUMS").write_text("".join(sums))


def main(cache, archive, out):
    files, records = sources(cache, archive)
    groups = grid(cache / "flanks-2048.tsv")
    sizes = nominate(archive, groups, records)
    extract(files, groups, sizes)
    pairs, exclusions = select(groups, sizes)
    annotate(files["EDTA"], groups)
    stress = list(challenges(groups, pairs))
    out.mkdir(parents=True, exist_ok=False)
    write_tsv(out / "manifest.tsv", HEADER, manifest(pairs))
    write_tsv(out / "exclusions.tsv", "split chr length_bp reason count".split(), exclusions)
    write_tsv(out / "sources.tsv", "source_id build url sha256 member coordinate_convention".split(), sorted(records))
    write_tsv(out / "challenges.tsv", ["class", "b73_annotation", "b73_insertion", "role", *HEADER], stress)
    freeze(out)
    print(f"Prepared {len(pairs)} primary loci and {len(stress)//2} challenges without scoring")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cache", type=Path)
    parser.add_argument("archive", type=Path)
    parser.add_argument("out", type=Path)
    main(**vars(parser.parse_args()))
