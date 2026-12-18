"""Offline Epic 6 P1 checks; no native build, assembly or raw run needed."""
from collections import Counter
import csv
import json
import unittest
import xml.etree.ElementTree as ET

import wk_long_dots as dots
import wk_long_loci as loci
import wk_long_workers as workers


DOC = loci.panel.DOC.parent / "epic-6"


class Diagnostics(unittest.TestCase):
    def test_edge_and_terminal_deletions(self):
        q, c = b"A"*1500, b"A"*1000 + b"CC" + b"A"*500 + b"G"
        cigar = "1000=2D500=1D"
        loci.check_cigar(cigar, q, c, 5, 4)
        mask = bytes(len(q))
        w = loci.windows_for(q, 8, 107, mask)
        s, pts = loci.decompose(cigar, q, c, w, mask)
        self.assertEqual([x["D"] for x in w], [0, 3])
        self.assertEqual((w[1]["q0"], w[1]["q1"]), (1107, 1607))
        self.assertEqual(pts[-1], (1500, 1503))
        loci.identities(dict(s, q=len(q), c=len(c), cost=5, excess=2))
        with self.assertRaises(ValueError):
            loci.check_cigar(cigar[:-1], q, c, 5, 4)

    def test_gap_bins_and_ambiguity(self):
        for n in (49, 50, 500, 5000):
            q, c = b"A"*(n+4), b"AAAA"
            mask = bytes([1])*len(q)
            w = loci.windows_for(q, 0, 0, mask)
            stats, _ = loci.decompose(f"2={n}I2=", q, c, w, mask)
            self.assertEqual([stats[f"ge{k}"] for k in loci.BINS], [int(n >= k) for k in loci.BINS])
            self.assertEqual((stats["shiftable"], stats["slide_left"], stats["slide_right"]), (1, 1, 1))
            self.assertEqual(stats["edta_I"], n)

    def test_repeated_hits_and_chain(self):
        # A^21 encodes to zero, so every start passes the content selector.
        s, _, (_, repeated, anchors) = dots.seeds(b"A"*90, b"A"*90, [Counter()])
        self.assertEqual(len(repeated), dots.LIMIT)
        self.assertEqual(s["discarded"], 70*70-dots.LIMIT)
        self.assertFalse(anchors)
        self.assertEqual(s["uncovered_q"], 90)
        self.assertEqual(dots.chain([(0, 60), (1, 0), (2, 1), (22, 21)]), [(1, 0), (22, 21)])
        self.assertEqual(loci.forced_gaps([(0, 21)], 42, 42), (42, 2))
        with self.assertRaises(ValueError):
            loci.forced_gaps([(0, 0), (20, 21)], 100, 100)

    def test_plot_axis_order_and_scale(self):
        row = dict(id=1, founder="test", q=10000, c=5000, discarded=0)
        svg = dots.plot(row, dict(bp=5000, q=0, c=0, op="I"), [(0, 0), (5000, 0), (10000, 5000)],
                        ([(6000, 1000)], [], [(6000, 1000)]))
        root = ET.fromstring(svg)
        self.assertEqual(root.find(".//{*}polyline").get("points"), "0,420 0,210 210,0")
        self.assertEqual(len(root.findall(".//{*}clipPath")), 2)
        self.assertIn("M42 168h.01", svg)


class Evidence(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rows = loci.compact()
        cls.strict = cls.rows[:16]

    def test_exports(self):
        out = DOC / "P1-loci-01"
        loci.replay(out, self.rows)
        for i in loci.FOCUS:
            ET.parse(out / f"locus-{i}.svg")
        with (out / "windows.tsv").open() as f:
            windows = list(csv.DictReader(f, delimiter="\t"))
        self.assertEqual(len(windows), 2744)
        for w in windows:
            self.assertEqual(int(w["q1"])-int(w["q0"]), sum(int(w[k]) for k in ("exact", "I", "X")))
        with (DOC / "P1-chains.tsv").open() as f:
            chains = list(csv.DictReader(f, delimiter="\t"))
        self.assertEqual([int(r["id"]) for r in chains], list(range(16)))
        for r, old in zip(chains, self.strict):
            self.assertEqual(int(r["optimum"]), old["cost"])
            self.assertEqual(int(r["min_gap_bp"])+int(r["min_runs"]), int(r["forced_floor"]))
            self.assertEqual(int(r["ruled_out"]), int(r["forced_floor"]) > old["cost"])
        self.assertEqual([int(r["id"]) for r in chains if int(r["ruled_out"])], [6, 9, 11])

    def test_trials_and_corruption(self):
        path = DOC / "P1-workers-01.jsonl"
        workers.replay(path, self.strict)
        for key, value in [("unit", "ms"), ("input_sha256", "0"*64), ("results", [])]:
            _, *runs, _ = map(json.loads, path.read_bytes().splitlines())
            runs[0]["rows"][0][key] = value
            with self.assertRaises(ValueError):
                workers.audit(runs, self.strict, workers.STRICT)
        _, *runs, _ = map(json.loads, path.read_bytes().splitlines())
        with self.assertRaises(ValueError):
            workers.audit(runs[:-1], self.strict, workers.STRICT)
        runs[-2]["rows"][0]["tasks"][0]["outcome"] = "exhausted"
        with self.assertRaises(ValueError):
            workers.audit(runs, self.strict, workers.STRICT)


if __name__ == "__main__":
    unittest.main()
