"""Replay frozen inputs and test gates without opening WK24 final groups."""
import copy
import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import wk29
import wk29_panel
import wk29_series as launcher
import wk_excess as excess
from wk_controls import EVIDENCE, ROOT, load


CHECK = EVIDENCE / "WK29-check.jsonl.gz"
P5 = EVIDENCE / "WK29-selective-check.jsonl.gz"


def gap_fixture():
    """Real frozen lengths and costs, fabricated clocks and counters for replay tests."""
    pilot = load(EVIDENCE / "WK29-excess-pilot.jsonl.gz")
    panels = load(EVIDENCE / "WK29-gap-oracles.jsonl.gz")
    _, lengths = wk29_panel.metadata()
    header = dict(pilot[0], mode="excess_confirmation", source="wk29_gaps_confirmation",
                  plan=[p["work"] for p in panels])
    yield header
    yield pilot[1]
    for p in panels:
        sizes = lengths[p["work"]["confirmation"]]
        direct = {i for i, (a, b) in enumerate(sizes) if abs(a-b) >= 288}
        target = [i for i, (a, b) in enumerate(sizes) if 6001 <= abs(a-b) <= 10000 and max(a, b) <= 14000]
        yield dict(p, type="workload", target=target)
        for t in pilot[3:-1]:
            m = t["method"]
            sent = [i for i in range(len(sizes)) if m.startswith("metal")
                    or "bypass" in m and i not in direct]
            ids = [i for i in sent if p["optimal_costs"][i] > 288]
            c = dict(t["calls"][0], cpu_assigned=len(sizes)-len(sent), gpu_assigned=len(sent),
                     recovered=len(ids), recovery_ns=int(bool(ids)), stages=[])
            if sent:
                c["stages"] = [dict(limit=288, submitted=len(sent), misses=len(ids), dispatch_ns=1)]
            if "gpu_completed" in c:
                c["gpu_completed"] = len(sent)-len(ids)
            yield dict(t, calls=[c], raw_miss_ids=ids, checksum=p["checksum"])
    yield pilot[-1]


