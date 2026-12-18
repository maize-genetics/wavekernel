"""Replay selective routing and its offline dispatch gate without a GPU."""
import io
import unittest

import wk_selective as selective
from wk_controls import EVIDENCE, ROOT, load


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

    def test_series_requires_rest_same_machine_and_power(self):
        controls = [load(ROOT / "prescreen" / f"ac-{s}.jsonl.gz") for s in "abc"]
        with self.assertRaisesRegex(ValueError, "rested"):
            selective.regression([self.data, self.data], controls)
        # Header and telemetry fixtures only, never substitute these for trial data.
        h, obs = controls[0][:2]
        runs = [[dict(h, session=i, mode="selective_screen_evaluation"), dict(obs)]
                for i in (1, 2)]
        self.assertEqual(selective.series_stability(runs, controls), (True, True))
        runs[1][1]["power_source"] = None
        self.assertEqual(selective.series_stability(runs, controls), (False, True))
        with self.assertRaisesRegex(ValueError, "three WK21"):
            selective.series_stability(runs, controls[:2])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            selective.series_stability(runs[:1]*2, controls)
        runs[0][0]["binary_sha256"] = "0"*64
        with self.assertRaisesRegex(ValueError, "mixed evaluation"):
            selective.series_stability(runs, controls)
        runs[1][0]["binary_sha256"] = "0"*64
        with self.assertRaisesRegex(ValueError, "host/build"):
            selective.series_stability(runs, controls)

    def test_paired_gates_require_each_launch_and_each_comparator(self):
        rows = selective.report(self.data, paired=True)
        mixed = {r["method"]: r for r in rows if r["cell"] == "mixed"}
        self.assertIn("sketch_wins", mixed["select10"])
        # Synthetic win counts exercise the threshold independently of pilot timings.
        wins = dict(length_wins=10, unmasked_wins=10, pool_wins=10, single_wins=10)
        a = dict(mixed["select10_masked"], **wins)
        b = dict(a, length_wins=8, unmasked_wins=8, pool_wins=8, single_wins=8)

        def gates(first, second, power=True, controls=True):
            pair = selective.paired_rows([first], [second], power, controls)
            self.assertEqual([r["launch"] for r in pair], ["a", "b"])
            self.assertEqual(pair[0]["screen_gate"], pair[1]["screen_gate"])
            return pair[0]["screen_gate"], pair[0]["gpu_gate"]

        self.assertEqual(gates(a, b), ("pass", "pass"))
        for key in ("length_wins", "unmasked_wins"):
            self.assertEqual(gates(a, dict(b, **{key: 7})), ("fail", "untested"))
        for key in ("single_wins", "pool_wins"):
            self.assertEqual(gates(a, dict(b, **{key: 7})), ("pass", "fail"))
        self.assertEqual(gates(a, b, power=False), ("untested", "untested"))
        self.assertEqual(gates(a, b, controls=False), ("untested", "untested"))
        with self.assertRaisesRegex(ValueError, "routing changed"):
            gates(a, dict(b, recovered=b["recovered"]+1))
        no_gpu = dict(a, gpu_completed=0)
        self.assertEqual(gates(no_gpu, no_gpu), ("pass", "untested"))
        sketch = dict(mixed["length_sketch"], **wins)
        self.assertEqual(gates(sketch, sketch), ("pass", "pass"))
        for row in rows:
            skipped_chain = row["method"].startswith("select") and not row["chained"]
            if row["offline"] or not row["eligible"] or skipped_chain:
                fast = dict(row, **wins)
                self.assertEqual(gates(fast, fast), ("untested", "untested"))


if __name__ == "__main__":
    unittest.main()
