"""Headless WK29 regression checks. Synthetic series exercise gates, never evidence."""
import copy
import hashlib
import unittest

import wk_excess as excess
from wk_controls import EVIDENCE, ROOT, load


PILOT = EVIDENCE / "WK29-excess-pilot.jsonl.gz"


class Excess(unittest.TestCase):
    def setUp(self):
        self.run = load(PILOT)

    def test_archive_is_only_diagnostic(self):
        for suffix, digest in (
            ("jsonl", "bcd5ad113b56d723e13e28edf079934e55747b6b1f0737aaa632c3b7fc38df76"),
            ("log", "7f3c74a90a5c020682cc22dd9c8d031a962fe1072821b9ddb16f06bb0594ed62"),
            ("patch", "d7f4fa865209822757ca910b89fd7d78a17130c2e222fd1abdf5bee33e2eeb69"),
        ):
            data = (EVIDENCE / f"WK29-excess-pilot.{suffix}.gz").read_bytes()
            self.assertEqual(hashlib.sha256(data).hexdigest(), digest)
        peak = excess.peak_rss(PILOT)
        self.assertEqual(peak, 107773952)
        result = excess.report([self.run], [], [peak], diagnostic=True)
        self.assertTrue(all(d["regression"] == "untested" for d in result["decisions"].values()))
        arms = result["rounds"][0]["arms"]
        self.assertEqual(len(arms), 11)
        self.assertEqual(arms["excess_pool"]["p95_ns"], 140554833)
        self.assertEqual(arms["excess_pool"]["excess_pairs"], 35)
        self.assertEqual(arms["excess_bypass"]["gpu_completed"], 1892)
        self.assertEqual(arms["excess_bypass"]["recovered"], 28)
        with self.assertRaises(ValueError):
            excess.report([self.run], [], [peak])
        with self.assertRaisesRegex(ValueError, "RSS"):
            excess.report([self.run], [], [2**30+1], diagnostic=True)

    def test_bad_plan_or_parity(self):
        with self.assertRaisesRegex(ValueError, "incomplete"):
            excess.audit(self.run[:4]+self.run[5:])
        for i, key, value in [(0, "parity_verified", False), (0, "mode", "excess"),
                              (0, "methods", excess.METHODS[::-1]), (1, "point", "after"),
                              (2, "checksum", "changed"), (2, "target", []),
                              (2, "optimal_costs", self.run[2]["optimal_costs"][::-1]),
                              (3, "position", 1), (4, "verified", False), (4, "tasks", []),
                              (5, "error", "device failed"), (6, "raw_miss_ids", [])]:
            bad = self.run.copy()
            bad[i] = dict(bad[i], **{key: value})
            with self.subTest(i=i, key=key), self.assertRaises(ValueError):
                excess.audit(bad)

    def test_unsupported_gpu_or_hidden_work(self):
        for field, value in [("gpu_completed", 0), ("gpu_assigned", 2048), ("recovered", 0),
                             ("retry_ns", 1), ("stages", []), ("recovery_ns", 0)]:
            bad = copy.deepcopy(self.run)
            row = next(t for t in bad if t.get("method") == "excess_bypass")
            row["calls"][0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                excess.audit(bad)

    def series(self):
        # Fabricated headers for a positive fixture; archived AC controls
        # and the battery pilot are NOT a valid series together.
        stability = [load(ROOT / "prescreen" / f"ac-{s}.jsonl.gz") for s in "abc"]
        h, obs = stability[0][:2]
        runs = [self.run, copy.deepcopy(self.run)]
        for i, run in enumerate(runs):
            run[0].update(rested=True, binary_sha256=h["binary_sha256"],
                          session=run[0]["session"]+i*400*10**9)
            for t in (run[1], run[-1]):
                t.update(power_source=obs["power_source"], power_settings=obs["power_settings"])
        return runs, stability

    def test_two_rounds_strict_threshold_and_strongest_control(self):
        runs, controls = self.series()

        def decisions():
            return excess.report(runs, controls, [100]*5)["decisions"]

        self.assertEqual(decisions()["excess_pool"]["regression"], "win")
        self.assertEqual(decisions()["excess_bypass"]["regression"], "loss")
        # Round A still wins 10/10. Round B has exactly 7 wins vs the
        # ten-worker pool; three observations at 1.05 do not count.
        for row in runs[1]:
            if row.get("method") == "pool":
                row["elapsed_ns"] = 1_050_000_000
            elif row.get("method") == "excess_pool":
                row["elapsed_ns"] = 900_000_000 if row["trial"] < 7 else 1_000_000_000
        self.assertEqual(decisions()["excess_pool"]["vs"]["pool"], "inconclusive")
        self.assertEqual(decisions()["excess_pool"]["regression"], "inconclusive")
        runs[0][-1]["power_source"] = None
        self.assertEqual(decisions()["excess_pool"]["regression"], "untested")

    def test_session_and_stability_requirements(self):
        runs, controls = self.series()
        for key, value in [("session", runs[0][0]["session"]),
                           ("session", runs[0][0]["session"]+1),
                           ("binary_sha256", "0"*64), ("rested", False)]:
            bad = runs[1].copy()
            bad[0] = dict(bad[0], **{key: value})
            with self.subTest(key=key), self.assertRaises(ValueError):
                excess.report([runs[0], bad], controls, [100]*5)
        with self.assertRaises(ValueError):
            excess.report(runs, controls[:2], [100]*4)
        controls[0][0]["host_label"] = "different host"
        with self.assertRaisesRegex(ValueError, "host/build"):
            excess.report(runs, controls, [100]*5)


if __name__ == "__main__":
    unittest.main()
