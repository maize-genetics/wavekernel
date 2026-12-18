"""Device-free P5A checks, including damage after resealing."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import wk_long as wk
import wk_long_metal as p5


EVIDENCE = wk.DOC.with_name("P5-ordinary.jsonl")


class Replay(unittest.TestCase):
    def setUp(self):
        self.meta, *self.runs, _ = map(json.loads, EVIDENCE.read_bytes().splitlines())
        self.rows = self.runs[p5.JOBS.index(["edges"])]["rows"]

    def reject(self, message):
        with TemporaryDirectory() as folder:
            wk.save_records(Path(folder), [self.meta, *self.runs])
            with self.assertRaisesRegex(ValueError, message):
                p5.replay(Path(folder) / "evidence.jsonl")

    def test_replay_and_ordered_routes(self):
        self.assertEqual(len(p5.replay(EVIDENCE)), len(p5.JOBS))
        for row in self.rows[-2:]:
            raw = {i: c for i, _, c in row["raw"]}
            self.assertEqual([i for i, c in raw.items() if c is None], [0, 16])
            self.assertEqual(sorted(set(range(17)) - raw.keys()), [4, 11])
            self.assertEqual([raw[i] for i in (3, 9, 10)], [288]*3)

    def test_other_grant(self):
        d = self.rows[0]["device"]
        d["granted"]["storage"] = 8192
        d.update(limit=128, workgroup_bytes=7296)
        limit = p5.capacity(d)
        _, manifest = p5.fixtures("edges", limit)
        self.assertEqual([manifest[i][-1] for i in (8, 9, 0)], [127, 128, 129])

    def test_bad_capacity(self):
        self.runs[0]["rows"][0]["device"]["granted"]["binding"] = 1024
        self.reject("capacity")

    def test_missing_process(self):
        self.runs.pop()
        self.reject("process")

    def test_missing_trial(self):
        self.rows.pop(4)
        self.reject("incomplete")

    def test_duplicate_trial(self):
        self.rows[8] = self.rows[1]
        self.reject("order")

    def test_wrong_configuration(self):
        for field, bad in (("unit", "ms"), ("workers", 4), ("input_sha256", "a"*64)):
            with self.subTest(field=field):
                old = self.rows[0][field]
                self.rows[0][field] = bad
                self.reject("configuration")
                self.rows[0][field] = old

    def test_wrong_order(self):
        self.rows[0]["oracle"].reverse()
        self.reject("fixture")

    def test_wrong_result(self):
        self.rows[1]["scores"] = wk.sha(b"[]")
        self.reject("results")

    def test_invalid_raw(self):
        self.rows[-1]["raw"][0][2] = 289
        self.reject("raw status")

    def test_wrong_raw_digest(self):
        self.rows[3]["raw_sha256"] = wk.sha(b"[]")
        self.reject("raw status")

    def test_missing_recovery(self):
        self.rows[4]["recovery_ns"] = 0
        self.reject("recovery")

    def test_missing_bypass(self):
        self.rows[4]["bypassed"] = 0
        self.reject("bypass")

    def test_bad_transfers(self):
        self.rows[-1]["trace"]["copies"]["base_bytes"] += 4
        self.reject("transfers")


if __name__ == "__main__":
    unittest.main()
