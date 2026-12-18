"""Headless tests for WK29 sampling, locks and unscored pair validation."""
import io
import unittest
from collections import defaultdict
from unittest.mock import Mock, patch

import maize_gaps as gaps
import wk29_panel as panel


class IndependentGaps(unittest.TestCase):
    def test_frozen_manifest_and_metadata(self):
        info, sizes = panel.metadata()
        self.assertEqual(info, panel.check())
        self.assertEqual(list(info), ["mixed", "gap_6001_10000"])
        self.assertEqual([len(sizes[k]) for k in info], [2048, 64])
        self.assertEqual(sizes["mixed"][0], (4000, 3998))
        self.assertEqual(sizes["gap_6001_10000"][-1], (4001, 12993))
        for cell in info:
            self.assertEqual(info[cell]["n"], len(sizes[cell]))
            self.assertEqual(len(info[cell]["sha256"]), 64)

    def test_changed_lock_or_manifest_rejected(self):
        for name in ("SHA256SUMS", "manifest.tsv", "summary.json"):
            with self.subTest(name=name), patch.object(
                panel, "digest", lambda p: "0"*64 if p.name == name else gaps.digest(p)
            ):
                with self.assertRaises(ValueError):
                    panel.metadata()

    def test_mixed_salt_preserves_original_default(self):
        rows = [(0, 10000, 0, 10000, gaps.ALIGN, "block")]
        for args, salt in [((), "wk-gap-v1"), ((panel.SALT,), "wk29-gap-v1")]:
            items = gaps.nominations(rows, "Oh43", 6, *args)
            rank, = [r[0] for r in items if r[1] == "mixed"]
            self.assertEqual(rank, gaps.sha(f"{salt}:mixed:Oh43:6:5000:9000"))

    def test_nested_span_and_one_base_flank_overlap(self):
        prior = panel.union([(100, 1200), (400, 600)])
        self.assertTrue(gaps.conflict(prior, 1100, 1800))
        self.assertFalse(gaps.conflict(prior, 1200+gaps.K, 1800))
        row = panel.load(panel.PANEL)[1]["mixed"][0]
        for key, a, b in panel.spans(row):
            with self.subTest(key=key):
                seen = defaultdict(list, {key: [(b-1, b+100)]})
                with self.assertRaisesRegex(ValueError, "overlap"):
                    panel.check_rows({"mixed": [row]}, seen)

    def test_mixed_precedes_enrichment_even_with_later_hash(self):
        shared = dict(chrom=5, founder="B97", q0=100, q1=4100, c0=200)
        enriched = dict(shared, rank="0", cell="gap_6001_10000", c1=12000)
        mixed = dict(shared, rank="f", cell="mixed", c1=4200)
        selected = gaps.select([enriched, mixed], defaultdict(list), defaultdict(int))
        self.assertEqual(selected["mixed"], [mixed])
        self.assertFalse(selected["gap_6001_10000"])

    def test_changed_input_order_hash_or_bases_rejected(self):
        row = dict(id="0", q0=0, q1=2, c0=0, c1=2,
                   query_sha256=gaps.sha("AC"), candidate_sha256=gaps.sha("GT"))
        path = Mock()
        header = "id\tquery\tcandidate\n"
        good = "0\tAC\tGT\n"
        for text, valid in [(good, True), ("1\tAC\tGT\n", False), ("0\tAA\tGT\n", False),
                            ("", False), (good+good, False)]:
            body = header + text
            path.open.side_effect = lambda mode="r": (
                io.BytesIO(body.encode()) if mode == "rb" else io.StringIO(body))
            with self.subTest(text=text):
                if valid:
                    panel.check_data(path, gaps.sha(body), [row])
                    with self.assertRaisesRegex(ValueError, "changed input"):
                        panel.check_data(path, "0"*64, [row])
                else:
                    with self.assertRaises(ValueError):
                        panel.check_data(path, gaps.sha(body), [row])


if __name__ == "__main__":
    unittest.main()
