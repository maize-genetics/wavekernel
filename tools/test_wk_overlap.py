"""P2 audit tests with frozen inputs and synthetic clocks, no hardware."""
import unittest

import wk_overlap as wk


def fixture():
    archive = wk.pilot("hybrid")
    cells = wk.workloads()
    header = dict(archive[0], mode="overlap", methods=wk.METHODS, revision="test",
                  source="maize_gaps_and_wk24_development_and_synthetic",
                  plan=[w["work"] for _, w, _ in cells],
                  engine_workers=dict(archive[0]["engine_workers"], metal_recovery=10))
    rows = [header, archive[1]]
    for _, w, bypass in cells:
        rows.append(w)
        counts = {m: wk.ownership(m, w["optimal_costs"], bypass) for m in wk.METHODS}
        for trial in range(10):
            i = trial//2
            order = wk.METHODS[i:] + wk.METHODS[:i]
            for pos, m in enumerate(order[::-1] if trial % 2 else order):
                cpu, gpu, misses = counts[m]
                both = bool(cpu and gpu)
                parallel = both and m.endswith("concurrent")
                dispatch = [20, 60] if parallel or not cpu else [110, 150]
                intervals = dict(cpu=[10, 110] if cpu else None, dispatch=dispatch if gpu else None,
                                 scope=[5, 115] if parallel else None)
                call = dict(cpu_assigned=cpu, gpu_assigned=gpu, recovered=misses,
                            cpu_ns=100 if cpu else 0, intervals=intervals,
                            overlap_ns=40 if parallel else 0, drain_ns=50 if parallel else 40 if both else 0,
                            stages=[dict(limit=288, submitted=gpu, misses=misses, dispatch_ns=40)] if gpu else [],
                            grouping_ns=1, copy_ns=1, recovery_ns=5 if misses else 0,
                            restore_ns=2, retry_ns=0, elapsed_ns=130 if parallel else 180)
                rows.append(dict(type="trial", trial=trial, position=pos, method=m, verified=True,
                                 checksum=w["checksum"], calls=[call], elapsed_ns=140 if parallel else 200))
    return rows + [archive[-1]]


class Overlap(unittest.TestCase):
    def test_paired_savings_and_exposed_time(self):
        result = wk.report(fixture(), 1024)
        self.assertEqual(len(result["timing"]), 84)
        self.assertEqual(len(result["splits"]), 24)
        length = result["splits"][-1]
        self.assertEqual(length["predicted_ratio"], 1.25)
        self.assertEqual(length["measured_ratio"], 200/140)
        self.assertEqual(length["wins"], 10)
        self.assertFalse(result["splits"][1]["two_owners"])
        mixed = result["timing"][-1]
        self.assertEqual([mixed[k] for k in ("direct", "submitted", "completed", "recovered")],
                         [118, 1930, 1908, 22])
        self.assertEqual(mixed["exposed_thread_ms"], 10/1e6)

    def test_reject_changed_evidence(self):
        rows = fixture()
        with self.assertRaisesRegex(ValueError, "missing"):
            wk.report(rows[:-1], 1024)
        for i, k, value in [(0, "parity_verified", False), (2, "checksum", "changed"),
                            (3, "verified", False), (3, "position", 1)]:
            bad = rows.copy()
            bad[i] = dict(rows[i], **{k: value})
            with self.assertRaises(ValueError):
                wk.report(bad, 1024)
        call = next(r["calls"][0] for r in rows if r.get("method") == "length_concurrent"
                    and r["calls"][0]["recovered"] == 22)
        for changes in [dict(overlap_ns=0), dict(drain_ns=1), dict(gpu_completed=1930),
                        dict(intervals=dict(call["intervals"], scope=None)), dict(recovered=0),
                        dict(stages=[dict(call["stages"][0], misses=0)])]:
            original = call.copy()
            call.update(changes)
            with self.assertRaises(ValueError):
                wk.report(rows, 1024)
            call.clear()
            call.update(original)


if __name__ == "__main__":
    unittest.main()
