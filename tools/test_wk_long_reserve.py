"""P5 exclusion and publication tests. Synthetic coordinates and compact evidence only."""
from collections import defaultdict
from contextlib import redirect_stdout
import gzip
import io
import json
from pathlib import Path
import tempfile
import unittest

import wk_long_reserve as p
import wk_long_validate as cli


def row(i):
    start = 200000 * (i+1)
    return dict(founder="B97", chrom=1, cell="strict", rank=f"{i:03}",
                q0=start, q1=start+100000, c0=start, c1=start+90000, edta_bp=90000,
                blocks_bp=[500, 500], query_sha256=p.sha(f"q{i}".encode()),
                candidate_sha256=p.sha(f"c{i}".encode()),
                reverse=sorted([p.sha(f"rq{i}".encode()), p.sha(f"rc{i}".encode())]))


class Sampler(unittest.TestCase):
    def test_no_evaluation_or_reserved_draw(self):
        for c in range(5, 11):
            with self.assertRaises(ValueError):
                p.grid("B97", c, 200000, 100000)

    def test_mixed_precedes_challenges_and_quota_is_not_backfilled(self):
        rows = [row(i) for i in reversed(range(5))]
        rows[4].update(edta_bp=0, blocks_bp=[0, 0], c1=300000)
        targets = dict(mixed=1, large=1, repeat=1, opposing=3)
        result, decisions, _ = p.select(rows, ({}, set()), targets)
        self.assertEqual(result["order"], [4, 3, 2, 1, 0])
        self.assertEqual(result["shortfall"]["opposing"], 1)
        self.assertEqual(decisions[::-1], ["selected_mixed", "selected_large", "selected_repeat",
                                          "selected_opposing", "selected_opposing"])
        self.assertEqual(p.eligible(dict(row(0), edta_bp=89999, blocks_bp=[499, 600], c1=290001)),
                         ["mixed"])

    def test_dual_flanks_swaps_reverse_and_sweep(self):
        first = row(0)
        swapped = dict(row(1), candidate_sha256=first["query_sha256"],
                       query_sha256=first["candidate_sha256"])
        reverse = dict(row(2), reverse=list(p.p6.p1.fingerprint(first)))
        overlap = dict(row(3), c0=290061, c1=380061)
        touching = dict(row(4), c0=290062, c1=380062)
        prior = (defaultdict(list), set())
        _, decisions, after = p.select([first, swapped, reverse, overlap, touching], prior)
        self.assertEqual(decisions, ["selected_mixed", "duplicate", "duplicate", "overlap", "selected_mixed"])
        self.assertEqual(after[0]["B97", 1], [(199969, 380093)])
        self.assertEqual(p.p6.wk.union([(10, 80), (20, 25), (30, 90), (90, 100)]), [(10, 100)])
        for bad in (swapped, reverse, overlap, dict(row(5), q0=300061, q1=400061)):
            with self.assertRaises(ValueError):
                p.extend(prior, [first, bad])
        self.assertEqual(p.select([reverse, overlap], p.extend(prior, [first]))[1],
                         ["duplicate", "overlap"])

    def test_annotation_union_and_block_directions(self):
        r = row(0)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "test.gz"
            with gzip.open(path, "wt") as f:
                for kind, lo, hi in [("repeat", 200000, 200010), ("repeat", 200010, 200020),
                                     ("target_site_duplication", 200021, 200099),
                                     ("repeat", 300000, 300100)]:
                    f.write(f"B73_chr1\t.\t{kind}\t{lo}\t{hi}\t.\n")
            p.annotate(path, [r])
        self.assertEqual(r["edta_bp"], 21)
        blocks = [(0, 10000, 0, 10000, "alignable_region", "a"),
                  (10000, 11001, 10000, 10001, "structural_insertion_inB73", "b"),
                  (11001, 11002, 10001, 10502, "structural_insertion_inB97", "c"),
                  (11002, 110000, 10502, 109500, "alignable_region", "d")]
        (_, evidence), = p.nominate(blocks, "B97", 1, 100000)
        self.assertEqual(evidence, [1000, 500])

    def test_interrupted_publish_then_retry_and_no_clobber(self):
        def interrupted():
            yield {"prefix": 1}
            raise KeyboardInterrupt()
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "ledger"
            with self.assertRaises(KeyboardInterrupt):
                p.publish(path, interrupted())
            self.assertFalse(path.exists())
            p.publish(path, [{"ok": 1}])
            before = path.read_bytes()
            with self.assertRaises(FileExistsError):
                p.publish(path, [{"replacement": 1}])
            self.assertEqual(before, path.read_bytes())


class Development(unittest.TestCase):
    def test_replay(self):
        with redirect_stdout(io.StringIO()):
            after = p.replay()
        self.assertEqual(len(after[1]), 9525)
        self.assertEqual(sum(map(len, after[0].values())), 20603)

    def test_development_cli(self):
        with redirect_stdout(io.StringIO()) as text:
            cli.replay()
        self.assertIn("oversize all 4", text.getvalue())
        for mutate in (
            lambda rows: rows.pop(),
            lambda rows: rows[0]["settings"]["oversize"].update(max_bases=100000),
            lambda rows: rows[1].update(input="0"*64),
            lambda rows: rows[2]["result"].__setitem__(-1, 999),
        ):
            *rows, _ = map(json.loads, cli.EVIDENCE.read_bytes().splitlines())
            mutate(rows)
            with tempfile.TemporaryDirectory() as tmp, redirect_stdout(io.StringIO()):
                path = Path(tmp) / "bad"
                p.publish(path, rows)
                with self.assertRaises(ValueError):
                    cli.replay(path)

    def test_damaged_ledger(self):
        *records, _ = map(json.loads, p.EVIDENCE.read_bytes().splitlines())
        with tempfile.TemporaryDirectory() as tmp, redirect_stdout(io.StringIO()):
            path = Path(tmp) / "ledger"
            p.publish(path, [records[0], *records[2:]])
            with self.assertRaisesRegex(ValueError, "nomination"):
                p.replay(path)
            records[-1]["order"].reverse()
            p.publish(path.with_suffix(".bad"), records)
            with self.assertRaisesRegex(ValueError, "selection"):
                p.replay(path.with_suffix(".bad"))


if __name__ == "__main__":
    unittest.main()
