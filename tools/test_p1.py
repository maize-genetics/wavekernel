"""Offline P1 reservation and tampered-series tests; no scoring or external bases."""
import csv
import json
import unittest
from collections import Counter, defaultdict
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import maize_gaps as gaps
import p1_panel as panel
import p1_replay as replay
import wk29_panel as wk
from maize_panel import digest


class Reservation(unittest.TestCase):
    def test_locked_draw(self):
        specs, _ = replay.workloads("confirmation")
        self.assertEqual([(s["n"], len(s["routes"]["control"]), len(s["routes"]["candidate"]))
                          for s in specs], [(2048, 31, 41), (64, 0, 64), (64, 0, 64)])
        with patch.object(panel, "LOCK", "0"*64), self.assertRaises(ValueError):
            panel.check()

    def test_prior_coverage(self):
        spans, pairs = panel.exclusions()
        for rows in wk.load(wk.PANEL)[1].values():
            for row in rows:
                self.assertIn(panel.fingerprint(row), pairs)
                for key, a, b in wk.spans(row):
                    self.assertTrue(gaps.conflict(spans[key], a+31, b-31))
        for split in ("development", "evaluation", "confirmation"):
            for row in gaps.read(gaps.pinned(split+".jsonl")):
                for window in row["windows"]:
                    for name, seq in window["sequences"].items():
                        self.assertTrue(gaps.conflict(spans[name, row["chrom"]], *seq["span"]))
        for split in gaps.SPLITS:
            with (gaps.GOLD/"panel"/f"{split}.tsv").open() as f:
                for row in csv.DictReader(f, delimiter="\t"):
                    self.assertIn(panel.fingerprint(row), pairs)

    def test_development_rebin_and_flanks(self):
        with (gaps.GOLD/"panel/development.tsv").open() as f:
            rows = [r for r in csv.DictReader(f, delimiter="\t") if r["cell"] == "gap_1000_3999"]
        self.assertEqual(Counter(map(panel.classify, rows)), {None: 29, "gap_2000_3999": 35})
        intervals = wk.union([(0, 800), (150, 300), (250, 400)])
        self.assertTrue(gaps.conflict(intervals, 830, 900))
        self.assertFalse(gaps.conflict(intervals, 831, 900))

    def test_mixed_first_and_duplicate_in_either_order(self):
        base = dict(chrom=5, founder="B97", q0=5000, q1=9000, c0=6000, c1=10000,
                    rank="f", cell="mixed", query="AC", candidate="GT")
        for q, c in [("AC", "GT"), ("GT", "AC")]:
            rows = [dict(base, rank="0", cell="gap_1000_3999", c1=12000, query="AA"),
                    base.copy(), dict(base, q0=20000, q1=24000, c0=22000, c1=26000,
                                      query=q, candidate=c, rank="ff")]
            counts = Counter()
            result = panel.select(rows, defaultdict(list), set(), counts)
            self.assertEqual(len(result["mixed"]), 1)
            self.assertEqual(counts, dict(overlap=1, duplicate=1, selected=1))


