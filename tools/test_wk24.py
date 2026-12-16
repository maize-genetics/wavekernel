"""WK24 corruption checks; no source caches or native libraries required."""

import io
import shutil
import unittest
from contextlib import redirect_stdout
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import check_wk24 as wk


class MaizeV3(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with redirect_stdout(io.StringIO()):
            cls.panel = wk.check()
            cls.prior = wk.prior_spans()

    def reject(self, groups, message):
        with patch.object(wk, "prior_spans", return_value=deepcopy(self.prior)):
            with self.assertRaisesRegex(ValueError, message):
                wk.validate(groups)

    def test_missing_duplicate_or_cross_split_loci(self):
        bad = deepcopy(self.panel)
        bad["evaluation"].pop()
        self.reject(bad, "missing")
        bad = deepcopy(self.panel)
        bad["confirmation"][0] = bad["development"][0]
        self.reject(bad, "missing or duplicate")
        bad = deepcopy(self.panel)
        bad["development"][0]["split"] = "evaluation"
        self.reject(bad, "split")

    def test_partner_and_ordered_candidate_links(self):
        bad = deepcopy(self.panel)
        group = bad["development"][0]
        group["partner"] = bad["confirmation"][0]["query"]
        self.reject(bad, "partner")
        bad = deepcopy(self.panel)
        candidates = bad["development"][0]["candidates"]
        candidates.reverse()
        self.reject(bad, "candidate links")
        candidates[0] = candidates[1]
        self.reject(bad, "candidate links")

    def test_nested_coordinates_and_prior_founder_spans(self):
        bad = deepcopy(self.panel)
        group = bad["evaluation"][0]
        short, long = group["windows"]
        seq = short["sequences"]["Ki11"]
        seq["span"] = [x + 1 for x in seq["span"]]
        self.reject(bad, group["query"])
        # Even a prior hit touching just the last anchored base is ineligible.
        prior = deepcopy(self.prior)
        end = long["sequences"]["CML247"]["span"][1] + wk.K
        prior["CML247", group["chrom"]].add((end-1, end+100))
        with patch.object(wk, "prior_spans", return_value=prior):
            with self.assertRaisesRegex(ValueError, "prior or cross-locus overlap"):
                wk.validate(self.panel)

    def test_changed_sources_and_rewritten_lock(self):
        with TemporaryDirectory() as tmp:
            folder = Path(tmp) / "panel"
            shutil.copytree(wk.PANEL, folder)
            path = folder / "sources.tsv"
            before = wk.digest(path)
            path.write_text(path.read_text().replace("Dryad", "changed"))
            with self.assertRaisesRegex(ValueError, "sources.tsv"):
                wk.check(folder)
            lock = folder / "SHA256SUMS"
            lock.write_text(lock.read_text().replace(before, wk.digest(path)))
            with self.assertRaisesRegex(ValueError, "lock"):
                wk.check(folder)

    def test_complete_development_oracle_and_ordered_ties(self):
        development = self.panel["development"]
        results = wk.read(wk.ORACLE)
        self.assertEqual(wk.digest(wk.ORACLE), wk.ORACLE_SHA)
        self.assertTrue(all(wk.verify_oracle(development, results).values()))
        with self.assertRaisesRegex(ValueError, "missing"):
            wk.verify_oracle(development, results[:-1])
        winners = next(row["winners"] for row in results if len(row["winners"]) > 1)
        winners.reverse()
        with self.assertRaisesRegex(ValueError, "tie"):
            wk.verify_oracle(development, results)
        winners.pop()
        with self.assertRaisesRegex(ValueError, "tie"):
            wk.verify_oracle(development, results)


if __name__ == "__main__":
    unittest.main()
