"""WK29 ranking replay tests: WK24 development data and synthetic costs only."""
import json
import unittest
from copy import deepcopy
from itertools import product

import wk29_rank as wk
from wk_rank_groups import inputs
from wk_rank_metal import attempts


ARMS = list(product(["full", "running", "fixed"], [1, 4, 10])) + [
    ("per_query", 1), ("batched", 1)]
SETUP = dict(cpu_1=10, cpu_4=20, cpu_10=30, ranker=40, metal=50)


def trials(size, refs, info, answers):
    for warmup, count in [(True, 2), (False, 10)]:
        for t in range(count):
            order = ARMS[t//2:] + ARMS[:t//2]
            if t % 2:
                order.reverse()
            for pos, (m, w) in enumerate(order):
                gpu = m in ("per_query", "batched")
                target = answers["fixed" if gpu else m]
                calls = [dict(elapsed_ns=1, answers=target[i:i+size])
                         for i in range(0, len(target), size)]
                raw = []
                if gpu:
                    for batch in attempts(refs, info, 1 if m == "per_query" else size):
                        raw.append([[i, c] for i, c in enumerate(batch)])
                wall = 100 if (m, w) == ("fixed", 10) else 105 if m == "running" else 200
                yield dict(type="trial", batch=size, warmup=warmup, trial=t, position=pos,
                           method=m, workers=w, verified=True, calls=calls, raw=raw,
                           elapsed_ns=9999 if warmup else wall + (500 if t == 9 else 0))


def fixture():
    base, info, truth = inputs()
    refs = base["references"]
    yield dict(type="rank_plan", split="development", manifest=base["manifest"], bp=1000,
               oracle=refs, arms=ARMS, batches=[1, 4, 16, 24], warmups=2, trials=10,
               setup_ns=SETUP, limit=64, lanes=64, pairs_per_group=1, extension="two_bit",
               adapter="Apple M5", backend="Metal")
    answers = {}
    for method, outcomes in truth.items():
        answers[method] = [
            dict(query=r["query"], full_cost=o["full_cost"], winners=o["winners"],
                 work=o["work"] or dict(attempts=0, misses=0, length_skips=0, recovered=0))
            for r, o in zip(refs, outcomes)]
    for size in [1, 4, 16, 24]:
        yield from trials(size, refs, info, answers)


class Ranking(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rows = json.loads(json.dumps(list(fixture())))

    def test_replay_development(self):
        report = wk.audit(self.rows, confirmation=False)
        json.dumps(report, allow_nan=False)
        self.assertEqual(len(report["oracle_sha256"]), 64)
        self.assertEqual(list(report["cells"]), ["batch_1", "batch_4", "batch_16", "batch_24"])
        for cell in report["cells"].values():
            arms = cell["arms"]
            self.assertEqual(len(arms), 11)
            self.assertEqual(cell["required"]["fixed_10"], ["fixed_1", "full_1", "full_4", "full_10"])
            self.assertEqual(set(cell["required"]["batched_1"]), set(arms) - {"batched_1"})
            for name, arm in arms.items():
                self.assertEqual(set(arm["vs"]), set(arms) - {name})
            fixed = arms["fixed_10"]
            self.assertEqual((fixed["ns"]["median"], fixed["p95_ns"], fixed["max_ns"]),
                             (100, 600, 600))
            self.assertEqual(fixed["groups_per_second"], 48e9/100)
            self.assertEqual(fixed["vs"]["running_1"]["wins"], 0)  # exactly 1.05
            self.assertEqual(fixed["vs"]["full_1"]["wins"], 10)
            self.assertEqual(arms["full_1"]["vs"]["fixed_10"]["losses"], 10)
            self.assertEqual(arms["full_1"]["exact_cpu"], 276)
            metal = arms["batched_1"]
            self.assertEqual([metal[k] for k in ("groups", "ties", "length_skips", "attempts",
                                                 "gpu_completed", "misses", "recovered", "setup_ns")],
                             [48, 36, 8, 220, 158, 62, 0, 90])
            self.assertEqual(arms["per_query_1"]["gpu_calls"], 48)
            self.assertEqual(metal["gpu_calls"], 48 // cell["batch"])

    def test_locks_and_configuration(self):
        with self.assertRaisesRegex(ValueError, "plan"):
            wk.audit(self.rows)  # Reject the wrong split before accessing any manifest.
        for field, value in (("manifest", "0"*64), ("limit", 288), ("lanes", 32),
                             ("pairs_per_group", True), ("extension", "byte"),
                             ("setup_ns", dict(SETUP, metal=0)), ("batches", [1, 4, 16, 48])):
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "plan"):
                wk.audit([dict(self.rows[0], **{field: value})], False)
        for field in ("ids", "full"):
            plan = deepcopy(self.rows[0])
            plan["oracle"][0][field].reverse()
            with self.assertRaisesRegex(ValueError, "candidate order|oracle"):
                wk.audit([plan], False)

    def test_warmup_and_trial_corruptions(self):
        for warmup in (True, False):
            idx = next(i for i, r in enumerate(self.rows) if r.get("method") == "batched"
                       and r["warmup"] == warmup)
            for fault in ("verified", "position", "wall", "missing", "tie", "work",
                          "raw_status", "raw_id", "raw_boundary", "trace"):
                rows = self.rows[:idx+1]
                row = rows[-1] = deepcopy(rows[-1])
                if fault == "verified":
                    row["verified"] = 1
                elif fault == "position":
                    row["position"] -= 1
                elif fault == "wall":
                    row["elapsed_ns"] = 47
                elif fault == "missing":
                    row["calls"].pop()
                elif fault == "tie":
                    next(c["answers"][0]["winners"] for c in row["calls"]
                         if len(c["answers"][0]["winners"]) > 1).reverse()
                elif fault == "work":
                    row["calls"][0]["answers"][0]["work"]["recovered"] += 1
                elif fault == "raw_status":
                    row["raw"][0][0][1] = None
                elif fault == "raw_id":
                    row["raw"][0][0][0] = False
                elif fault == "raw_boundary":
                    row["raw"][1].insert(0, row["raw"][0].pop())
                else:
                    row["calls"][0]["ready_ns"] = 1
                with self.subTest(warmup=warmup, fault=fault), self.assertRaisesRegex(
                        ValueError, "wall time|/batched_1"):
                    wk.audit(rows, False)

    def test_partial_last_call_and_real_completions(self):
        base, info, _ = inputs()
        refs, info = base["references"][:24], info[:24]
        for all_miss in (False, True):
            if all_miss:
                for r in refs:
                    r["full"] = [65] * len(r["ids"])
            truth = {m: wk.answers(info, refs, m) for m in ("full", "running", "fixed")}
            rows = list(trials(16, refs, info, truth))
            self.assertEqual([len(c["answers"]) for c in rows[0]["calls"]], [16, 8])
            cell = wk.cell(iter(rows), 16, refs, info, truth, SETUP)
            arms = cell["arms"]
            self.assertEqual(arms["batched_1"]["eligible"], not all_miss)
            self.assertEqual(arms["fixed_10"]["vs"]["batched_1"]["eligible"], not all_miss)
            self.assertTrue(arms["fixed_10"]["vs"]["full_1"]["eligible"])
            if all_miss:
                self.assertEqual(arms["batched_1"]["recovered"], arms["batched_1"]["gpu"])
            else:
                self.assertEqual(arms["batched_1"]["gpu_calls"], 2)
                rows[0]["calls"].pop()
                with self.assertRaisesRegex(ValueError, "coverage"):
                    wk.cell(iter(rows), 16, refs, info, truth, SETUP)


if __name__ == "__main__":
    unittest.main()
