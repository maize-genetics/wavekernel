"""P7 fixture, stage-gate and resealed evidence checks."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import wk_long as wk
import wk_long_scale as scale


FILES = [wk.DOC.with_name(f"P7-{n//1000}kb.jsonl") for n in scale.LENGTHS]


class Scale(unittest.TestCase):
    def test_shapes(self):
        n = 250000
        q, _ = scale.fixture(n, "identical", 0)
        for case in scale.CASES:
            a, b = scale.fixture(n, case, 0)
            self.assertEqual(a, q)
            if case == "gap":
                self.assertEqual(b, q[:62500]+q[67500:])
            elif case == "opposing":
                self.assertEqual(len(b), n)
                self.assertEqual(b[:182500], q[:62500]+q[67500:187500])
                self.assertEqual(b[187500:], q[187500:])
            else:
                self.assertEqual(sum(x != y for x, y in zip(a, b)), scale.edits(n, case)[0])
        self.assertNotEqual(q, scale.fixture(n, "identical", 1)[0])

    def test_stage_required(self):
        with self.assertRaisesRegex(ValueError, "previous"):
            scale.smoke(None, 500000, None)
        with self.assertRaisesRegex(ValueError, "preceding"):
            scale.smoke(None, 1000000, FILES[0])

    def test_refuse_allocation_before_launch(self):
        with TemporaryDirectory() as temp, patch.object(wk, "fresh"), \
                patch.object(wk, "metadata", return_value={}), patch.object(scale, "verify"), \
                patch.object(scale, "estimate", return_value={"inputs": wk.LIMIT+1}), \
                patch.object(wk, "launch") as launch:
            with self.assertRaisesRegex(ValueError, "estimated"):
                scale.smoke(Path(temp), 250000, None)
            launch.assert_not_called()

    def test_stage_chain(self):
        previous = None
        for n, path in zip(scale.LENGTHS, FILES):
            meta, digest, rows = scale.replay(path)
            self.assertEqual((meta["length"], meta["previous"]), (n, previous))
            self.assertEqual(len(rows), 24)
            self.assertEqual([r["case"] for r in rows if r["arm"] == "path"], list(scale.CASES))
            self.assertTrue(rows[1]["rescored"])
            self.assertEqual(rows[1]["output_bytes"], len(f"{n}="))
            self.assertEqual(rows[6]["cost"], 5001)
            previous = digest

    def test_truncated_path(self):
        with TemporaryDirectory() as temp:
            raw = Path(temp)/"test.jsonl"
            _, _, run, *_ = map(json.loads, FILES[0].read_bytes().splitlines())
            path = run["rows"][2]["path"]
            path.update(cigar="25000=", bytes=6)
            raw.write_bytes(b"\n".join(map(wk.encode, run["rows"])))
            with self.assertRaisesRegex(ValueError, "truncated"):
                scale.compact(raw)


class Damage(unittest.TestCase):
    def setUp(self):
        self.meta, *self.runs, _ = map(json.loads, FILES[0].read_bytes().splitlines())

    def reject(self, reason):
        with TemporaryDirectory() as temp:
            out = Path(temp)
            wk.save_records(out, [self.meta, *self.runs])
            with self.assertRaisesRegex(ValueError, reason):
                scale.replay(out/"evidence.jsonl")

    def test_missing_job(self):
        self.runs.pop()
        self.reject("process")

    def test_duplicate_job(self):
        self.runs[1] = self.runs[0]
        self.reject("configuration")

    def test_wrong_workers(self):
        self.runs[-1]["rows"][1]["workers"] = 1
        self.reject("configuration")

    def test_wrong_units(self):
        self.runs[0]["rows"][1]["unit"] = "ms"
        self.reject("configuration")

    def test_bad_input(self):
        self.runs[0]["rows"][0]["input_sha256"] = "0"*64
        self.reject("manifest")

    def test_incomplete(self):
        self.runs[2]["rows"][2]["status"] = "timeout"
        self.reject("status")

    def test_timeout(self):
        self.runs[0]["wall_ns"] = 60*10**9+1
        self.reject("budget")

    def test_peak(self):
        self.runs[0]["peak_bytes"] = wk.LIMIT+1
        self.reject("budget")

    def test_pressure(self):
        self.runs[0]["pressure"] = 2
        self.reject("budget")

    def test_endpoint(self):
        self.runs[7]["rows"][2]["path"]["candidate_end"] = 250000
        self.reject("endpoints")

    def test_cost(self):
        self.runs[3]["rows"][2]["cost"] -= 1
        self.reject("inline disagreement")

    def test_worker_disagreement(self):
        row = self.runs[13]["rows"][3]
        row["results"][4][1] -= 1
        row["results_sha256"] = wk.sha(wk.encode(row["results"]))
        self.reject("inline disagreement")

    def test_missing_repeat(self):
        self.runs[12]["rows"].pop()
        self.reject("missing or extra call")

    def test_duplicate_trial(self):
        self.runs[12]["rows"][3]["trial"] = 0
        self.reject("trial order")


if __name__ == "__main__":
    unittest.main()
