"""Recheck Epic 5 P3 records, including resealed damaged evidence."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import wk_long as wk
import wk_long_excess as p3


EVIDENCE = wk.DOC.with_name("P3-excess.jsonl")


class Replay(unittest.TestCase):
    def setUp(self):
        self.meta, *self.runs, _ = map(json.loads, EVIDENCE.read_bytes().splitlines())

    def reject(self, message):
        with TemporaryDirectory() as folder:
            wk.save_records(Path(folder), [self.meta, *self.runs])
            with self.assertRaisesRegex(ValueError, message):
                p3.replay(Path(folder) / "evidence.jsonl")

    def trace(self, i, arm):
        return self.runs[i]["rows"][1 + p3.ARMS.index(arm)]["traces"][0]

    def test_development_observations(self):
        self.assertEqual(len(p3.replay(EVIDENCE)), len(p3.JOBS))
        self.assertEqual(self.trace(0, "reduce")["route"], "direct")
        self.assertEqual(self.trace(1, "long2000")["cells"], 50154551)
        self.assertEqual(self.trace(2, "cap640")["route"], "wfa2")
        self.assertEqual([self.trace(i, "cap640")["route"]
                          for i in range(len(p3.CASES)-3, len(p3.CASES))],
                         ["excess", "excess", "restart"])

    def test_wrong_worker(self):
        self.runs[0]["rows"][0]["workers"] = 4
        self.reject("configuration")

    def test_wrong_unit(self):
        self.runs[0]["rows"][0]["unit"] = "ms"
        self.reject("configuration")

    def test_input_hash(self):
        self.runs[0]["rows"][0]["input_sha256"] = "f"*64
        self.reject("input")

    def test_wrong_work(self):
        self.trace(0, "cap640")["bytes"] += 24
        self.reject("allocation")

    def test_wrong_status(self):
        self.trace(1, "cap640")["route"] = "excess"
        self.reject("route")

    def test_residual_restart(self):
        t = self.trace(1, "trim640")
        t["wfa_input"] = t["residual"]
        self.reject("recovery")

    def test_missing_recovery_time(self):
        self.trace(1, "cap640")["wfa_ns"] = 0
        self.reject("stage")

    def test_wrong_order(self):
        self.runs[-1]["rows"][1]["results"].reverse()
        self.reject("result")

    def test_consistent_but_changed_scores(self):
        # Opposing gaps bypass excess; this change still fits the edit bound.
        for row in self.runs[14]["rows"]:
            for result in row.get("oracle", row.get("results")):
                result[1] -= 1
        self.reject("vectors")

    def test_duplicate_trial(self):
        self.runs[-1]["rows"][-1]["trial"] = 10
        self.reject("trial")

    def test_incomplete_trials(self):
        self.runs[-1]["rows"].pop()
        self.reject("incomplete")

    def test_missing_panel(self):
        self.runs.pop()
        self.reject("process")


if __name__ == "__main__":
    unittest.main()
