"""Offline Epic 5 path checks, including resealed records and invalid CIGARs."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import wk_long as wk
import wk_paths as paths


EVIDENCE = wk.DOC.with_name("P2-paths.jsonl")


class Replay(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.out = Path(tmp.name)
        self.meta, *self.runs, _ = map(json.loads, EVIDENCE.read_bytes().splitlines())

    def reject(self, reason):
        wk.save_records(self.out, [self.meta, *self.runs])
        with self.assertRaisesRegex(ValueError, reason):
            paths.replay(self.out / "evidence.jsonl")

    def test_m5_regression_fixture(self):
        rows = paths.replay(EVIDENCE)
        self.assertEqual(len(rows), 22)
        # Observations only, not a routing rule. Zero occurs once in the pilot.
        self.assertEqual([r["case"] for r in rows if r["rescored"]], [0, 10, 11, 12, 13])
        self.assertEqual(sum(r["rescored"] for r in rows), 25)
        self.assertEqual(sum(r["all_rescored"] for r in rows), 90)
        self.assertEqual(rows[0]["cigar_bytes"], len("100000="))
        self.assertEqual(rows[7]["p95_owned_ms"],
                         max(r["owned"] for r in self.runs[7]["rows"][2:])/1e6)

    def test_incomplete(self):
        self.runs.pop()
        self.reject("process")

    def test_wrong_units(self):
        self.runs[0]["rows"][0]["unit"] = "ms"
        self.reject("configuration")

    def test_repeated_trial(self):
        rows = self.runs[0]["rows"]
        rows[2] = rows[1]
        self.reject("trial order")

    def test_wrong_input(self):
        self.runs[0]["rows"][1]["input_sha256"] = "a"*64
        self.reject("input digest")

    def test_score(self):
        self.runs[0]["rows"][2]["cost"] = 1
        self.reject("pilot disagreement")

    def test_skipped_verifier(self):
        self.runs[0]["rows"][2]["forward"]["rescored"] = False
        self.reject("inconsistent verification")

    def test_swapped_endpoint(self):
        self.runs[7]["rows"][2]["swapped"]["query_end"] = 100000
        self.reject("endpoints")


class Operations(unittest.TestCase):
    def test_cigar(self):
        paths.check_cigar("1=2I2=", b"GTTAC", b"GAC", 3, 3)
        paths.check_cigar("1=2D2=", b"GAC", b"GTTAC", 3, 3)
        paths.check_cigar("1=2X", b"GAC", b"GTT", 2, 2)
        paths.check_cigar("", b"", b"", 0, 0)
        for bad in ["1=2I", "1=2I1=", "1=2I2X", "1=2D2=", "1=2I2M", "1=0I2=",
                    "1=1I1I2=", "1=2I2=!", "1=02I2=", "2=2I1="]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                paths.check_cigar(bad, b"GTTAC", b"GAC", 3, 3)


if __name__ == "__main__":
    unittest.main()
