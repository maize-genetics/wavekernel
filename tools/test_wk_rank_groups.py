import unittest
from copy import deepcopy

import wk_rank_groups as wk


def fixture():
    header, info, truth = wk.inputs()
    yield dict(header, setup_ns=[1, 2, 3], rustc="test")
    for arm in wk.plan():
        n = arm["batch"]
        calls = []
        for base in range(0, len(info), n):
            answers = [dict(query=info[i][0], outcome=truth[arm["method"]][i],
                            ready_ns=1 + i % n if arm["trace"] else None)
                       for i in range(base, base+n)]
            calls.append(dict(elapsed_ns=n*(11-arm["workers"]), answers=answers))
        yield dict(arm, calls=calls)


class Groups(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rows = list(fixture())

    def test_fanout_and_paired_passes(self):
        tables = wk.report(self.rows, 100)
        self.assertEqual(len(tables["timing"]), 36)
        fixed = tables["timing"][-1]
        self.assertEqual((fixed["ties"], fixed["wins_vs_serial"], fixed["speedup_vs_serial"]),
                         (36, 10, 10))
        self.assertEqual(fixed["groups_s"], 1e9)
        for n in [4, 5, 6, 8]:
            fan = [r for r in tables["latency"] if r["stratum"] == f"n={n}"]
            self.assertEqual([r["groups"] for r in fan], [12]*36)
        self.assertEqual(wk.p95(range(1, 11)), 10)

    def test_reject_incomplete_or_different_runs(self):
        for rows in [self.rows[:-1], self.rows + self.rows[1:2],
                     [dict(self.rows[0], metal=True), *self.rows[1:]],
                     [dict(self.rows[0], manifest="changed"), *self.rows[1:]],
                     [self.rows[0], self.rows[2], self.rows[1], *self.rows[3:]]]:
            with self.assertRaises(ValueError):
                wk.report(rows, 100)

    def test_reverify_every_answer_and_clock(self):
        index = next(i for i, r in enumerate(self.rows) if r.get("method") == "fixed")
        for fault in ["ties", "cost", "work", "query", "clock"]:
            rows = self.rows.copy()
            rows[index] = deepcopy(rows[index])
            answer = next(c["answers"][0] for c in rows[index]["calls"]
                          if len(c["answers"][0]["outcome"]["winners"]) > 1)
            out = answer["outcome"]
            if fault == "ties":
                out["winners"].reverse()
            elif fault == "cost":
                out["full_cost"] += 1
            elif fault == "work":
                out["work"]["recovered"] += 1
            elif fault == "query":
                answer["query"] = "other"
            else:
                answer["ready_ns"] = 1
            with self.assertRaises(ValueError):
                wk.report(rows, 100)
        rows = self.rows.copy()
        rows[-1] = deepcopy(rows[-1])
        rows[-1]["calls"][0]["answers"][0]["ready_ns"] = 10**9
        with self.assertRaisesRegex(ValueError, "completion time"):
            wk.report(rows, 100)


if __name__ == "__main__":
    unittest.main()
