"""Synthetic clocks only. WK29_REGENERATE=1 also checks real CPU-only oracle pins."""
import copy
import hashlib
import json
import os
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch

import wk29_overlap as wk


def workloads():
    """Small deterministic cost patterns exercise ties, misses and recoveries."""
    for name, work in wk.PLAN.items():
        costs = [20] * wk.N
        if name == "2kb_13pct":
            costs = [288, 289, 300, 280] * (wk.N//4)
        if name == "synthetic_gaps":
            costs[::16] = [449] * 512
        yield dict(type="workload", work=copy.deepcopy(work), checksum=wk.CHECKSUMS[name],
                   optimal_costs=costs)


def oracle_pins(panels):
    return {name: hashlib.sha256(wk.canonical(w["optimal_costs"]).encode()).hexdigest()
            for name, w in zip(wk.PLAN, panels)}


def fixture(panels=None):
    """Use oracle_pins(workloads()) in a test-only patch for the default mock panels."""
    panels = list(workloads() if panels is None else panels)
    h = dict(type="run", schema="wavekernel-adaptive-v1", mode="overlap_confirmation",
             source="synthetic", mock=False, parity_verified=True, rested=True,
             workers=10, trials=10, warmups=2, timing="paired_host_end_to_end",
             methods=wk.METHODS.copy(), plan=[w["work"] for w in panels], limits=[288],
             engine_workers=dict(single=1, pool=10, metal_recovery=10, split_shared_pool=10),
             max_pairs=8192, max_bases=40*2**20, encoding="two_bit", lanes=64, pairs_per_workgroup=1,
             workgroup_storage_bytes={"288": 16256}, device_limits=dict(max_compute_workgroup_storage_size=32768),
             backend="Metal", adapter="Apple M5", chip="Apple M5", memory_bytes=24*2**30,
             os="test", host_label="fixture", binary_sha256="a"*64, revision="b"*40, modified="",
             build=dict(profile="release", gpu=True, wfa2=True, maize=True),
             versions={"biodiff-wfa2-sys": "2.3.5", "wgpu": "test", "rustc": "test"},
             session=1, cold_ns=dict(single=10, pool=20, recovery=30, metal_288=40))
    obs = dict(type="telemetry", condition="ordinary", power_source="AC", power_settings="test")
    rows = [h, dict(obs, point="before")]
    for w in panels:
        rows.append(w)
        costs = w["optimal_costs"]
        split = {
            "single": [], "pool": [], "metal": range(wk.N),
            "sequential": range(4096, wk.N), "concurrent": range(4096, wk.N),
        }
        gaps = w["work"][wk.MODE]["insertion"]
        split["length_bypass"] = split["length_concurrent"] = [
            i for i in range(wk.N) if not gaps or i % 16]
        raw = {m: [i for i in indices if costs[i] > 288] for m, indices in split.items()}
        for trial in range(10):
            i = trial//2
            order = wk.METHODS[i:] + wk.METHODS[:i]
            for pos, m in enumerate(order[::-1] if trial % 2 else order):
                gpu, recovered = len(split[m]), len(raw[m])
                cpu = wk.N - gpu
                both = bool(cpu and gpu)
                parallel = both and m.endswith("concurrent")
                dispatch = [110, 150] if both and not parallel else [20, 60]
                spans = dict(cpu=[10, 110] if cpu else None, dispatch=dispatch if gpu else None,
                             scope=[5, 115] if parallel else None)
                stage = dict(limit=288, submitted=gpu, misses=recovered, dispatch_ns=40)
                c = dict(cpu_assigned=cpu, gpu_assigned=gpu, recovered=recovered, buckets=[0]*4,
                         stages=[stage] if gpu else [], intervals=spans, cpu_ns=100 if cpu else 0,
                         grouping_ns=int(bool(gpu)), copy_ns=int(bool(gpu)), retry_ns=0,
                         recovery_ns=5 if recovered else 0, restore_ns=2 if gpu else 0,
                         overlap_ns=40 if parallel else 0, drain_ns=50 if parallel else 40 if both else 0,
                         elapsed_ns=180 if both and not parallel else 130)
                if m.startswith("length_"):
                    c["screen"] = wk.EMPTY_SCREEN.copy()
                rows.append(dict(type="trial", trial=trial, position=pos, method=m, verified=True,
                                 checksum=w["checksum"], raw_miss_ids=raw[m], calls=[c],
                                 elapsed_ns=140 if m.endswith("concurrent") else 200))
    return rows + [dict(obs, point="after")]


class OverlapConfirmation(unittest.TestCase):
    def setUp(self):
        panels = list(workloads())
        self.rows = fixture(panels)
        pins = patch.dict(wk.ORACLES, oracle_pins(panels))
        pins.start()
        self.addCleanup(pins.stop)

    def test_no_claim_for_no_spawn_even_with_ten_wins(self):
        cells = json.loads(json.dumps(wk.audit(self.rows)))["cells"]
        self.assertEqual(list(cells), ["2kb_1pct", "2kb_5pct", "2kb_13pct", "synthetic_gaps"])
        for name, cell in cells.items():
            self.assertEqual(cell["required"], dict(
                concurrent=["sequential", "single", "pool", "metal"],
                length_concurrent=["length_bypass", "single", "pool", "metal"]))
            for candidate, controls in cell["required"].items():
                arm = cell["arms"][candidate]
                eligible = candidate == "concurrent" or name == "synthetic_gaps"
                self.assertEqual(arm["two_owners"], eligible)
                self.assertEqual(arm["eligible"], eligible)
                for m in controls:
                    self.assertEqual(arm["vs"][m]["wins"], 10)
                    self.assertEqual(arm["vs"][m]["eligible"], eligible)
        gap = cells["synthetic_gaps"]["arms"]
        self.assertEqual(gap["length_concurrent"]["gpu_completed"], 7680)
        self.assertEqual(gap["concurrent"]["recovered"], 256)
        self.assertEqual(gap["concurrent"]["median_call"]["exposed_thread_ns"], 10)
        self.assertEqual(cells["2kb_13pct"]["arms"]["concurrent"]["gpu_completed"], 2048)

    def test_all_recovery_is_not_a_gpu_win(self):
        panels = list(workloads())
        panels[2]["optimal_costs"] = [289]*wk.N
        with patch.dict(wk.ORACLES, oracle_pins(panels)):
            arms = wk.audit(fixture(panels))["cells"]["2kb_13pct"]["arms"]
        self.assertTrue(arms["concurrent"]["two_owners"])
        self.assertEqual(arms["concurrent"]["gpu_completed"], 0)
        self.assertFalse(arms["concurrent"]["vs"]["pool"]["eligible"])
        self.assertFalse(arms["pool"]["vs"]["metal"]["eligible"])

    def test_outer_clock_strict_boundary_and_outlier(self):
        observations = [199]*7 + [200, 200, 9999]
        for row in self.rows:
            if row.get("method") == "pool":
                row["elapsed_ns"] = 210
            if row.get("method") == "concurrent":
                row["elapsed_ns"] = observations[row["trial"]]
        a = wk.audit(self.rows)["cells"]["2kb_5pct"]["arms"]["concurrent"]
        self.assertEqual((a["vs"]["pool"]["wins"], a["vs"]["pool"]["losses"]), (7, 1))
        self.assertEqual((a["ns"]["median"], a["max_ns"], a["p95_ns"]), (199, 9999, 9999))

    def test_missing_and_tampered_rows(self):
        with self.assertRaisesRegex(ValueError, "missing"):
            wk.audit(self.rows[1:])
        for i, key, value in [
            (0, "mode", "overlap"), (0, "source", "development"), (0, "rested", False),
            (0, "mock", True), (0, "warmups", 1), (0, "plan", self.rows[0]["plan"][::-1]),
            (0, "cold_ns", {}), (1, "point", "after"), (-1, "condition", "sustained"),
            (2, "checksum", "changed"), (2, "optimal_costs", [19]*8192),
            (144, "optimal_costs", self.rows[144]["optimal_costs"][::-1]),
            (3, "position", 2), (4, "verified", False), (5, "error", "device"),
            (5, "tasks", []), (5, "elapsed_ns", 1), (5, "calls", []),
            (5, "raw_miss_ids", [0]), (6, "trial", False), (6, "method", "concurrent"),
        ]:
            rows = self.rows.copy()
            rows[i] = dict(rows[i], **{key: value})
            with self.subTest(i=i, k=key), self.assertRaises(ValueError):
                wk.audit(rows)

    def test_wrong_partition_recovery_and_intervals(self):
        row = next(t for t in self.rows if t.get("method") == "concurrent" and t["raw_miss_ids"])
        call = row["calls"][0]
        for changes in [dict(cpu_assigned=4095, gpu_assigned=4097), dict(recovered=0),
                        dict(gpu_completed=4096), dict(recovery_ns=0), dict(overlap_ns=0),
                        dict(drain_ns=1), dict(intervals=dict(call["intervals"], scope=None)),
                        dict(grouping_ns=6), dict(restore_ns=11), dict(retry_ns=1),
                        dict(stages=[dict(call["stages"][0], misses=1)])]:
            row["calls"] = [dict(call, **changes)]
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                wk.audit(self.rows)
        row["calls"] = [call]
        row["raw_miss_ids"] = row["raw_miss_ids"][::-1]
        with self.assertRaisesRegex(ValueError, "raw misses"):
            wk.audit(self.rows)


@unittest.skipUnless(os.getenv("WK29_REGENERATE") == "1", "opt-in inline WFA2 oracle regeneration")
class Oracle(unittest.TestCase):
    def test_rust_plan_inputs_and_ordered_costs(self):
        out = subprocess.check_output(
            ["cargo", "test", "--locked", "--offline", "--release", "--lib", "--features", "wfa2",
             "overlap_confirmation_oracles", "--", "--ignored", "--nocapture"],
            cwd=Path(__file__).resolve().parents[1], text=True)
        panels = [json.loads(line) for line in out.splitlines() if line.startswith("{")]
        self.assertEqual(oracle_pins(panels), wk.ORACLES)
        self.assertEqual(list(wk.audit(fixture(panels))["cells"]), list(wk.PLAN))


if __name__ == "__main__":
    unittest.main()
