"""Headless verification of the real pilot records and the decision gates."""

import copy
import unittest

import wk_controls as wk


class Controls(unittest.TestCase):
    def setUp(self):
        self.rows = wk.pilot("metal_variance")

    def test_pilots_have_the_same_two_frozen_targets(self):
        sweep = wk.pilot("packed_limits")
        self.assertEqual([r for r in sweep if r["type"] == "workload"][1:3],
                         [r for r in self.rows if r["type"] == "workload"][:2])
        for records, expected in [(sweep, 81), (self.rows, 18)]:
            result = wk.report([records], diagnostic=True)
            self.assertEqual(len(result["summary"]), expected)
            for row in result["summary"]:
                self.assertTrue(all(d == "untested" for d in row["decisions"].values()))
            with self.assertRaisesRegex(ValueError, "insufficient"):
                wk.report([records])

    def test_corrupt_workload_trial_or_pipeline(self):
        for i, k, v in [(0, "lanes", 32), (2, "checksum", "0"*64),
                        (2, "optimal_costs", []), (3, "position", 1),
                        (4, "method", dict(engine="pool")), (4, "checksum", "1"*64)]:
            with self.subTest(i=i, k=k):
                rows = copy.deepcopy(self.rows)
                rows[i][k] = v
                with self.assertRaises(ValueError):
                    wk.report([rows], diagnostic=True)
        for i in [1, 4, -1]:
            rows = self.rows.copy()
            rows.pop(i)
            with self.assertRaises(ValueError):
                wk.report([rows], diagnostic=True)
        self.rows[4]["metrics"]["raw_disagreements"] = 1
        with self.assertRaisesRegex(ValueError, "metrics"):
            wk.report([self.rows], diagnostic=True)

    def test_missing_telemetry_is_visible_not_imputed(self):
        self.rows[1]["thermal"] = None
        self.rows[1].pop("memory_pressure")
        session = wk.report([self.rows], diagnostic=True)["sessions"][0]
        self.assertIn("initial:before:thermal", session["missing"])
        self.assertIn("initial:before:memory_pressure", session["missing"])
        self.assertIsNone(session["telemetry"][0]["thermal"])
        self.assertNotIn("memory_pressure", session["telemetry"][0])

    def test_no_mixed_binaries_hosts_or_duplicate_launches(self):
        with self.assertRaisesRegex(ValueError, "duplicate"):
            wk.report([self.rows] * 3)
        for field in ["binary_sha256", "host_label", "versions"]:
            changed = copy.deepcopy(self.rows)
            changed[0][field] = "other"
            with self.assertRaisesRegex(ValueError, "mixed"):
                wk.report([self.rows, changed], diagnostic=True)

    def test_decision_requires_each_session_and_real_completions(self):
        # Deliberately synthetic timings, never archived as observations.
        runs = [copy.deepcopy(self.rows) for _ in range(3)]
        for i, rows in enumerate(runs):
            rows[0]["session"] = i + 1
            for trial in rows[3:33]:
                if trial["method"]["engine"] == "pool":
                    trial["metrics"]["elapsed_ns"] = 200
                elif trial["method"]["engine"] == "metal":
                    trial["metrics"]["elapsed_ns"] = 100
        with self.assertRaisesRegex(ValueError, "rest protocol"):
            wk.report(runs)
        for rows in runs:
            rows[0]["rested"] = True
        self.assertEqual(wk.report(runs)["summary"][1]["decisions"]["pool"], wk.BASELINE)
        for trial in runs[-1][3:33]:
            if trial["method"]["engine"] == "pool":
                trial["metrics"]["elapsed_ns"] = 105
        result = wk.report(runs)
        self.assertEqual(result["summary"][1]["decisions"]["pool"], "inconclusive")
        self.assertEqual(result["stability"][self.rows[2]["checksum"]], "unstable")
        runs[1][1]["power_source"] = None
        self.assertEqual(set(wk.report(runs)["stability"].values()), {"untested"})
        packed = [wk.pilot("packed_limits") for _ in range(2)]
        packed[1][0]["session"] += 1
        result = wk.report(packed)
        self.assertTrue(any(r["decisions"].get("pool") == "untested" for r in result["summary"]))


if __name__ == "__main__":
    unittest.main()
