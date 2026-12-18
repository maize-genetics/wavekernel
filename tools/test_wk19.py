"""Headless checks of the archived run and the WK19 decision gate."""

import gzip
import json
import unittest
from pathlib import Path

import wk19


class SelectionTests(unittest.TestCase):
    def test_evidence(self):
        path = Path(__file__).resolve().parents[1] / "docs/handoffs/evidence/WK19-trials.jsonl.gz"
        with gzip.open(path, "rt") as stream:
            records = list(map(json.loads, stream))
        rows = wk19.report(iter(records))
        self.assertEqual([r[-3] for r in rows if r[1] == "whole_mix"], ["pool", "pool"])
        for obj, key, value in (
            (records[0], "parity_verified", False),
            (records[0], "profiling", True),
            (records[0]["build"], "profile", "debug"),
            (records[1], "mock", True),
            (records[1], "route", "metal"),
            (records[4]["metrics"], "gpu_completed", 0),
            (records[5]["metrics"], "disagreements", 1),
        ):
            original = obj[key]
            obj[key] = value
            with self.assertRaises(ValueError, msg=key):
                wk19.report(iter(records))
            obj[key] = original
        with self.assertRaises(StopIteration):
            wk19.report(iter(records[:-1]))

    def test_strict_margin_against_every_fixed_arm(self):
        times = {m: [110] * 10 for m in wk19.METHODS}
        times["policy"] = [100] * 10
        for wins in (7, 8):
            for method in wk19.METHODS[:3]:
                times[method] = [106] * wins + [105] * (10 - wins)
                row = wk19.summary(0, (), times, 0, 0, [0] * 10)
                self.assertEqual(row[-3], "policy" if wins == 8 else "inconclusive")
                times[method] = [110] * 10


if __name__ == "__main__":
    unittest.main()
