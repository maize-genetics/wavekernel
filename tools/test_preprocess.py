import unittest
from pathlib import Path

from preprocess import load, replay, summarize, winner


ROOT = Path(__file__).resolve().parents[1] / "docs/poc/experiment-3"


class PreprocessTest(unittest.TestCase):
    def test_replay(self):
        for mode in ("pilot", "primary"):
            logs = [load(ROOT / f"{mode}-{i}.jsonl.gz") for i in (1, 2)]
            rows = summarize(*logs)
            self.assertEqual(len(rows), 26 if mode == "pilot" else 14)
            for row in rows:
                if row["background_pct"] == 0:
                    self.assertEqual(row["direct"], row["pairs"])
                    self.assertEqual(row["fastest"], "shortcut_only")
                if row["gap"] and abs(row["gap"]) >= 288:
                    self.assertEqual(row["pre_gpu_completed"], 0)
                    self.assertEqual(row["gpu_fallback"], row["pairs"])

    def test_reject_bad_trial(self):
        log = load(ROOT / "pilot-1.jsonl.gz")
        for field, invalid in [("checksum", "wrong"), ("position", 2), ("direct", 1),
                               ("preprocess_ns", 5), ("method", "gpu")]:
            with self.subTest(field=field), self.assertRaises(ValueError):
                replay(log[:3] + [dict(log[3], **{field: invalid})] + log[4:], 1)
        log[4]["metrics"]["raw_disagreements"] += 1
        with self.assertRaises(ValueError):
            replay(log, 1)

    def test_experiment_2_oracle_is_pinned(self):
        log = load(ROOT / "primary-1.jsonl.gz")
        log[2]["optimal_costs"][0] += 1
        with self.assertRaisesRegex(ValueError, "Experiment 2 input or oracle drift"):
            replay(log, 1)

    def test_fastest_requires_three_wins_in_both_rounds(self):
        row = dict(submitted=10)
        for key in ["gpu_vs_cpu", "pre_cpu_vs_cpu", "pre_gpu_vs_cpu",
                    "pre_cpu_vs_gpu", "pre_gpu_vs_gpu", "pre_gpu_vs_pre_cpu"]:
            row[key + "_wins"] = 8
            row[key + "_losses"] = 0
        self.assertEqual(winner([row, row]), "pre_gpu")
        self.assertEqual(winner([row, dict(row, pre_gpu_vs_cpu_wins=7)]), "inconclusive")


if __name__ == "__main__":
    unittest.main()
