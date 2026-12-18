import unittest
from copy import deepcopy

import wk_rank_metal as wk


def fixture():
    base, info, truth = wk.inputs()
    refs = base["references"]
    yield dict(base, schema="wk-rank-metal-v1", backend="Metal", adapter="Apple M5",
               lanes=64, pairs_per_group=1, extension="two_bit", wgpu="31.0.1",
               rustc="test", setup_ns=1, metal=True)
    expected = wk.attempts(refs, info, 48)[0]
    for t in range(10):
        for flat in wk.order([False, True], t):
            phases = {k+"_ns": 1 for k in wk.PHASES}
            phases.update(dispatches=1 if flat else 48, gpu_compute_ns=None, invalid_timestamp_count=0)
            yield dict(type="dispatch", trial=t, flat=flat, phases=phases,
                       elapsed_ns=10 if flat else 20, raw=expected)
    yield dict(type="gate", material=True)
    yield dict(type="setup", workers=wk.WORKERS, batches=wk.BATCHES, cpu_ns=[1, 1, 1], ranker_ns=1)
    answers = [dict(query=q, outcome=o, ready_ns=None) for (q, *_), o in zip(info, truth["fixed"])]
    for size in wk.BATCHES:
        for t in range(10):
            for pos, (m, w) in enumerate(wk.order(wk.ARMS, t)):
                raw = [] if m == "fixed" else wk.attempts(refs, info, 1 if m == "per_query" else size)
                calls = [dict(elapsed_ns=10 if m == "batched" else 20, answers=answers[i:i+size])
                         for i in range(0, len(info), size)]
                yield dict(type="ranking", batch=size, trial=t, position=pos, method=m,
                           workers=w, calls=calls, raw=raw)


class MetalGroups(unittest.TestCase):
    def setUp(self):
        self.rows = list(fixture())

    def replay(self):
        return wk.report(self.rows, 100, dict(chip="Apple M5"))

    def test_verified_controls_and_counts(self):
        tables = self.replay()
        self.assertEqual(len(tables["timing"]), 20)
        last = tables["timing"][-1]
        self.assertEqual((last["gpu_calls"], last["gpu_completed"], last["misses"]), (1, 158, 62))
        self.assertEqual(last["wins_vs_fixed_10"], 10)
        self.assertEqual(len(tables["fanout"]), 80)

    def test_reject_bad_gate_and_unsupported_compute(self):
        self.rows[1]["phases"]["gpu_compute_ns"] = 10
        with self.assertRaisesRegex(ValueError, "phases"):
            self.replay()
        self.rows[1]["phases"]["gpu_compute_ns"] = None
        for row in self.rows[1:21]:
            row["elapsed_ns"] = 20
        with self.assertRaisesRegex(ValueError, "gate"):
            self.replay()
        self.rows[21]["material"] = False
        with self.assertRaisesRegex(ValueError, "extra"):
            self.replay()
        self.rows = self.rows[:22]
        self.assertNotIn("timing", self.replay())

    def test_reject_wrong_raw_boundaries_or_answers(self):
        idx = next(i for i, r in enumerate(self.rows)
                   if r.get("method") == "batched" and r["batch"] == 4)
        original = self.rows[idx]
        for fault in ["miss", "boundary", "tie", "work"]:
            row = self.rows[idx] = deepcopy(original)
            if fault == "miss":
                row["raw"][0][0] = None
            elif fault == "boundary":
                row["raw"][1].insert(0, row["raw"][0].pop())
            elif fault == "tie":
                row["calls"][0]["answers"][0]["outcome"]["winners"].clear()
            else:
                row["calls"][0]["answers"][0]["outcome"]["work"]["recovered"] += 1
            with self.assertRaises(ValueError):
                self.replay()
        self.rows[idx] = original
        self.rows.pop()
        with self.assertRaisesRegex(ValueError, "coverage"):
            self.replay()


if __name__ == "__main__":
    unittest.main()
