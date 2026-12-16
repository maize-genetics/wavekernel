import unittest

import wk_rank as wk


class Ranking(unittest.TestCase):
    def test_pilot_and_counterexample(self):
        report = wk.replay(wk.load(), detail=True)
        for split, n, agreed, saved in [("development", 48, 47, 13), ("evaluation", 24, 24, 10)]:
            result = report[split]
            self.assertEqual(result["refine"]["agree"], agreed)
            self.assertEqual(result["refine"]["avoided_full"], saved)
            self.assertEqual(result["strata"]["full+short"]["full"]["groups"], n)
            for method in ("running", "fixed", "metal", "pool"):
                self.assertEqual(result[method]["agree"], n)
        example = report["development"]["loci"]["B73v5:1:297140800:1000"]
        self.assertTrue(example["refine"]["reversal"])
        self.assertFalse(example["refine"]["escalated"])
        self.assertEqual(report["synthetic"]["metal"]["recovered"], 4)

    def test_lost_or_reordered_ties_and_invented_costs(self):
        rows = wk.load()
        out = rows[5]["calls"][0][0]
        for changed in (["3"], ["4", "3"]):
            out["winners"] = changed
            with self.assertRaisesRegex(ValueError, "outcome"):
                wk.replay(rows)
        rows = wk.load()
        short = next(row for row in rows if row.get("method") == "short")
        short["calls"][0][0]["full_cost"] = 12
        with self.assertRaisesRegex(ValueError, "outcome"):
            wk.replay(rows)

    def test_corrupt_work_or_incomplete_trials(self):
        rows = wk.load()
        with self.assertRaisesRegex(ValueError, "coverage"):
            wk.replay(rows[:-1])
        metal = next(row for row in rows if row.get("method") == "metal")
        metal["calls"][1][0]["work"]["recovered"] = 0
        with self.assertRaisesRegex(ValueError, "outcome"):
            wk.replay(rows)


if __name__ == "__main__":
    unittest.main()