class Series(unittest.TestCase):
    def setUp(self):
        # Two toy jobs in place of any reserved inputs.
        self.sizes = {"mixed": [(5, 2005), (4, 4)]}
        routes = dict(wfa2=[], control=[], candidate=[0])
        self.specs = [dict(work="mixed", n=2, sha256="a"*64, routes=routes)]
        results = [[0, 2001], [1, 0]]
        self.rows = [dict(type="setup", workers=1, cold_ns=3),
                     dict(type="oracle", work="mixed", sha256="a"*64, routes=routes,
                          results=results, ordered_sha256=replay.vector_hash(results))]
        for p in replay.WORKERS:
            self.rows.append(dict(type="setup", workers=p, cold_ns=3))
            for i in range(12):
                for arm in replay.order(i, replay.ARMS):
                    self.rows.append(dict(type="trial", work="mixed", workers=p, repeat=i, arm=arm,
                                          elapsed_ns=100 if arm == "candidate" else 110,
                                          attempts=dict(excess=len(routes[arm]), restarts=0),
                                          results=results))

    def test_incorrect_warmup_status_order_or_score(self):
        for changes in [dict(results=[[0, 2002], [1, 0]]), dict(results=[[1, 0], [0, 2001]]),
                        dict(status="miss"), dict(attempts=dict(excess=0, restarts=1)),
                        dict(elapsed_ns=0), dict(arm="candidate"), dict(error="bad")]:
            rows = deepcopy(self.rows)
            rows[3].update(changes)
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                replay.audit(rows, self.specs, self.sizes, False)

    def test_dropped_trials_or_corrupted_inputs(self):
        for bad in [self.rows[:-1], self.rows[1:], self.rows+self.rows[-1:],
                    [self.rows[0], dict(self.rows[1], sha256="b"*64), *self.rows[2:]],
                    [self.rows[0], dict(self.rows[1], results=[[0, 2002], [1, 0]]), *self.rows[2:]]]:
            with self.assertRaises(ValueError):
                replay.audit(bad, self.specs, self.sizes, False)

    def test_gates(self):
        good = dict(wins=8, losses=1)
        comparisons = dict(control=[good, good], wfa2=[good, good])
        for stable, changed, fresh in [(False, True, True), (True, False, True), (True, True, False)]:
            self.assertEqual(replay.decision(comparisons, stable, changed, fresh)["status"], "untested")
        comparisons["control"] = [good, dict(wins=7, losses=2)]
        self.assertEqual(replay.decision(comparisons, True, True, True)["recommendation_bp"], 6001)
        comparisons["control"] = [dict(wins=1, losses=8)]*2
        self.assertEqual(replay.decision(comparisons, True, True, True)["status"], "regressed")
        for source, setting in [("Battery", 0), ("AC", 1)]:
            with self.assertRaises(ValueError):
                replay.conditions(self.telemetry(source, setting), True)

    def telemetry(self, source="AC", setting=0):
        return dict(pressure="System-wide memory free percentage: 75%",
                    power=dict(power_source=f"Now drawing from '{source} Power'",
                               power_settings=f"AC Power:\n lowpowermode {setting}"))

    def test_offline_archive_requires_both_rested_rounds_and_hashes(self):
        with TemporaryDirectory() as tmp, patch.object(replay, "workloads", return_value=(self.specs, self.sizes)):
            out = Path(tmp)
            for name in ("source.patch", "wk_gap_range"):
                (out/name).write_bytes(b"test")
            machine = dict(chip="Apple M5", model="test", memory_bytes=24*2**30, os="test")
            plan = dict(**replay.protocol("confirmation", self.specs), machine=machine, prepared_ns=1,
                        revision="a"*40, rustc="test", patch=digest(out/"source.patch"),
                        binary=digest(out/"wk_gap_range"), rehearsal="1"*64)
            (out/"plan.json").write_text(json.dumps(plan))
            lock = digest(out/"plan.json")
            (out/"plan.sha256").write_text(lock)
            for i, name in enumerate(("a", "b")):
                start = (i+1)*(replay.REST+1000000)
                h = dict(type="run", session=start+1, plan=lock, round=name, profile="release",
                         rustc="test", wfa2="2.3.5", unit="ns", arms=replay.ARMS, trials=10, warmups=2)
                raw, log = out/f"{name}.jsonl", out/f"{name}.log"
                raw.write_text("\n".join(map(json.dumps, [h]+self.rows)))
                log.write_text("100 maximum resident set size")
                receipt = dict(plan=lock, name=name, status=0, raw=digest(raw), log=digest(log),
                               rested=True, machine=machine, start_ns=start, end_ns=start+100000,
                               before=self.telemetry(), after=self.telemetry())
                (out/f"{name}.json").write_text(json.dumps(receipt))
                if not i:
                    with self.assertRaises(FileNotFoundError):
                        replay.replay(out)
            report = replay.replay(out)
            self.assertEqual(report["decisions"][10]["recommendation_bp"], 2000)
            self.assertEqual(len(report["rows"]), 8)
            raw.write_text(raw.read_text().replace('"ns"', '"ms"'))
            with self.assertRaisesRegex(ValueError, "invalid launch"):
                replay.replay(out)
            (out/"b.json").write_text(json.dumps(dict(receipt, raw=digest(raw))))
            with self.assertRaisesRegex(ValueError, "configuration"):
                replay.replay(out)


if __name__ == "__main__":
    unittest.main()
