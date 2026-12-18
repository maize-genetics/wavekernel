"""Forward sequence evidence for P1. No CIGAR or score enters the chain."""
from bisect import bisect_left
from collections import defaultdict
from time import perf_counter_ns

from wk_long import check


K = 21
LIMIT = 4096
MASK = (1 << 64) - 1


def index(seq):
    # Same 42-bit key and wrapping 1/32 selector as prescreen/{words,sparse::selected}.
    positions = defaultdict(list)
    key = 0
    for end, base in enumerate(seq, 1):
        key = ((key << 2) | ((base >> 1) & 3)) & ((1 << (2*K)) - 1)
        if end >= K and (key * 0x9e3779b97f4a7c15 & MASK) <= MASK // 32:
            positions[key].append(end-K)
    return positions


def chain(hits):
    """Strict LIS by candidate start, then retain only disjoint anchors."""
    tails, last, prev = [], [], []
    for i, (q, c) in enumerate(hits):  # unique keys, increasing query starts
        j = bisect_left(tails, c)
        prev.append(last[j-1] if j else -1)
        if j == len(tails):
            tails.append(c)
            last.append(i)
        else:
            tails[j], last[j] = c, i
    path = []
    i = last[-1] if last else -1
    while i >= 0:
        path.append(hits[i])
        i = prev[i]
    keep = []
    for q, c in reversed(path):
        if not keep or (q >= keep[-1][0]+K and c >= keep[-1][1]+K):
            keep.append((q, c))
    return keep


def seeds(query, candidate, windows):
    start = perf_counter_ns()
    a, b = index(query), index(candidate)
    indexed = perf_counter_ns()
    unique, repeated = [], []
    total = 0
    for key, qs in a.items():
        cs = b.get(key, ())
        total += len(qs)*len(cs)
        for q in qs:
            w = windows[q//1000]
            w["seeds"] += 1
            w["shared"] += bool(cs)
            w["multi"] += len(qs) > 1 or len(cs) > 1
            w["hits"] += len(cs)
            layer = unique if len(qs) == len(cs) == 1 else repeated
            for c in cs[:LIMIT-len(layer)]:
                check(query[q:q+K] == candidate[c:c+K], "false forward hit")
                layer.append((q, c))
    matched = perf_counter_ns()
    anchors = chain(sorted(unique))
    end = perf_counter_ns()
    gaps = [(q-u, c-v) for (u, v), (q, c) in
            zip([(-K, -K)] + anchors, anchors + [(len(query), len(candidate))])]
    stats = dict(q_seeds=sum(map(len, a.values())), c_seeds=sum(map(len, b.values())),
                 unique=len(unique), repeated=len(repeated), discarded=total-len(unique)-len(repeated),
                 anchors=len(anchors), anchor_bp=K*len(anchors),
                 uncovered_q=max(q for q, c in gaps)-K, uncovered_c=max(c for q, c in gaps)-K,
                 max_jump=max(abs(q-c) for q, c in gaps))
    times = dict(index_ns=indexed-start, match_ns=matched-indexed, chain_ns=end-matched)
    return stats, times, (unique, repeated, anchors)


def plot(row, gap, points, layers):
    """Two square views. All geometry is in local (candidate, query) bp before projection."""
    unique, repeated, anchors = layers
    n = gap["bp"]
    zoom = n + 4000
    qmid = gap["q"] + (n//2 if gap["op"] == "I" else 0)
    cmid = gap["c"] + (n//2 if gap["op"] == "D" else 0)
    side = 420
    svg = [
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1080 600" width="1080" height="600">',
        '<rect width="100%" height="100%" fill="white"/>',
        '<style>text{font:13px sans-serif;fill:#24354a} .title{font:bold 18px sans-serif}</style>',
        f'<text x="28" y="29" class="title">P6 · {row["id"]} / {row["founder"]} · '
        f'forward 21-mers and global path</text>',
        f'<text x="1054" y="29" text-anchor="end">1/32 sample · {row["discarded"]} hits capped</text>',
    ]
    colors = ["#355ca8", "#b881a2", "#cd4e17", "#00856c"]
    for i, label in enumerate((f"Unique hits ({len(unique)})", f"Repeated hits ({len(repeated)})",
                               "Checked path", f"Disjoint chain ({len(anchors)})")):
        x = 44 + 255*i
        dash = ' stroke-dasharray="5 3"' if i == 3 else ""
        svg.append(f'<path d="M{x} 56h22" stroke="{colors[i]}" stroke-width="4"{dash}/>'
                   f'<text x="{x+29}" y="61">{label}</text>')

    views = [(0, 0, max(row["q"], row["c"]), "Full intervals"),
             (max(0, min(cmid-zoom//2, row["c"]-zoom)), max(0, min(qmid-zoom//2, row["q"]-zoom)),
              zoom, f'Largest path step · {n:,}{gap["op"]}')]
    for i, (x0, y0, span, title) in enumerate(views):
        x, y = 91 + i*532, 108

        def project(q, c):
            return round((c-x0)*side/span), side-round((q-y0)*side/span)

        def line(coords, color, extra=""):
            pixels = []
            for q, c in coords:
                point = project(q, c)
                if not pixels or point != pixels[-1]:
                    pixels.append(point)
            path = " ".join(f"{a},{b}" for a, b in pixels)
            svg.append(f'<polyline points="{path}" fill="none" stroke="{color}" {extra}/>')

        svg.append(f'<g transform="translate({x},{y})"><text x="210" y="-16" text-anchor="middle">'
                   f'{title}</text><clipPath id="v{i}"><rect width="{side}" height="{side}"/></clipPath>')
        for j in range(5):
            t = j*side//4
            offset = round(j*span/4)
            svg.append(f'<path stroke="#dce3eb" d="M{t} 0v{side}M0 {side-t}h{side}"/>'
                       f'<text x="{t}" y="442" text-anchor="middle">{x0+offset:,}</text>'
                       f'<text x="-8" y="{side-t+4}" text-anchor="end">{y0+offset:,}</text>')
        svg.append('<text x="210" y="469" text-anchor="middle">Founder reference (bp)</text>'
                   '<text transform="translate(-68 210) rotate(-90)" text-anchor="middle">B73 query (bp)</text>'
                   f'<g clip-path="url(#v{i})">')
        for hits, color, alpha in [(repeated, colors[1], .45), (unique, colors[0], .85)]:
            dots = sorted({project(q+K/2, c+K/2) for q, c in hits})
            d = "".join(f"M{a} {b}h.01" for a, b in dots if 0 <= a <= side and 0 <= b <= side)
            svg.append(f'<path d="{d}" stroke="{color}" opacity="{alpha}" stroke-width="4" '
                       'stroke-linecap="round"/>')
        line(points, colors[2], 'stroke-width="1.6"')
        line(((q+K/2, c+K/2) for q, c in anchors), colors[3], 'stroke-dasharray="5 4" stroke-width="1.6"')
        svg.append('</g></g>')
    return "\n".join(svg + ["</svg>", ""])
