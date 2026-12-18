"""Headless WK16 regression and negative checks. No assemblies or GPU."""

import io
import unittest
from contextlib import redirect_stderr, redirect_stdout

from check_wk16 import check, validate
from maize_panel import ROOT
from wk16 import ranking, read, report, timings, verify


RUNS = ROOT / "docs/handoffs/evidence"
SCORES = RUNS / "WK16-scores.jsonl"
TIMINGS = RUNS / "WK16-timings.jsonl"


class MaizeV2(unittest.TestCase):
    def test_frozen_evidence_reproduces(self):
        output = io.StringIO()
        with redirect_stdout(output), redirect_stderr(io.StringIO()):
            report(SCORES, TIMINGS)
        self.assertEqual(output.getvalue(), (RUNS / "WK16-results.tsv").read_text())

    def test_nested_coordinates_and_reciprocal_links_required(self):
        windows = check()
        with self.assertRaises(ValueError):
            validate(windows + [windows[0]])
        for key, value in [("decoy", windows[0]["locus"]), ("split", "evaluation")]:
            with self.assertRaises(ValueError):
                validate([{**windows[0], key: value}, *windows[1:]])
        span = windows[0]["sequences"]["Ki11"]["span"]
        span[:] = [i+1 for i in span]
        with self.assertRaises(ValueError):
            validate(windows)

    def test_no_tie_break_or_unsigned_margin(self):
        w = check()[0]
        row = ranking(w, [289, 289, 288, 289])
        self.assertEqual(row["founder_minima"], "B97,Ki11")
        self.assertEqual(row["all_minima"], "B97:decoy")
        self.assertEqual((row["B97_margin"], row["Ki11_margin"]), (-1, 0))
        self.assertEqual(row["recovered"], "B97,Ki11,Ki11:decoy")
        self.assertEqual(ranking(w, [2]*4)["all_minima"], "B97,Ki11,B97:decoy,Ki11:decoy")

    def test_missing_or_altered_scores_and_padded_timings_rejected(self):
        windows = check()
        _, (parity,) = read(SCORES, 1)
        costs = verify(parity, windows)
        for bad in (costs[:-1], [costs[0]+1, *costs[1:]]):
            with self.assertRaises(ValueError):
                verify({**parity, "costs": bad}, windows)
        _, records = read(TIMINGS, 10)
        records[0]["ids"][1] = records[0]["ids"][0]
        with self.assertRaises(ValueError):
            timings(records, windows, costs)


if __name__ == "__main__":
    unittest.main()
