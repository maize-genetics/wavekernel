"""P3 replay checks using archived development inputs and synthetic host clocks."""
import copy
import unittest

import test_wk_overlap
import test_wk29_overlap
from wk29_overlap import EMPTY_SCREEN
import wk_excess_overlap as wk


def fixture(inputs):
    header, before, *_, after = test_wk29_overlap.fixture()
    header.update(mode="excess_overlap", source="maize_gaps_development_mixed_and_synthetic",
                  plan=[w["work"] for w in inputs.values()], methods=wk.METHODS, rested=False)
    clocks = {(t["checksum"], t["method"]): t for t in test_wk_overlap.fixture()
              if t["type"] == "trial"}
    rows = [header, before]
    for name, w in inputs.items():
        rows.append(copy.deepcopy(w))
        routes = wk.routes(name, w["optimal_costs"])
        for trial in range(10):
            for pos, m in enumerate(wk.order(trial, wk.METHODS)):
                route, _, misses, attempts = routes[m]
                t = copy.deepcopy(clocks[w["checksum"], route])
                t.update(method=m, trial=trial, position=pos, raw_miss_ids=misses)
                c = t["calls"][0]
                c["buckets"] = [0]*4
                if route.startswith("length_"):
                    c["screen"] = EMPTY_SCREEN
                if route == "pool":
                    c.update(grouping_ns=0, copy_ns=0, restore_ns=0)
                if attempts is not None:
                    c["excess_attempts"] = dict(excess=attempts, restarts=0)
                rows.append(t)
    return rows + [after]


class ExcessOverlap(unittest.TestCase):
    def setUp(self):
        self.inputs = wk.panels()
        self.rows = fixture(self.inputs)

    def test_paired_clocks_and_ownership(self):
        cells = wk.audit(self.rows, self.inputs)
        mixed = cells["mixed"]
        for method, count in (("excess_concurrent", 35), ("crossover_concurrent", 53)):
            a = mixed[method]
            self.assertEqual([a[k] for k in ("direct", "submitted", "completed", "recovered", "excess")],
                             [118, 1930, 1908, 22, count])
            self.assertEqual(a["ideal_sequential_overlap"]["median_ms"], 160/1e6)
            self.assertEqual(a["phases"]["exposed_thread_ms"], 10/1e6)
            self.assertEqual(a["vs"]["crossover_pool"]["wins"], 10)
        self.assertFalse(cells["2kb_5pct"]["crossover_concurrent"]["eligible"])
        self.assertTrue(cells["2kb_5pct"]["concurrent"]["eligible"])

    def test_reject_incomplete_or_changed_evidence(self):
        with self.assertRaisesRegex(ValueError, "missing"):
            wk.audit(self.rows[:-1], self.inputs)
        t = next(t for t in self.rows if t.get("method") == "crossover_concurrent")
        for row, key, value in [(self.rows[2], "checksum", "changed"),
                                (self.rows[2], "optimal_costs", []),
                                (t, "raw_miss_ids", t["raw_miss_ids"][::-1]),
                                (t, "position", 0), (t, "verified", False),
                                (t["calls"][0], "recovered", 23),
                                (t["calls"][0], "overlap_ns", 0),
                                (t["calls"][0]["excess_attempts"], "excess", 35)]:
            original = row[key]
            row[key] = value
            with self.assertRaises(ValueError, msg=key):
                wk.audit(self.rows, self.inputs)
            row[key] = original


if __name__ == "__main__":
    unittest.main()
