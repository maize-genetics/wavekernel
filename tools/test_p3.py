"""Exercise P3 replay without local bases, Rust, or hardware."""
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from maize_panel import digest
import p3_replay as p


class Replay(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.out = out = Path(tmp.name)
        spec, lengths = p.protocol()
        self.assertEqual((len(lengths), len(spec["targets"])), (2048, 53))
        self.scores = [[0, 2001], [1, 0]]
        self.lengths = [(2, 2002), (1, 1)]
        spec.update(targets=[0], oracle=hashlib.sha256(b"[2001, 0]").hexdigest())
        protocol = patch.object(p, "protocol", return_value=(spec, self.lengths))
        protocol.start()
        self.addCleanup(protocol.stop)
        for path in ("pilot", "source.patch"):
            (out/path).write_bytes(b"fixture")
        host = dict(chip="Apple M5", memory_bytes=24*2**30, os="test", model="test")
        plan = dict(spec, machine=host, binary=digest(out/"pilot"), patch=digest(out/"source.patch"),
                    revision="a"*40, rustc="fixture", prepared_ns=1)
        (out/"plan.json").write_text(json.dumps(plan))
        lock = digest(out/"plan.json")
        (out/"plan.sha256").write_text(lock)
        sample = dict(power=dict(power_source="Now drawing from 'AC Power'",
                                 power_settings="AC Power:\n lowpowermode 0"),
                      pressure="System-wide memory free percentage: 70%")
        for name, start in zip(plan["rounds"], [10, 10**6, 2*10**6]):
            rows = [dict(type="p3", unit="ns", plan=lock, session=start, profile="release",
                         round=name, rustc="fixture", wfa2="2.3.5"),
                    dict(type="setup", workers=1, cold_ns=1),
                    dict(type="oracle", sha256=spec["sha256"], targets=[0], results=self.scores)]
            for workers in p.WORKERS:
                rows.append(dict(type="setup", workers=workers, cold_ns=1))
                if name == "trace":
                    rows.append(dict(type="routing", workers=workers, passes=1000, elapsed_ns=100))
                    tasks = [dict(id=i, query_len=a, candidate_len=b, difference=abs(a-b),
                                  worker=i, start_ns=1, finish_ns=3, cost=self.scores[i][1],
                                  outcome="complete") for i, (a, b) in enumerate(self.lengths)]
                    rows.extend(dict(type="trace", workers=workers, repeat=i, tasks=tasks,
                                     elapsed_ns=4) for i in range(12))
                    counts = dict(alloc_ns=1, reset_ns=2, sweep_ns=3, prefix=0, cells=2002,
                                  reset_bytes=24*2005, extensions=2000, matched=5, long_runs=0)
                    rows.append(dict(type="profile", workers=workers, jobs=[[0, counts]]))
                    continue
                for work in p.WORK:
                    sha = p.vector_hash(self.scores if work == "mixed" else self.scores[:1])
                    for repeat, arms in enumerate(plan["order"]):
                        for arm in arms:
                            ns = 120 if arm == "baseline" else 100
                            rows.append(dict(type="call", workers=workers, work=work, repeat=repeat,
                                             arm=arm, routed=1, scores=sha, elapsed_ns=ns))
                    rows.append(dict(type="retained", workers=workers, work=work, bytes=[24*2005]*workers))
            raw, log = out/f"{name}.txt", out/f"{name}.log"
            raw.write_text("".join(json.dumps(r)+"\n" for r in rows)+"test result: ok. 1 passed;\n")
            log.write_text("1000 maximum resident set size\n")
            receipt = dict(name=name, start_ns=start, end_ns=start+100000, machine=host, plan=lock,
                           status=0, raw=digest(raw), log=digest(log), before=sample, after=sample)
            (out/f"{name}.json").write_text(json.dumps(receipt))
        self.rows, self.plan, self.lock = rows, plan, lock

    def test_complete_archive_and_corruption(self):
        report = p.replay(self.out)
        self.assertEqual(len(report["rows"]), 72)
        self.assertEqual(report["confirmation"], "untested")
        for row in report["rows"]:
            expected = "win" if row["control"] == "baseline" else "inconclusive"
            self.assertEqual(row["development"], expected)
        for name in ("plan.json", "source.patch", "pilot", "trace.txt", "a.log", "b.txt"):
            path = self.out/name
            original = path.read_bytes()
            path.write_bytes(original+b" ")
            with self.assertRaises(ValueError):
                p.replay(self.out)
            path.write_bytes(original)
        (self.out/"b.json").unlink()
        with self.assertRaises(FileNotFoundError):
            p.replay(self.out)

    def test_order_units_warmups_and_scores(self):
        def audit(rows):
            p.audit(rows, self.plan, self.lock, "b", self.lengths)
        with self.assertRaises(ValueError):
            audit(self.rows[:20]+self.rows[21:])
        for i, change in [(0, dict(unit="ms")), (2, dict(results=self.scores[::-1])),
                          (2, dict(results=[[0, 2002], [1, 0]])), (4, dict(routed=0)),
                          (4, dict(scores="incorrect")), (5, dict(status="over_limit")),
                          (30, dict(elapsed_ns=0)), (80, dict(scores=p.vector_hash(self.scores[::-1]))),
                          (90, dict(repeat=7)), (-1, dict(bytes=[2**30]*4))]:
            bad = self.rows.copy()
            bad[i] = dict(bad[i], **change)
            with self.subTest(i=i), self.assertRaises(ValueError):
                audit(bad)

    def test_diagnostic_errors(self):
        rows = p.read_test(self.out/"trace.txt")
        rows[5]["tasks"][0]["outcome"] = "error"
        with self.assertRaises(ValueError):
            p.audit(rows, self.plan, self.lock, "trace", self.lengths)
        rows[5]["tasks"][0]["outcome"] = "complete"
        rows[-1]["jobs"][0][1]["cells"] -= 1
        with self.assertRaises(ValueError):
            p.audit(rows, self.plan, self.lock, "trace", self.lengths)

    def test_both_rounds_and_stable_controls_required(self):
        def decision(a, b):
            samples = {name: {(10, "mixed"): (dict.fromkeys(p.ARMS, [100]*10)
                                              | {"baseline": xs}, [0]*10)}
                       for name, xs in zip("ab", (a, b))}
            launches = dict.fromkeys("ab", {"peak_rss_bytes": 1})
            return next(p.comparisons(samples, launches, 2, 10, "mixed", "baseline", ["reuse"]))["development"]
        self.assertEqual(decision([110]*10, [110]*7+[100]*3), "inconclusive")
        self.assertEqual(decision([90]*10, [90]*10), "loss")
        self.assertEqual(decision([110]*10, [150]*10), "untested")


if __name__ == "__main__":
    unittest.main()
