"""Headless P2 tests with archived development metadata and artificial clocks."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from maize_panel import digest
import p2_replay as p


class Scaling(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.spec = p.protocol()
        cls.cases = {case["name"]: case["jobs"] for case in cls.spec["cases"]}

    def jobs(self, name):
        return [[i, *self.spec["sources"][k][1:]] for i, k in self.cases[name]]

    def test_baseline_and_blocks(self):
        for name, total, longest in [("pilot-mixed-35", 99871, 17375),
                                     ("pilot-enriched-64", 141598, 13962)]:
            work = p.model(self.jobs(name), 256)
            self.assertEqual((work["tiles"], work["longest_tiles"]), (total, longest))
        for n in p.SIZES:
            for kind in ("mixed", "enriched"):
                jobs = self.cases[f"constructed-{kind}-{n}"]
                self.assertEqual(len(set(i for i, k in jobs)), n)
                self.assertEqual([k for i, k in jobs], [k for i, k in jobs[:16]]*(n//16))
        for n in (32, 64, 128):
            before, after = self.jobs(f"constructed-mixed-{n}"), self.jobs(f"constructed-tail-{n}")
            (a, b), = [(a, b) for a, b in zip(before, after) if a != b]
            self.assertEqual((a[:2], p.excess(a), p.excess(b), b[2]-a[2]), (b[:2], 61, 616, 36))
        for n in p.DISTINCT:
            self.assertEqual(len({k for _, k in self.cases[f"distinct-{n}"]}), n)

    def test_attempted_layers_and_traffic(self):
        jobs = self.jobs("constructed-cap-259")
        work = p.model(jobs, 256)
        self.assertEqual(work["misses"], [1, 255, 256, 258])
        self.assertEqual(work["layers"], sum(map(p.excess, jobs))-4)
        self.assertEqual(work["scratch_required"], p.SCRATCH*256)
        self.assertEqual(work["scratch_traffic_bytes"], p.SCRATCH*259+24*work["cells"])
        self.assertEqual(work["dispatches"], 2)
        self.assertEqual(p.excess(jobs[-1]), 641)

    def fixture(self, out):
        for path in ("source.patch", "pilot"):
            (out/path).write_bytes(b"fixture")
        spec = dict(self.spec, cases=[self.spec["cases"][-1]])
        machine = dict(chip="Apple M5", model="fixture", os="test", memory_bytes=24*2**30)
        plan = dict(spec, machine=machine, binary=digest(out/"pilot"), patch=digest(out/"source.patch"),
                    revision="a"*40, rustc="fixture", prepared_ns=1)
        (out/"plan.json").write_text(json.dumps(plan))
        lock = digest(out/"plan.json")
        (out/"plan.sha256").write_text(lock)
        sample = dict(power=dict(power_source="Now drawing from 'AC Power'",
                                 power_settings="AC Power:\n lowpowermode 0"),
                      pressure="System-wide memory free percentage: 70%")
        limits = dict(storage=2112, x=256, invocations=256, groups=65535,
                      bindings=4, buffers=4, binding=2**27, buffer=2**28)
        name = spec["cases"][0]["name"]
        jobs = self.jobs(name)
        scores = p.vector_hash([[i, cost] for i, _, _, cost in jobs])
        for label, session in zip("ab", [5, 10]):
            rows = [dict(type="p2", plan=lock, profile="release", session=session, adapter="Apple M5",
                         workers=10, lanes=256, cap=640, chunk=256, unit="ns", limits=limits,
                         scratch_per_pair=p.SCRATCH, workgroup_bytes=2112, cold_ns=dict(single=1, pool=1, metal=1),
                         rustc="fixture", wgpu="test", wfa2="test"),
                    dict(type="oracle", sources=spec["sources"])]
            for repeat, arms in enumerate(spec["order"]):
                for arm in arms:
                    gpu = arm == "metal"
                    rows.append(dict(type="call", arm=arm, repeat=repeat, case=name, scores=scores,
                                     elapsed_ns=100 if gpu else 120, dispatches=2 if gpu else 0,
                                     recovery_ns=5 if gpu else 0, misses=[1, 255, 256, 258] if gpu else []))
            rows.append(dict(type="retained", case=name, inputs=5120, results=3072, readback=3072,
                             scratch=256*p.SCRATCH, bases=p.model(jobs, 256)["largest_payload"]))
            raw, log = out/f"{label}.txt", out/f"{label}.log"
            raw.write_text("".join(json.dumps(r)+"\n" for r in rows)+"test result: ok. 1 passed;\n")
            log.write_text("1000 maximum resident set size\n")
            receipt = dict(name=label, start_ns=session-1, end_ns=session+1, machine=machine, plan=lock,
                           status=0, raw=digest(raw), log=digest(log), before=sample, after=sample)
            (out/f"{label}.json").write_text(json.dumps(receipt))
        return spec, plan, lock, rows

    def test_corrupt_inputs_and_missing_round(self):
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            spec, _, _, _ = self.fixture(out)
            with patch.object(p, "protocol", return_value=spec):
                result = p.replay(out)
                self.assertEqual(result["cells"]["constructed-cap-259"]["pilot"], "win")
                self.assertEqual(result["confirmation"], "untested")
                for path in ("plan.json", "pilot", "source.patch", "a.txt", "b.log"):
                    original = (out/path).read_bytes()
                    (out/path).write_bytes(original+b" ")
                    with self.assertRaises(ValueError):
                        p.replay(out)
                    (out/path).write_bytes(original)
                (out/"b.json").unlink()
                with self.assertRaises(FileNotFoundError):
                    p.replay(out)

    def test_dropped_trials_order_costs_and_misses(self):
        with TemporaryDirectory() as tmp:
            _, plan, lock, rows = self.fixture(Path(tmp))
        with self.assertRaises(ValueError):
            p.audit(rows[:-1], plan, lock)
        scores = [[i, cost] for i, _, _, cost in self.jobs("constructed-cap-259")]
        for i, changes in [(0, dict(unit="ms")), (0, dict(chunk=450)), (0, dict(cap=288)),
                           (1, dict(sources=plan["sources"][::-1])), (2, dict(arm="metal")),
                           (3, dict(misses=[1])), (3, dict(dispatches=1)), (3, dict(recovery_ns=0)),
                           (5, dict(scores=p.vector_hash(scores[::-1]))), (8, dict(elapsed_ns=0)),
                           (10, dict(scores=p.vector_hash([[0, 1]]+scores[1:]))),
                           (-1, dict(scratch=p.SCRATCH*259))]:
            bad = rows.copy()
            bad[i] = dict(rows[i], **changes)
            with self.subTest(i=i), self.assertRaises(ValueError):
                p.audit(bad, plan, lock)


if __name__ == "__main__":
    unittest.main()
