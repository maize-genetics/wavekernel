"""Replay selective routing and its offline dispatch gate without a GPU."""
import io
import unittest

import wk_selective as selective
from wk_controls import EVIDENCE, load


class Selective(unittest.TestCase):
    def setUp(self):
        self.data = load(EVIDENCE / "selective-screen-dev.jsonl.gz")

    def test_archive(self):
        rows = selective.report(self.data)
        out = io.StringIO()
        selective.write_metrics(rows, out)
        self.assertEqual(out.getvalue(), (EVIDENCE / "selective-screen-dev.tsv").read_text())
        for row in rows:
            if row["method"] in selective.BUDGETS:
                self.assertEqual(row["caught"], row["sketch_caught"] + row["chain_caught"])
                self.assertEqual(row["diverted"], row["sketch_diverted"] + row["chain_diverted"])
                self.assertLessEqual(row["chained"], row["budget"])
            if row["offline"]:
                self.assertEqual(row["budget_8of10_ns"] >= 0, row["length_wins"] >= 8)

    def test_dispatch_budget_strict_and_paired(self):
        # 210 / 200 = 1.05 exactly, so the largest permissible time is 199.
        baseline = [210] * 8 + [105] * 2
        self.assertEqual(selective.dispatch_budget(baseline, [180] * 10), 19)
        self.assertEqual(selective.dispatch_budget(baseline, [200] * 10), -1)
        self.assertEqual(selective.dispatch_budget(baseline, [180] * 7 + [215] * 3), -16)

    def test_budget_and_timers(self):
        c = next(r["calls"][0] for r in self.data if r.get("method") == "select10")
        c["selective"]["budget"] += 1
        with self.assertRaisesRegex(ValueError, "selective counts"):
            selective.report(self.data)
        c["selective"]["budget"] -= 1
        c["selective"]["selection_ns"] += c["grouping_ns"]
        with self.assertRaisesRegex(ValueError, "selective timings"):
            selective.report(self.data)

    def test_replay_must_match_live(self):
        for r in self.data:
            if r.get("method") == "replay_sketch" and r["calls"][0]["recovered"] > 1:
                c = r["calls"][0]
                c["recovered"] -= 1
                c["stages"][0]["misses"] -= 1
        with self.assertRaisesRegex(ValueError, "replay differs"):
            selective.report(self.data)

    def test_reject_missing_or_mislabeled_diagnostics(self):
        with self.assertRaisesRegex(ValueError, "incomplete"):
            selective.report(self.data[:-1])
        self.data[0]["offline_only"].remove("oracle_misses")
        with self.assertRaisesRegex(ValueError, "configuration"):
            selective.report(self.data)


if __name__ == "__main__":
    unittest.main()
