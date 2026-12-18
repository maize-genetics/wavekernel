"""Test P2B replay using development lengths and scores with synthetic clocks."""
import unittest

import wk_gap_crossover as cross
from wk_controls import EVIDENCE, load
from wk_gap_range import order


def fixture():
    archive = load(EVIDENCE / "length-matched-dev.jsonl.gz")
    mixed, = [r for r in archive if r["type"] == "workload" and r["work"]["gaps"]["cell"] == "mixed"]
    pairs = cross.metadata("development")[1]["mixed"]
    synth = [[m, m+d] for m, d, _ in cross.CASES]
    rows = [dict(type="run", schema="wavekernel-gap-crossover-v1", session=1, traced=False,
                 profile="release", rustc="test", wfa2="2.3.5", arms=list(cross.RULES.values()),
                 warmups=2, trials=10, workers=[4, 10], max_pairs=8192, max_bases=40*1024*1024,
                 max_length=14000, max_difference=10000),
            dict(type="setup", workers=1, cold_ns=10),
            dict(mixed, work="mixed", lengths=[list(pair) for pair in pairs]),
            dict(mixed, work="swapped", checksum=cross.SWAPPED, lengths=[[b, a] for a, b in pairs]),
            dict(type="workload", work="synthetic", checksum=cross.SYNTHETIC,
                 lengths=[x for pair in synth for x in (pair, pair[::-1])],
                 optimal_costs=[c for _, _, c in cross.CASES for _ in range(2)])]
    panels = cross.panels(rows[2:])
    for p in (4, 10):
        rows.append(dict(type="setup", workers=p, cold_ns=10))
        for work in cross.WORK:
            counts = cross.attempts(panels[work])
            for repeat in range(12):
                for pos, arm in enumerate(order(repeat, list(cross.RULES))):
                    rows.append(dict(type="trial", workers=p, work=work, position=pos,
                                     policy=cross.RULES[arm], verified=True, attempts=counts[arm],
                                     trial=None if repeat < 2 else repeat-2, elapsed_ns=100))
    return rows


class Crossover(unittest.TestCase):
    def test_adjacent_policies_and_recovery(self):
        _, groups, panels = cross.audit(fixture(), False)
        self.assertEqual(len(groups), 42)
        for work in ("mixed", "swapped"):
            counts = list(cross.attempts(panels[work]).values())
            self.assertEqual([c["excess"] for c in counts], [35, 42, 53, 69, 69, 69, 69])
            self.assertEqual([c["restarts"] for c in counts], [0, 0, 0, 0, 13, 7, 4])
        # A gain over the frozen arm cannot hide regression vs the preceding step.
        times = {a: [t]*10 for a, t in zip(cross.RULES, [200, 150, 100, 120, 110, 110, 110])}
        result = cross.timing(times, 2048)
        self.assertEqual(result["1000"]["vs"]["6001"]["wins"], 10)
        self.assertEqual(result["1000"]["vs"]["2000"]["losses"], 10)
        self.assertEqual(result["cap64"]["vs"]["1000"]["wins"], 10)

    def test_missing_work_changed_inputs_and_hidden_restarts(self):
        run = fixture()
        with self.assertRaisesRegex(ValueError, "incomplete"):
            cross.audit(run[:-1], False)
        for i, key, value in [(2, "checksum", "bad"), (3, "lengths", run[2]["lengths"]),
                              (4, "optimal_costs", []), (6, "verified", False),
                              (10, "attempts", dict(excess=69, restarts=0)),
                              (22, "policy", cross.RULES["6001"]), (23, "tasks", [])]:
            bad = run.copy()
            bad[i] = dict(run[i], **{key: value})
            with self.subTest(i=i, key=key), self.assertRaises(ValueError):
                cross.audit(bad, False)

    def test_inclusive_cap_and_unchanged_control_ranges(self):
        lengths = [(512, 1512)]*3 + [(512, 4512), (512, 1511), (12501, 14001)]
        for cap in (64, 128, 256):
            costs = [1000+cap+i for i in (-1, 0, 1)] + [4300, 1300, 1800]
            counts = cross.attempts((lengths, costs, range(6), []))
            self.assertEqual(counts[f"cap{cap}"], dict(excess=4, restarts=1))


if __name__ == "__main__":
    unittest.main()
