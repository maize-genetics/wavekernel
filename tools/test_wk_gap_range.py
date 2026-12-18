"""Locked development inputs, synthetic clocks. No external bases or GPU needed."""
import unittest

import wk_gap_range as gap
from wk_controls import EVIDENCE, load


def fixture():
    archive = load(EVIDENCE / "length-matched-dev.jsonl.gz")
    _, lengths = gap.metadata("development")
    rows = [dict(type="run", schema="wavekernel-gap-range-v1", session=1, traced=False,
                 profile="release", rustc="test", wfa2="2.3.5", arms=gap.ARMS, warmups=2,
                 trials=10, workers=[4, 10], max_pairs=8192, max_bases=40*1024*1024,
                 max_length=14000, current=[6001, 10000], expanded=[4000, 10000]),
            dict(type="setup", workers=1, cold_ns=10)]
    for cell in ("mixed", gap.STRATUM):
        r, = [r for r in archive if r["type"] == "workload" and
              r["work"]["gaps"] == dict(cell=cell, evaluation=False)]
        sizes = lengths[cell]
        rows.append(dict(r, work=cell,
                         current=[i for i, (a, b) in enumerate(sizes) if 6000 < abs(a-b) <= 10000],
                         changed=[i for i, (a, b) in enumerate(sizes) if 4000 <= abs(a-b) <= 6000]))
    for p in (4, 10):
        rows.append(dict(type="setup", workers=p, cold_ns=12))
        for work in gap.WORK:
            for repeat in range(12):
                for pos, arm in enumerate(gap.order(repeat)):
                    rows.append(dict(type="trial", workers=p, work=work, position=pos, policy=arm,
                                     verified=True, trial=None if repeat < 2 else repeat-2,
                                     elapsed_ns=100 if arm == "expanded" else 105))
    return rows


class GapRange(unittest.TestCase):
    def test_inputs_and_trials(self):
        run = fixture()
        _, groups, panels = gap.audit(run, False)
        self.assertEqual(panels["changed"][2], [32, 248, 347, 594, 896, 1098, 1397])
        self.assertEqual(len(groups), 18)
        self.assertTrue(all(len(xs) == 10 for xs in groups.values()))
        for bad in [run[:-1], run[1:], run + run[-1:]]:
            with self.assertRaisesRegex(ValueError, "incomplete"):
                gap.audit(bad, False)
        for i, key, value in [(0, "expanded", [3999, 10000]), (2, "checksum", "bad"),
                              (2, "changed", []), (3, "optimal_costs", run[3]["optimal_costs"][::-1]),
                              (5, "verified", False), (12, "position", 0), (13, "tasks", []),
                              (14, "elapsed_ns", 0)]:
            bad = run.copy()
            bad[i] = dict(run[i], **{key: value})
            with self.subTest(i=i, key=key), self.assertRaises(ValueError):
                gap.audit(bad, False)

    def test_trace_requires_each_original_id_and_cost(self):
        panel = gap.panels(fixture()[2:4])["changed"]
        sizes, costs, ids, _ = panel
        tasks = [dict(id=i, worker=0, query_len=sizes[i][0], candidate_len=sizes[i][1],
                      difference=abs(sizes[i][0]-sizes[i][1]), cost=costs[i],
                      outcome="complete", start_ns=j, finish_ns=j+1) for j, i in enumerate(ids)]
        row = dict(workers=4, elapsed_ns=8, tasks=tasks)
        self.assertEqual(len(gap.trace(row, panel)[0]), 7)
        for key, value in [("id", ids[0]), ("cost", 0), ("worker", 4), ("start_ns", 0)]:
            bad = tasks.copy()
            bad[1] = dict(tasks[1], **{key: value})
            with self.assertRaises(ValueError):
                gap.trace(dict(row, tasks=bad), panel)

    def test_strict_paired_gate(self):
        def comparison(n):
            return gap.paired([106]*n + [105]*(10-n), [100]*10)

        self.assertEqual(gap.verdict([comparison(8), comparison(8)]), "win")
        self.assertEqual(gap.verdict([comparison(10), comparison(7)]), "inconclusive")
        self.assertEqual(gap.verdict([gap.paired([100]*10, [106]*10)]*2), "loss")
        with self.assertRaises(ValueError):
            gap.verdict([comparison(10)])


if __name__ == "__main__":
    unittest.main()
