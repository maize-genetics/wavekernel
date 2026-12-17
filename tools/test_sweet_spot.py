"""Replay the experiment without a GPU, including negative controls."""
from pathlib import Path
import unittest

import sweet_spot as sweep


class SweetSpotTest(unittest.TestCase):
    def test_two_round_rule(self):
        win = sweep.compare([1.06]*8 + [1]*2, [1]*10)
        weak = sweep.compare([1.1]*7 + [1.05]*3, [1]*10)
        self.assertEqual(sweep.outcome([win, win], True), "GPU")
        self.assertEqual(sweep.outcome([win, weak], True), "inconclusive")
        self.assertEqual(sweep.outcome([win, win], False), "all_fallback")

    def test_evidence(self):
        root = Path(__file__).resolve().parents[1] / "docs/poc/experiment-1"
        runs = [sweep.load(root / f"round-{i}.jsonl.gz") for i in (1, 2)]
        result = sweep.summarize(runs)
        self.assertEqual(sum("reason" not in r for r in result.values()), 138)
        cell = runs[0][2]
        for field in ["disagreements", "raw_disagreements", "fallback_count"]:
            metrics = cell["trials"][2]["metrics"]
            with self.subTest(field=field), self.assertRaises(ValueError):
                metrics[field] += 1
                sweep.summarize(runs)
            metrics[field] -= 1
        cell["trials"].pop()
        with self.assertRaises(ValueError):
            sweep.summarize(runs)


if __name__ == "__main__":
    unittest.main()
