"""Replay the Experiment 2 chart without a GPU."""
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from xml.etree import ElementTree

import structural


class ReportTest(unittest.TestCase):
    def test_two_round_threshold_and_recovery(self):
        def trial(r, wins, losses=0, fallback=0):
            return dict(round=r, wins=wins, losses=losses, fallback=fallback, pairs=50000)

        win = trial(1, 8)
        self.assertEqual(structural.verdict([win, trial(2, 8, fallback=2500)]), "GPU")
        self.assertEqual(structural.verdict([win, trial(2, 7)]), "Unclear")
        self.assertEqual(structural.verdict([trial(1, 0, 8), trial(2, 0, 9)]), "CPU")
        self.assertEqual(structural.verdict([win, trial(2, 10, fallback=50000)]), "All fallback")

    def test_published_report_matches_raw_trials(self):
        root = Path(__file__).resolve().parents[1] / "docs/poc/experiment-2"
        comparisons = {}
        for r in (1, 2):
            rows = structural.load(root / f"primary-{r}.jsonl.gz")
            structural.replay(rows, r, comparisons=comparisons)
        self.assertEqual(len(comparisons), 14)
        self.assertEqual([structural.verdict(comparisons[bp, 128])
                          for bp in (0, 10, 50, 100, 200, 300, 500)],
                         ["CPU", "CPU", "GPU", "GPU", "All fallback", "All fallback", "All fallback"])
        self.assertEqual(structural.verdict(comparisons[50, 288]), "Unclear")
        self.assertEqual(structural.verdict(comparisons[200, 288]), "GPU")
        with TemporaryDirectory() as tmp:
            structural.write_report(Path(tmp), comparisons, rows[0])
            ElementTree.parse(Path(tmp) / "heatmap.svg")
            for name in ("heatmap.svg", "timings.tsv"):
                self.assertEqual((Path(tmp) / name).read_bytes(), (root / name).read_bytes())


if __name__ == "__main__":
    unittest.main()
