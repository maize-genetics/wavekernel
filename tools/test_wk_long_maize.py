"""Offline P6 fixture, ledger and development evidence tests."""
from collections import Counter, defaultdict
import gzip
from io import BytesIO
import json
from pathlib import Path
import random
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import wk_long_maize as dev
import wk_long_panel as p


class Extraction(unittest.TestCase):
    def setUp(self):
        rng = random.Random(19)
        self.q = bytes(rng.choices(b"ACGT", k=400))
        self.block = (0, 400, 0, 400, p.gaps.ALIGN, "block")
        self.task = ("rank", 100, 300, self.block, self.block)
        self.spans = defaultdict(list)

    def extract(self, candidate):
        return p.extract(self.q, candidate, "B97", 1, self.task, self.spans)

    def test_fixed_anchors_and_real_lengths(self):
        row, reason = self.extract(self.q[:180] + b"GGT" + self.q[180:])
        self.assertIsNone(reason)
        self.assertEqual(p.wk.lengths(row), (200, 203))
        self.assertEqual(row["query"], self.q[100:300].decode())
        self.assertEqual(row["left"], self.q[69:100].decode())
        self.assertEqual(row["right"], self.q[300:331].decode())
        self.assertEqual(self.extract(self.q[:130]+b"N"+self.q[131:])[1], "interior_bases")
        self.assertEqual(self.extract(self.q[:69]+b"A"*31+self.q[100:])[1], "anchor_absent")
        with patch.object(p, "anchor", side_effect=[(160, None), (150, None)]):
            self.assertEqual(self.extract(self.q)[1], "non_collinear")

    def test_local_duplicate_and_reverse_hits(self):
        word = self.q[69:100]
        for other in (word, word.translate(bytes.maketrans(b"ACGT", b"TGCA"))[::-1]):
            self.assertEqual(self.extract(other+self.q[31:])[1], "anchor_ambiguous")

    def test_flanks_and_nested_intervals(self):
        self.spans["B73", 1] = p.wk.union([(2, 69), (3, 4)])
        self.spans["B97", 1] = [(331, 380)]
        self.assertIsNone(self.extract(self.q)[1])
        self.spans["B97", 1] = [(330, 380)]
        self.assertEqual(self.extract(self.q)[1], "prior_founder")
        self.spans["B73", 1] = p.wk.union([(2, 70), (3, 4)])
        self.assertEqual(self.extract(self.q)[1], "prior_b73")

    def test_swapped_reverse_and_overlap(self):
        row, _ = self.extract(self.q[:180]+b"GGT"+self.q[180:])
        a, b = row["query"], row["candidate"]
        rc = lambda seq: seq.translate(str.maketrans("ACGT", "TGCA"))[::-1]
        rows, spool = [], BytesIO()
        for i, (q, c) in enumerate([(a, b), (b, a), (rc(a), rc(b)), (a, "T"*len(b))]):
            rows.append(dict(row, rank=str(i), offset=spool.tell()))
            spool.write(f"{q}\t{c}\n".encode())
        counts = defaultdict(Counter)
        selected, _ = p.select(rows[::-1], self.spans, set(), counts, spool)
        self.assertEqual([r["rank"] for r in selected], ["0"])
        self.assertEqual(counts[p.group(row)], dict(selected_short=1, duplicate=2, overlap=1))

    def test_stream(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "test.fa.gz"
            path.write_bytes(gzip.compress(b">chr1 x\r\nac\ngt\n>chr10\nCCCC\n>chr2\nGA\n"))
            buf = bytearray(4)
            stream = p.chromosomes(path, buf)
            self.assertEqual(buf[:p.take(stream, 1)], b"ACGT")
            self.assertEqual(buf[:p.take(stream, 2)], b"GA")
            with self.assertRaises(ValueError):
                p.take(stream, 3)


class Development(unittest.TestCase):
    def test_slide(self):
        gap = dev.longest_gap("1=2I1=", b"AAAA", b"AA")
        self.assertTrue(gap["slide_left"] and gap["slide_right"])
        gap = dev.longest_gap("1=2D1=", b"AC", b"ATTC")
        self.assertFalse(gap["slide_left"] or gap["slide_right"])

    def test_manifest(self):
        rows = p.check()
        self.assertEqual(Counter(r["cell"] for r in rows), p.TARGET)
        self.assertTrue(all(int(r["chrom"]) <= 4 for r in rows))

    def test_resealed_evidence(self):
        path = p.DOC / "P6-maize.jsonl"
        meta, *runs, seal = map(json.loads, path.read_bytes().splitlines())
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            for damaged in (runs[:-1], [runs[1], *runs[1:]]):
                dev.wk.save_records(out, [meta, *damaged])
                with self.assertRaises(ValueError):
                    dev.replay(out / "evidence.jsonl")
            runs[0]["rows"][0].update(cost=92, path_cost=92)
            dev.wk.save_records(out, [meta, *runs])
            with self.assertRaisesRegex(ValueError, "ordered costs"):
                dev.replay(out / "evidence.jsonl")

    def test_evidence(self):
        path = p.DOC / "P6-maize.jsonl"
        rows = dev.replay(path)
        self.assertEqual(len(rows), sum(p.TARGET.values()))
        meta, first, *_ = map(json.loads, path.read_bytes().splitlines())
        locus = p.check()[0]
        for key, value in [("unit", "ms"), ("workers", 2), ("status", "miss"),
                           ("id", 1), ("query_sha256", "0"*64), ("cost", -1)]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                dev.audit(meta, locus, dict(first, rows=[dict(first["rows"][0], **{key: value})]))
        first["rows"][0]["path"]["candidate_end"] -= 1
        with self.assertRaises(ValueError):
            dev.audit(meta, locus, first)


if __name__ == "__main__":
    unittest.main()
