"""Headless checks of the adaptive archives and replay gates."""
import copy
import io
import unittest

import maize_gaps
import wk_adaptive as wk
import wk_controls
import wk_prescreen as gaps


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


class Prescreen(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        folder = cls.folder = wk_controls.ROOT / "prescreen"
        lock = folder / "SHA256SUMS"
        if maize_gaps.digest(lock) != "38109bf1959bb44c8f51575829e01efed4757c2cc2f6f3bdf3df25d171fa2449":
            raise ValueError("changed archive lock")
        for line in lock.read_text().splitlines():
            expected, name = line.split()
            if maize_gaps.digest(folder / name) != expected:
                raise ValueError(name)
        cls.runs = [wk.load(folder / f"eval-{k}.jsonl.gz") for k in "ab"]
        cls.ac = [wk.load(folder / f"ac-{k}.jsonl.gz") for k in "abc"]

    def test_all_scores_replay_and_separate_diagnostic(self):
        dev = wk.load(self.folder / "dev.jsonl.gz")
        self.assertEqual(gaps.report([dev], diagnostic=True)["split"], "development")
        r = gaps.report(self.runs, self.ac)
        self.assertTrue(r["stable_power"])
        self.assertFalse(any(d["masking"] or d["gpu_wins"] or d["cpu_shortcut"]
                             for d in r["decisions"].values()))
        cells = r["sessions"][0]
        self.assertEqual(sum(c["n"] for c in cells.values()), 2545)
        self.assertEqual(sum(c["diagnostic"]["proposals"] for c in cells.values()), 495)
        self.assertEqual(sum(c["diagnostic"]["disagreements"] for c in cells.values()), 224)
        self.assertEqual(sum(c["arms"]["certified_pool"]["shortcuts"] for c in cells.values()), 48)
        rendered = io.StringIO()
        gaps.metrics(r, rendered)
        self.assertEqual(rendered.getvalue(), (self.folder / "metrics.tsv").read_text())

    def test_fail_closed(self):
        with self.assertRaisesRegex(ValueError, "rested"):
            gaps.report(self.runs[:1], self.ac)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            gaps.report(self.runs[:1]*2, self.ac)
        run = copy.deepcopy(self.runs[0])
        run[2]["optimal_costs"][0] += 1
        with self.assertRaisesRegex(ValueError, "oracle"):
            gaps.report([run], diagnostic=True)
        run = copy.deepcopy(self.runs[1])
        row = next(r for r in run if r["type"] == "collapse_diagnostic")
        row["bounds"][0][-1] = 0
        with self.assertRaisesRegex(ValueError, "bound"):
            gaps.report([self.runs[0], run], self.ac)
        run = copy.deepcopy(self.runs[1])
        call = next(r["calls"][0] for r in run if r.get("method") == "masked")
        call["screen"]["shifted"] += 1
        with self.assertRaisesRegex(ValueError, "ownership"):
            gaps.report([self.runs[0], run], self.ac)

    def test_masking_needs_both_controls_and_stable_power(self):
        # Artificial timings for the decision rule only.
        runs = copy.deepcopy(self.runs)
        for method, expect in [("length_bypass", False), ("unmasked", True)]:
            for run in runs:
                for row in run:
                    if row.get("method") == method:
                        row["elapsed_ns"] += 10**12
            result = gaps.report(runs, self.ac)
            self.assertEqual(result["decisions"]["mixed"]["masking"], expect)
            self.assertFalse(result["decisions"]["gap_4000_6000"]["masking"])
        interrupted = [wk.load(self.folder / f"control-{k}.jsonl.gz") for k in "abc"]
        result = gaps.report(runs, interrupted)
        self.assertFalse(result["stable_power"])
        self.assertFalse(result["decisions"]["mixed"]["masking"])


if __name__ == "__main__":
    unittest.main()
