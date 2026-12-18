"""Replay the development pilot without Metal or external sequences."""
import io
import unittest

import wk_sparse as sparse
from wk_controls import EVIDENCE, load


class Sparse(unittest.TestCase):
    def setUp(self):
        self.run_data = load(EVIDENCE / "sparse-screen-dev.jsonl.gz")

    def test_replay(self):
        rows = sparse.report(self.run_data)
        out = io.StringIO()
        sparse.write_metrics(rows, out)
        self.assertEqual(out.getvalue(), (EVIDENCE / "sparse-screen-dev.tsv").read_text())
        for row in rows:
            if row["method"] not in sparse.SCREENS:
                continue
            self.assertEqual(row["caught"] + row["diverted"], row["routed"])
            self.assertEqual(row["scan_ns_per_eligible"] == "NA", not row["eligible"])
            self.assertEqual(row["eligible_misses"], row["caught"] + row["recovered"])

    def test_changed_samples_and_timers(self):
        calls = [r["calls"][0] for r in self.run_data if r.get("method") == "chain32_masked"][:10]
        for call in calls:
            call["sparse"]["query_seeds"] += 1
        with self.assertRaisesRegex(ValueError, "different sparse samples"):
            sparse.report(self.run_data)
        calls[0]["sparse"]["allocation_ns"] += calls[0]["grouping_ns"]
        with self.assertRaisesRegex(ValueError, "timings"):
            sparse.report(self.run_data)

    def test_missing_data_or_wrong_controls(self):
        with self.assertRaisesRegex(ValueError, "incomplete"):
            sparse.report(self.run_data[:-1])
        self.run_data[0]["engine_workers"]["metal_recovery"] = 4
        with self.assertRaisesRegex(ValueError, "configuration"):
            sparse.report(self.run_data)

    def test_offline_decisions_must_match_original(self):
        for row in self.run_data:
            if row.get("method") == "replay_masked" and row["calls"][0]["recovered"]:
                call = row["calls"][0]
                if call["recovered"] > 1:
                    call["recovered"] -= 1
                    call["stages"][0]["misses"] -= 1
        with self.assertRaisesRegex(ValueError, "frozen prescreen"):
            sparse.report(self.run_data)


if __name__ == "__main__":
    unittest.main()
