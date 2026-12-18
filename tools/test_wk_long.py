"""Offline P1 regression tests. No Rust toolchain, external bases or Metal."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import wk_long as wk


EVIDENCE = wk.DOC.with_name("P1-smoke.jsonl")


class Replay(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "changed.jsonl"
        self.meta, *self.runs, _ = map(json.loads, EVIDENCE.read_bytes().splitlines())

    def reject(self, reason):
        # Reseal after mutation to exercise semantic checks, not just bit rot.
        body = b"".join(wk.encode(r) + b"\n" for r in [self.meta, *self.runs])
        self.path.write_bytes(body + wk.encode({"sha256": wk.sha(body)}) + b"\n")
        with self.assertRaisesRegex(ValueError, reason):
            wk.replay(self.path)

    def test_replay(self):
        rows = wk.replay(EVIDENCE, self.path)
        self.assertEqual(rows, wk.replay(self.path))
        self.assertEqual(len(rows), 22)
        self.assertTrue(self.meta["c_compared"])
        self.assertAlmostEqual(rows[7]["bases_s"], 195000 * 1e9 / (rows[7]["score_ms"] * 1e6))
        self.assertAlmostEqual(rows[-1]["pairs_s"] * rows[-1]["score_ms"], 128000)
        self.assertEqual(rows[0]["p95_ms"], max(r["score"] for r in self.runs[0]["rows"][4::2])/1e6)
        with self.assertRaises(FileExistsError):
            wk.replay(EVIDENCE, self.path)

    def test_nonempty_destination(self):
        with patch.object(wk, "ROOT", self.path.parent.resolve()):
            with self.assertRaisesRegex(ValueError, "under runs"):
                wk.fresh(wk.ROOT / "bad")
            out = wk.ROOT / "runs" / "used"
            wk.fresh(out)
            (out / "log").write_bytes(b"prior evidence")
            with self.assertRaises(FileExistsError):
                wk.fresh(out)
            self.assertEqual((out / "log").read_bytes(), b"prior evidence")

    def test_checksum(self):
        self.path.write_bytes(EVIDENCE.read_bytes().replace(b"complete", b"partial", 1))
        with self.assertRaisesRegex(ValueError, "checksum"):
            wk.replay(self.path)

    def test_incomplete(self):
        self.runs.pop()
        self.reject("process")

    def test_duplicate_and_missing_trial(self):
        rows = self.runs[0]["rows"]
        rows[-1] = rows[-3]
        self.reject("trial")
        rows.pop()
        self.reject("missing")

    def test_configuration_and_budgets(self):
        h = self.runs[0]["rows"][0]
        for key, value in (("workers", 4), ("unit", "ms"), ("seed", 0), ("profile", "debug")):
            with self.subTest(key=key):
                prior = h[key]
                h[key] = value
                self.reject("configuration")
                h[key] = prior
        self.runs[0]["peak_bytes"] = wk.LIMIT + 1
        self.reject("budget")

    def test_status_and_timing(self):
        row = self.runs[0]["rows"][2]
        row["status"] = "OverLimit"
        self.reject("status")
        row["status"] = "complete"
        row["pipeline"] = row["score"]
        self.reject("timing")

    def test_wrong_order_even_with_valid_digest(self):
        mixed = self.runs[wk.JOBS.index(["batch", "50", "4"])]["rows"]
        mixed[-1]["results_sha256"] = mixed[2]["results_sha256"]
        self.reject("ordered costs")

    def test_wrong_result_even_with_valid_digest(self):
        row = self.runs[0]["rows"][4]
        row["results"][0][1] = 1
        row["results_sha256"] = wk.sha(wk.encode(row["results"]))
        self.reject("ordered costs")

    def test_input_and_provenance(self):
        self.runs[0]["rows"][3]["input_sha256"] = "0"*64
        self.reject("single input")
        self.meta["files"]["wk_long"] = "not a digest"
        self.reject("metadata")

    def test_workers_on_different_inputs(self):
        self.runs[wk.JOBS.index(["batch", "8", "10"])]["rows"][1]["input_sha256"] = "a"*64
        self.reject("workers disagree")


if __name__ == "__main__":
    unittest.main()
