"""Replay tests: real locked lengths and costs, synthetic clocks only."""
import unittest

import wk_work_order as order
from wk_controls import EVIDENCE, load


def fixture(diagnostic, excess=False):
    saved = load(EVIDENCE / "length-matched-dev.jsonl.gz")
    panel, = [r for r in saved if r["type"] == "workload" and r["work"]["gaps"]["cell"] == "mixed"]
    sizes = order.metadata("development")[1]["mixed"]
    direct = [i for i, (q, c) in enumerate(sizes) if abs(q-c) >= 288]
    costs = panel["optimal_costs"]
    misses = [i for i, c in enumerate(costs) if c > 288 and i not in direct]
    header = dict(saved[0], mode="work_order", schema="wavekernel-work-order-v1",
                  source="maize_gaps_development_mixed", diagnostic=diagnostic,
                  session=1+diagnostic, engine_workers=dict(single=1, pool=[4, 10], length_bypass=[4, 10]))
    panel = dict(panel, direct=direct)
    if excess:
        header.update(mode="excess", schema="wavekernel-excess-v1")
        panel["target"] = [i for i in direct if abs(sizes[i][0]-sizes[i][1]) > 6000]
    rows = [header, saved[1], panel]
    for work, p, trial, pos, arm in order.plan(diagnostic, excess):
        gpu = work == "mixed" and arm["bypass"]
        ids = panel["target"] if work == "long" else direct
        call = dict(cpu_assigned=2048 if work == "mixed" and not gpu else len(ids),
                    gpu_assigned=1930 if gpu else 0, gpu_completed=1908 if gpu else 0,
                    recovered=22 if gpu else 0, cpu_ns=120, elapsed_ns=180, overlap_ns=0,
                    drain_ns=0, retry_ns=0, grouping_ns=0, copy_ns=0, restore_ns=0,
                    stages=[dict(limit=288, submitted=1930, misses=22, dispatch_ns=8)] if gpu else [],
                    recovery_ns=4 if gpu else 0)
        row = dict(type="trial", work=work, workers=p, trial=trial, position=pos, arm=arm,
                   call=call, elapsed_ns=200 if arm["excess" if excess else "descending"] else 210,
                   checksum=panel["checksum"], verified=True, raw_miss_ids=misses if gpu else [])
        if arm["traced"]:
            row["tasks"] = [
                dict(id=i, input_index=i if work == "mixed" else j,
                     query_len=sizes[i][0], candidate_len=sizes[i][1], worker=j % p,
                     difference=abs(sizes[i][0]-sizes[i][1]), cost=costs[i], outcome="complete",
                     start_ns=j//p*4, finish_ns=j//p*4+4) for j, i in enumerate(ids)]
        rows.append(row)
    return rows + [saved[-1]]


class WorkOrder(unittest.TestCase):
    def test_excess_policy_and_target_are_locked(self):
        plain, traced = fixture(False, True), fixture(True, True)
        tables = order.report(plain, traced, [100, 200], excess=True)
        self.assertEqual(len(tables["timing"]), 16)
        self.assertEqual(len(tables["target"]), 35*3*2*2)
        self.assertEqual(len(tables["routes"]), 4)
        self.assertTrue(all(r["pool_over_bypass"] == 1 for r in tables["routes"]))
        self.assertEqual({r["scorer"] for r in tables["timing"]}, {"wfa2", "excess"})
        self.assertEqual([r["pairs"] for r in tables["bins"] if r["work"] == "long"], [35]*4)
        with self.assertRaisesRegex(ValueError, "configuration"):
            order.audit(plain, False)
        plain[2]["target"].reverse()
        with self.assertRaisesRegex(ValueError, "wrong excess subset"):
            order.audit(plain, False, excess=True)
        traced[4]["tasks"][0]["cost"] += 1
        with self.assertRaisesRegex(ValueError, "wrong traced input"):
            order.audit(traced, True, excess=True)

    def test_reduction(self):
        tables = order.report(fixture(False), fixture(True), [100, 200])
        self.assertEqual(len(tables["timing"]), 16)
        self.assertTrue(all(r["wins"] == 0 for r in tables["timing"]))  # exactly 1.05
        self.assertEqual([r["pairs"] for r in tables["bins"][:4]], [49, 27, 7, 35])
        self.assertEqual(tables["phases"][0]["reference_ms"], 118/1e6)
        self.assertEqual(tables["phases"][0]["trace_delta_pct"], 0)
        self.assertEqual(len(tables["workers"]), 560)

    def test_missing_unverified_or_misrouted(self):
        run = fixture(False)
        with self.assertRaisesRegex(ValueError, "missing"):
            order.audit(run[:-1], False)
        for i, key, value in [(0, "parity_verified", False), (2, "checksum", "changed"),
                              (3, "verified", False), (4, "position", 2),
                              (3, "raw_miss_ids", [47])]:
            bad = run.copy()
            bad[i] = dict(run[i], **{key: value})
            with self.assertRaises(ValueError):
                order.audit(bad, False)
        run[3]["call"]["gpu_completed"] = 118
        with self.assertRaisesRegex(ValueError, "unsupported GPU"):
            order.audit(run, False)

    def test_trace_integrity(self):
        run = fixture(True)
        tasks = run[4]["tasks"]
        for key, value in (("id", tasks[0]["id"]), ("worker", 4), ("cost", 0),
                           ("input_index", 3), ("start_ns", 0), ("finish_ns", 181)):
            saved = tasks[4][key]
            tasks[4][key] = value
            with self.assertRaises(ValueError):
                order.audit(run, True)
            tasks[4][key] = saved

    def test_mixed_build_and_false_diagnostic(self):
        plain, diagnostic = fixture(False), fixture(True)
        diagnostic[0]["binary_sha256"] = "a" * 64
        with self.assertRaisesRegex(ValueError, "different builds"):
            order.report(plain, diagnostic, [100, 200])
        with self.assertRaisesRegex(ValueError, "configuration"):
            order.audit(plain, True)


if __name__ == "__main__":
    unittest.main()
