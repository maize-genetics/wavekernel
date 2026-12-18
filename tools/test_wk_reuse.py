"""P2 replay checks without external bases or a GPU."""
import io
import unittest

import wk_reuse as reuse
from wk_controls import EVIDENCE, load


class Reuse(unittest.TestCase):
    def test_break_even_is_per_window_and_per_eligible_comparison(self):
        self.assertEqual(reuse.break_even(60, 2, 210, 110, 10), 3)
        self.assertEqual(reuse.break_even(61, 2, 210, 110, 10), 4)
        for saving in (0, -1):
            self.assertIsNone(reuse.break_even(10, 1, 20 + saving, 20, 3))
        self.assertIsNone(reuse.break_even(0, 0, 100, 0, 0))

    def test_window_content_and_candidate_ids_are_not_interchangeable(self):
        cells = dict(reuse.census())
        for split, n in (("development", 2560), ("evaluation", 2545)):
            pairs = cells[f"{split}-all-content"]
            self.assertEqual(len({q for q, _ in pairs}), n)
        for bp, distinct in ((150, 110), (1000, 188)):
            pairs = cells[f"wk24-dev-{bp}"]
            self.assertEqual((len(pairs), len(set(pairs))), (276, distinct))
            self.assertEqual(len({q for q, _ in pairs}), 48)
            for k in (1, 2, 4, 8):
                self.assertEqual(len(cells[f"wk24-dev-{bp}-x{k}"]), 12*k)

    def test_replay_and_corruption(self):
        run = load(EVIDENCE / "index-reuse-dev.jsonl.gz")
        output = io.StringIO()
        reuse.write_metrics(reuse.report(run), output)
        self.assertEqual(output.getvalue(), (EVIDENCE / "index-reuse-dev.tsv").read_text())
        with self.assertRaisesRegex(ValueError, "incomplete"):
            reuse.report(run[:-1])
        cold = next(r["calls"][0] for r in run if r.get("method") == "cold_masked")
        cold["index"]["build_ns"] += cold["grouping_ns"] + 1
        with self.assertRaisesRegex(ValueError, "index phases"):
            reuse.report(run)
        cold["screen"]["weak"] += 1
        with self.assertRaisesRegex(ValueError, "routing"):
            reuse.report(run)


if __name__ == "__main__":
    unittest.main()
