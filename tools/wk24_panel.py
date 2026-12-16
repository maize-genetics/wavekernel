"""Generate maize-v3 from the pinned WK03 and WK16 caches, without scoring."""

import argparse
import hashlib
import json
from collections import Counter, defaultdict
from fractions import Fraction
from pathlib import Path
from tempfile import TemporaryDirectory

import check_maize
import check_wk16
import maize_panel as v1
import wk16_panel as v2
from maize_panel import K, digest, gc, require, write_tsv


FOLDER = v2.FOLDER.parent / "maize-v3"
SPLITS = {"development": range(1, 5), "evaluation": range(5, 7), "confirmation": range(7, 9)}
FOUNDERS = v2.FOUNDERS + v1.FOUNDERS
NAMES = ("B73", *FOUNDERS)
REASONS = (*v2.REASONS[:5], "additional_region", "prior_overlap", *v2.REASONS[5:])


def prior_spans():
    """Include both reciprocal partners, both roles and all exterior anchors."""
    require(digest(v2.OLD / "SHA256SUMS") ==
            "bff206e42df5f5eebffb9ffb0f1fa487ac3fd23467d69f8a2c4fc70da3cee9e8",
            "not the original WK03 source and panel lock")
    check_maize.check(v2.OLD)
    seen = defaultdict(set)
    for filename in ("manifest.tsv", "challenges.tsv"):
        for row in check_maize.rows(v2.OLD / filename):
            for name, key in (("B73", "b73"), (row["founder"], "founder")):
                seen[name, int(row["chr"])].add((int(row[key + "_start"]) - K,
                                                int(row[key + "_end"]) + K))
    for row in check_wk16.check():
        for name, sequence in row["sequences"].items():
            a, b = sequence["span"]
            seen[name, row["chrom"]].add((a-K, b+K))
    return seen


def disjoint(seen, name, chrom, a, b):
    return all(b+K <= lo or hi <= a-K for lo, hi in seen[name, chrom])


def extract(cache, extra, archive, seen):
    files, records = v2.sources(cache, extra, archive)
    additional, sources = v1.sources(cache, archive)
    groups = v2.candidates(files, records)
    # WK03's block parser stores only the founder endpoints; membership on
    # B73 is checked during nomination. Don't admit its insertion challenges.
    grid = v1.grid(files["grid"])
    sizes = v1.nominate(archive, grid, sources)
    records.extend((name, url, sha, member) for name, _, url, sha, member, _ in sources
                   if name.split(":")[0] in v1.FOUNDERS)
    for c in v2.CHROMS:
        for w, old in zip(groups[c, 1000], grid[c, 1000]):
            require(w.key == old.key, "grid order")
            if w.reason:
                continue
            if old.insertions or len(old.regions) != len(v1.FOUNDERS):
                w.reason = "additional_region"
                continue
            for name, (lo, hi, block) in old.regions.items():
                # Adapter for WK16's four-anchor search in the founder block.
                w.regions[name] = (None, None, lo, hi, block)
    for name in v1.FOUNDERS:
        for contig, bases in v1.fasta(additional[name]):
            if contig not in {f"chr{c}" for c in v2.CHROMS}:
                continue
            c = int(contig[3:])
            require(sizes.pop((name, c)) == len(bases), (name, c))
            for w in groups[c, 1000]:
                if not w.reason:
                    w.reason = v2.extract(w, name, bases)
        require(all((name, c) not in sizes for c in v2.CHROMS), name)
    for c in v2.CHROMS:
        for w in groups[c, 1000]:
            if not w.reason and not all(disjoint(seen, n, c, *w.spans[n, 1000]) for n in NAMES):
                w.reason = "prior_overlap"
    return groups, sorted(records)


def matched(strings, size):
    return (max(map(len, strings)) - min(map(len, strings)) <= size // 20
            and max(map(gc, strings)) - min(map(gc, strings)) <= Fraction(1, 20))


def compatible(x, y):
    return all(matched([w.sequences[n, size] for w in (x, y) for n in ("B73", f)], size)
               for size in v2.LENGTHS for f in FOUNDERS)


def overlaps(x, y):
    for n in NAMES:
        a, b = x.spans[n, 1000]
        lo, hi = y.spans[n, 1000]
        if a-K < hi+K and lo-K < b+K:
            return True
    return False


