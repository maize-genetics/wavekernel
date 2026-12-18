"""Offline P6 matched-trial regression and resealed damage tests."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import wk_long as wk
import wk_long_maize_compare as compare


EVIDENCE = compare.panel.DOC / "P6-comparison.jsonl"


class Comparison(unittest.TestCase):
    def setUp(self):
        self.meta, self.short, self.strict, _ = map(json.loads, EVIDENCE.read_bytes().splitlines())

    def reject(self, reason):
        with TemporaryDirectory() as tmp:
            wk.save_records(Path(tmp), [self.meta, self.short, self.strict])
            with self.assertRaisesRegex(ValueError, reason):
                compare.replay(Path(tmp) / "evidence.jsonl")

    def test_development_only(self):
        report = compare.replay(EVIDENCE)
        self.assertEqual([report[k]["n"] for k in ("strict", "short")], [16, 8])
        for name, run, ids in (("short", self.short, [17, 22, 23]), ("strict", self.strict, [11, 12])):
            self.assertEqual([r["id"] for r in report[name]["eligible"]], ids)
            for arm in compare.ARMS:
                times = [r["elapsed"][0] for r in run["rows"][1:]
                         if r["arm"] == arm and 2 <= r["trial"] < 12]
                self.assertEqual(len(times), 10)
                self.assertEqual(report[name]["timing"][arm]["p95_ms"], max(times)/1e6)
                self.assertEqual(sum(report[name]["routes"][arm].values()), report[name]["n"])

    def test_input_order(self):
        self.meta["panels"]["strict"]["shapes"].reverse()
        self.reject("development inputs")

    def test_oracle(self):
        self.short["rows"][0]["oracle"][1][1] += 1
        self.reject("pilot score")

    def test_trial_count(self):
        del self.strict["rows"][12]
        self.reject("incomplete")

    def test_trial_order(self):
        self.short["rows"][9] = self.short["rows"][13]
        self.reject("trial order")

    def test_units(self):
        self.strict["rows"][0]["unit"] = "ms"
        self.reject("configuration")

    def test_worker_count(self):
        self.strict["rows"][0]["workers"] = 4
        self.reject("configuration")

    def test_missing_score(self):
        self.short["rows"][5]["results_sha256"] = wk.sha(wk.encode([]))
        self.reject("results")

    def test_restart(self):
        trace = next(r for r in self.strict["rows"][1:] if r["trial"] == 12 and r["arm"] == "length")
        trace["traces"][11][1]["wfa_input"] = [0, 0]
        self.reject("recovery")

    def test_missing_screen_cost(self):
        self.strict["rows"][-1]["traces"][12][0]["build_ns"] = 0
        self.reject("index")

    def test_changed_chain(self):
        self.short["rows"][-1]["traces"][6][0]["shift"] -= 1
        self.reject("routing vectors")

    def test_geometry(self):
        self.meta["panels"]["short"]["shapes"][0][3] -= 1
        self.reject("development inputs")

    def test_budget(self):
        self.short["peak_bytes"] = wk.LIMIT+1
        self.reject("process budget")


if __name__ == "__main__":
    unittest.main()
