"""Headless checks of the three adaptive archives and replay gates."""
import copy
import unittest

import wk_adaptive as wk
import wk_controls


def workloads(rows):
    return [(r["checksum"], r["optimal_costs"]) for r in rows if r["type"] == "workload"]


class Adaptive(unittest.TestCase):
    def test_paired_cells_and_controls(self):
        runs = {mode: wk.pilot(mode) for mode in wk.PILOTS}
        self.assertEqual(workloads(runs["progressive"])[:9],
                         workloads(wk_controls.pilot("packed_limits")))
        self.assertEqual(workloads(runs["similarity"]), workloads(runs["hybrid"]))
        for mode, rows in runs.items():
            result = wk.report([rows], diagnostic=True)
            self.assertEqual(len(result["sessions"][0]), 15 if mode == "progressive" else 10)
            for decisions in result["decisions"].values():
                for controls in decisions.values():
                    self.assertEqual(set(controls.values()), {"untested"})
            with self.assertRaisesRegex(ValueError, "independent"):
                wk.report([rows])

    def test_missing_corrupt_and_mixed_evidence(self):
        rows = wk.pilot("progressive")
        with self.assertRaisesRegex(ValueError, "telemetry"):
            wk.report([rows[:-1]], diagnostic=True)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            wk.report([rows, rows], diagnostic=True)
        for index, field, value in [(0, "workers", 5), (2, "checksum", ""),
                                    (3, "position", 1), (4, "elapsed_ns", 0)]:
            changed = copy.deepcopy(rows)
            changed[index][field] = value
            with self.assertRaises(ValueError):
                wk.report([changed], diagnostic=True)
        rows[6]["calls"][0]["stages"][0]["misses"] += 1
        with self.assertRaisesRegex(ValueError, "stages"):
            wk.report([rows], diagnostic=True)

    def test_both_rounds_and_real_gpu_completions_required(self):
        runs = [wk.pilot("hybrid") for _ in range(2)]
        for i, rows in enumerate(runs):
            rows[0].update(session=i + 1, rested=True)
            # Synthetic latency only for testing the gate, never evidence.
            for r in rows:
                if r["type"] == "trial" and r["method"] == "pool":
                    r["elapsed_ns"] += 10**12
        first, second = workloads(runs[0])[:2]
        decisions = wk.report(runs)["decisions"]
        self.assertEqual(decisions[first[0]]["concurrent"]["pool"], "untested")
        self.assertEqual(decisions[second[0]]["concurrent"]["pool"], "concurrent")
        for row in runs[-1]:
            if row["type"] == "trial" and row["method"] == "concurrent":
                row["elapsed_ns"] += 10**13
        self.assertEqual(wk.report(runs)["decisions"][second[0]]["concurrent"]["pool"],
                         "inconclusive")
        runs[-1][1]["power_source"] = None
        self.assertEqual(wk.report(runs)["decisions"][second[0]]["concurrent"]["pool"],
                         "untested")


if __name__ == "__main__":
    unittest.main()