def select(group):
    waiting, selected, counts = [], [], Counter()
    for y in group:
        if len(selected) == v2.QUOTA:
            counts["unvisited"] += 1
        elif y.reason:
            counts[y.reason] += 1
        elif any(overlaps(y, w) for w, _ in selected):
            counts["overlap"] += 1
        else:
            x = next((w for w in waiting if not overlaps(w, y) and compatible(w, y)), None)
            if x is None:
                waiting.append(y)
                continue
            selected.extend([(x, y), (y, x)])
            waiting.remove(x)
            keep = [w for w in waiting if not overlaps(x, w) and not overlaps(y, w)]
            counts["overlap"] += len(waiting) - len(keep)
            waiting = keep
    counts.update(unmatched=len(waiting), selected=len(selected))
    require(sum(counts.values()) == v2.PREFIX, "exclusion accounting")
    return selected, counts


def sha(text):
    return hashlib.sha256(text.encode("ascii")).hexdigest()


def candidates(query, partner, ordinal):
    def key(cid):
        return sha(f"wk24:{query}:{cid}")

    negatives = sorted((f"{f}@{partner}" for f in FOUNDERS), key=key)
    ids = [f"{f}@{query}" for f in FOUNDERS] + negatives[:(0, 1, 2, 4)[ordinal % 4]]
    return [{"id": cid, "role": "same_locus" if cid.endswith("@" + query) else "matched_negative"}
            for cid in sorted(ids, key=key)]


def group_row(split, w, partner, ordinal):
    windows = []
    for size in v2.LENGTHS:
        sequences = {}
        for name in NAMES:
            bases = w.sequences[name, size]
            sequences[name] = dict(span=w.spans[name, size], length=len(bases),
                                   bases=bases, sha256=sha(bases))
        annotations = v2.window(w, partner, size)["annotations"]
        windows.append(dict(bp=size, sequences=sequences, annotations=annotations))
    return dict(version=3, mixture="constructed", split=split, chrom=w.chrom, query=w.key,
                partner=partner.key, candidates=candidates(w.key, partner.key, ordinal),
                anchors=[word.decode() for word in w.hits],
                blocks={name: w.regions[name][2:] for name in FOUNDERS}, windows=windows)


def summary(groups):
    stats = {}
    for split, rows in groups.items():
        index = {r["query"]: r for r in rows}
        stats[split] = dict(loci=len(rows), reciprocal_pairs=len(rows)//2,
                            fanout=Counter(len(r["candidates"]) for r in rows),
                            roles=Counter(c["role"] for r in rows for c in r["candidates"]))
        for i, size in enumerate(v2.LENGTHS):
            labels = [row["windows"][i]["annotations"] for row in rows]
            lengths = Counter()
            for row in rows:
                for candidate in row["candidates"]:
                    name, locus = candidate["id"].split("@")
                    lengths[index[locus]["windows"][i]["sequences"][name]["length"]] += 1
            stats[split][str(size)] = dict(
                repeat_rich=sum("repeat_rich" in a for a in labels),
                te_boundary=sum("te_boundary" in a for a in labels),
                both=sum(len(a) == 2 for a in labels), neither=labels.count({}),
                candidate_lengths=lengths)
    return stats


def prepare(cache, extra, archive, out):
    require(not out.exists(), "use a new output directory")
    groups, records = extract(cache, extra, archive, prior_spans())
    panel, exclusions = {}, []
    for split, chroms in SPLITS.items():
        panel[split] = []
        for c in chroms:
            selected, counts = select(groups[c, 1000])
            exclusions.extend((split, c, key, counts[key]) for key in REASONS)
            panel[split].extend(group_row(split, w, d, i) for i, (w, d) in enumerate(selected))
    out.mkdir(parents=True)
    for split, rows in panel.items():
        (out / f"{split}.jsonl").write_text("".join(
            json.dumps(row, sort_keys=True, separators=(",", ":")) + "\n" for row in rows))
    (out / "summary.json").write_text(json.dumps(summary(panel), sort_keys=True, indent=2) + "\n")
    write_tsv(out / "sources.tsv", ["id", "url", "sha256", "member"], records)
    write_tsv(out / "exclusions.tsv", ["split", "chr", "reason", "count"], exclusions)
    (out / "SHA256SUMS").write_text("".join(f"{digest(p)}  {p.name}\n" for p in sorted(out.iterdir())))
    print("Prepared without scoring:", {k: len(v) for k, v in panel.items()})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("cache", "extra", "archive"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("out", nargs="?", type=Path,
                        help="new panel directory; omit for a temporary replay against the freeze")
    args = parser.parse_args()
    if args.out:
        prepare(**vars(args))
    else:
        with TemporaryDirectory(prefix="wk24-") as tmp:
            out = Path(tmp) / "panel"
            prepare(args.cache, args.extra, args.archive, out)
            for path in out.iterdir():
                require(path.read_bytes() == (FOLDER / "panel" / path.name).read_bytes(), path.name)
            print("Byte-identical replay, including SHA256SUMS")
