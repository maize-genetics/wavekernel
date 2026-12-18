"""Replay and resealed damage tests for the P4 synthetic evidence."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import wk_long as wk
import wk_long_screen as p4


EVIDENCE = wk.DOC.with_name("P4-screen.jsonl")


class Replay(unittest.TestCase):
    def setUp(self):
        self.meta, *self.runs, _ = map(json.loads, EVIDENCE.read_bytes().splitlines())

    def reject(self, message):
        with TemporaryDirectory() as folder:
            wk.save_records(Path(folder), [self.meta, *self.runs])
            with self.assertRaisesRegex(ValueError, message):
                p4.replay(Path(folder) / "evidence.jsonl")

    def diagnostic(self, name, arm):
        rows = self.runs[p4.JOBS.index([name])]["rows"]
        return next(r["traces"] for r in rows[1:] if r["trial"] == 12 and r["arm"] == arm)

    def test_replay_and_ambiguity(self):
        self.assertEqual(len(p4.replay(EVIDENCE)), len(p4.JOBS))
        unmasked = self.diagnostic("stress", "unmasked")
        masked = self.diagnostic("stress", "masked")
        self.assertEqual(unmasked[1][0]["decision"], "reference_budget")
        self.assertEqual(unmasked[2][0]["decision"], "weak")
        self.assertEqual(unmasked[3][0]["decision"], "hit_budget")
        self.assertGreater(masked[3][0]["discarded_hits"], 4096)
        self.assertEqual(masked[6][1]["route"], "wfa2")
        self.assertEqual(masked[-1][1]["route"], "restart")

    def test_new_reference_not_reused(self):
        for i, (e, _) in enumerate(self.diagnostic("reuse", "reuse_masked")):
            self.assertEqual(e["build_ns"] > 0, i == 0)
        self.assertTrue(all(e["build_ns"] > 0 for e, _ in self.diagnostic("reuse", "masked")))

    def test_no_free_build(self):
        self.diagnostic("reuse", "reuse_unmasked")[0][0]["build_ns"] = 0
        self.reject("index")

    def test_no_missing_restart(self):
        self.diagnostic("noisy", "length")[0][1]["wfa_input"] = [0, 0]
        self.reject("recovery")

    def test_bad_status(self):
        self.diagnostic("stress", "masked")[-1][0]["decision"] = "certified"
        self.reject("status")

    def test_changed_chain(self):
        self.diagnostic("noisy", "masked")[0][0]["shift"] += 1
        self.reject("vectors")

    def test_missing_trial(self):
        self.runs[0]["rows"].pop(2)
        self.reject("incomplete")

    def test_wrong_order(self):
        self.runs[2]["rows"][1:3] = self.runs[2]["rows"][2:0:-1]
        self.reject("order")

    def test_duplicate_trial(self):
        self.runs[0]["rows"][6]["trial"] = 0
        self.reject("trial")

    def test_wrong_units(self):
        self.runs[0]["rows"][0]["unit"] = "us"
        self.reject("configuration")

    def test_wrong_workers(self):
        self.runs[0]["rows"][0]["workers"] = 4
        self.reject("configuration")

    def test_wrong_hash(self):
        self.runs[0]["rows"][0]["input_sha256"] = "a"*64
        self.reject("input")

    def test_missing_result(self):
        self.runs[0]["rows"][2]["results_sha256"] = wk.sha(wk.encode([]))
        self.reject("results")

    def test_non_cumulative(self):
        self.runs[-1]["rows"][1]["elapsed"][2] = 1
        self.reject("time")

    def test_missing_panel(self):
        self.runs.pop()
        self.reject("process")


if __name__ == "__main__":
    unittest.main()