class WK29(unittest.TestCase):
    def test_diagnostic_cannot_become_confirmation(self):
        self.assertEqual(launcher.sha(CHECK),
                         "48f53e3fc0669b1c83c7067080136e3271ce8fc1826b5c01f9fa05b51829d59b")
        self.assertEqual(excess.peak_rss(CHECK), 190726144)
        run = load(CHECK)
        result = wk29.audit(run, True)
        self.assertNotIn("decisions", result)
        self.assertEqual(len(result["synthetic"]["cells"]), 4)
        fanout = result["ranking"]["cells"]["batch_24"]["fanout"]
        self.assertEqual([x["fixed"]["groups"] for x in fanout.values()], [12]*4)
        with self.assertRaisesRegex(ValueError, "blocks"):
            wk29.audit(run)
        for field, value in (("session", 1), ("rested", True), ("revision", "b"*40),
                             ("parity_verified", False), ("binary_sha256", "a"*64)):
            bad = [dict(run[0], **{field: value}), *run[1:]]
            with self.assertRaisesRegex(ValueError, "mixed session"):
                wk29.blocks(bad, True)

    def test_published_selective_regression(self):
        self.assertEqual(launcher.sha(P5),
                         "21e2bfae762aa2895c1bdf6674bdad28ec07f86ca206e0d11208f5da2fc4daaf")
        self.assertEqual(launcher.sha(EVIDENCE/"WK29-selective-check.log.gz"),
                         "c093411c97235e257f92e331721ae59efea15c2f57014e5f79b9e493e51d08ae")
        self.assertEqual(excess.peak_rss(P5), 100794368)
        run = load(P5)
        self.assertIs(run[0]["rested"], False)
        self.assertEqual(run[0]["binary_sha256"], load(CHECK)[0]["binary_sha256"])
        result = wk29.screens(run)
        self.assertEqual(len(result["cells"]), 9)
        self.assertEqual(len(result["rows"]), 180)
        trial = next(r for r in run if r.get("raw_miss_ids"))
        trial["raw_miss_ids"][0] = -1
        with self.assertRaisesRegex(ValueError, "P5 raw misses"):
            wk29.screens(run)

    def test_independent_cells_and_no_gpu_claim(self):
        run = list(gap_fixture())
        cells = excess.confirmation(run)["cells"]
        self.assertEqual([len(c["high_excess_ids"]) for c in cells.values()], [7, 1])
        self.assertEqual(cells["mixed"]["arms"]["excess_pool"]["excess_pairs"], 34)
        gap = cells["gap_6001_10000"]["arms"]
        self.assertEqual(gap["metal"]["recovered"], 64)
        self.assertEqual(gap["excess_bypass"]["gpu"], 0)
        self.assertFalse(gap["excess_bypass"]["eligible"])
        self.assertEqual(wk29.decide(cells, cells, True)["gap_6001_10000"]["excess_bypass"]["outcome"],
                         "untested")
        run[2]["optimal_costs"][0] += 1
        with self.assertRaisesRegex(ValueError, "oracle"):
            excess.confirmation(run)

    def test_per_round_gates_and_regressions(self):
        a = excess.confirmation(list(gap_fixture()))["cells"]
        b = copy.deepcopy(a)
        self.assertEqual(wk29.decide(a, b, True)["mixed"]["excess_pool"]["outcome"], "win")
        self.assertEqual(wk29.decide(a, b, False)["mixed"]["excess_pool"]["outcome"], "untested")
        b["mixed"]["arms"]["excess_pool"]["vs"]["pool"]["wins"] = 7
        decisions = wk29.decide(a, b, True)
        self.assertEqual(decisions["mixed"]["excess_pool"]["outcome"], "inconclusive")
        self.assertEqual(decisions["mixed"]["excess_bypass"]["outcome"], "loss")
        self.assertIsNotNone(wk29.extrema(a, b, decisions)["worst_repeatable_regression"])

    def test_operator_attestation_required(self):
        with patch.dict(os.environ, {"WK_RESTED": "0"}), patch("subprocess.run") as run:
            with self.assertRaisesRegex(ValueError, "operator"):
                launcher.launch(Path("unused"), "control-a")
            run.assert_not_called()

    def test_two_round_replay_with_development_stand_in(self):
        # Test-only envelope: no actual rested WK29 series. Use the archived
        # development answers instead of opening the reserved manifest.
        controls = [load(ROOT/"prescreen"/f"ac-{letter}.jsonl.gz") for letter in "abc"]
        host, obs = controls[0][:2]
        rank, synth = wk29.blocks(load(CHECK), diagnostic=True)
        development = wk29.wk29_rank.audit(rank[2:-1], confirmation=False)
        rank[0]["source"] = "wk24_confirmation"
        regression = load(EVIDENCE/"WK29-excess-pilot.jsonl.gz")
        p5 = load(P5)
        parts = [rank, synth, list(gap_fixture()), regression, p5]
        for part in parts:
            part[0].update(rested=True, wk29="confirmation", revision=rank[0]["revision"],
                           modified=rank[0]["modified"], binary_sha256=host["binary_sha256"])
            for point in (part[1], part[-1]):
                point.update(power_source=obs["power_source"], power_settings=obs["power_settings"])
        runs = []
        for i in (1, 2):
            session = controls[-1][0]["session"]+i*500*10**9
            runs.append([dict(r, session=session) if r["type"] == "run" else r
                         for part in parts for r in part])
        with patch.object(wk29.wk29_rank, "audit", return_value=development):
            result = wk29.series(controls, runs, [100]*5)
            json.dumps(result, allow_nan=False)
            self.assertEqual(len(result["decisions"]), 5)
            self.assertEqual(len(result["decisions"]["selective"]), 9)
            self.assertNotIn("oracle_misses", result["decisions"]["selective"]["mixed"])
            self.assertEqual(result["decisions"]["independent"]["gap_6001_10000"]
                             ["excess_bypass"]["outcome"], "untested")
            runs[0][-1]["power_settings"] = None
            disabled = wk29.series(controls, runs, [100]*5)
            self.assertFalse(disabled["stable_power"])
            self.assertTrue(all(row["outcome"] == "untested"
                                for block in disabled["decisions"].values()
                                for cell in block.values() for row in cell.values()))

    def test_receipts_require_idle_interval_and_unchanged_logs(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            name = "control-a"
            plan = dict(prepared_ns=1, binary_sha256="a"*64, host="test", machine={})
            launcher.save(out/"plan.json", plan)
            start = launcher.REST_NS + 1
            raw, log = out/"control-a.jsonl", out/"control-a.log"
            raw.write_text(json.dumps(dict(mode="metal_variance", session=start+1, rested=True,
                                           binary_sha256=plan["binary_sha256"], host_label="test")))
            log.write_text("100 maximum resident set size\n")
            launcher.save(out/"control-a.json", dict(plan=launcher.sha(out/"plan.json"), status=0,
                          name=name, start_ns=start, end_ns=start+2, jsonl=launcher.sha(raw),
                          log=launcher.sha(log)))
            self.assertEqual(launcher.verify(out, plan, [name])[1], [100])
            with self.assertRaisesRegex(ValueError, "invalid time"):
                launcher.verify(out, dict(plan, prepared_ns=2), [name])
            log.write_text("101 maximum resident set size\n")
            with self.assertRaisesRegex(ValueError, "changed"):
                launcher.verify(out, plan, [name])


if __name__ == "__main__":
    unittest.main()
