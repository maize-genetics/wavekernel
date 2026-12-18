"""Offline tests for the P4 equivalence gate, trial plan and compact replay."""
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import tempfile
import unittest

import wk_long_compare as p4


EVIDENCE = p4.cli.DOC / "P4-compare-01.jsonl"


class Compatibility(unittest.TestCase):
    def test_gate_rejects_incompatible_scores(self):
        cases = p4.known()
        refs = [[i, len(q), len(r), cost] for i, (q, r, cost) in enumerate(cases)]
        lines = p4.lines_for("known", refs)
        digest = p4.input_pin("known", refs)
        header = dict(arm="api-score", workers=1, batch=16, unit="ns", input=digest, stages={})

        def scorer(cost):
            rows = [[i, cost(q, r, c)] for i, (q, r, c) in enumerate(cases)]
            with tempfile.TemporaryDirectory() as tmp:
                path = Path(tmp) / "output"
                path.write_bytes(b"P4 " + p4.encode(header) + b"\nROWS " + p4.encode(rows))
                return p4.read_control(path, p4.ARMS["api-score"], 1, 16, digest, lines, refs)

        self.assertEqual(len(cases), 15)
        self.assertTrue(scorer(lambda q, r, c: c))
        for bad in (
            lambda q, r, c: c - int(len(q) != len(r)),  # linear gap
            lambda q, r, c: 0 if q.startswith(r) or r.startswith(q) else c,  # free suffix
            lambda q, r, c: min(c, 32767),  # saturated
            lambda q, r, c: -c,
        ):
            with self.assertRaisesRegex(ValueError, "wrong score"):
                scorer(bad)

    def test_raw_operations_and_order(self):
        arm = p4.ARMS["api-path"]
        refs = [[42, 5, 3, 3]]
        lines = [b"42\tGTTAC\tGAC"]
        digest = p4.sha(p4.payload(lines))
        header = dict(arm=arm.name, workers=1, batch=16, unit="ns", input=digest, stages={})
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "raw"
            for i, ops in [(1, "1=2I2="), (0, "1=2I"), (0, "1=2D2="), (0, "1=2I2=")]:
                rows = [[i, 3, 5, 3, True, 3, ops]]
                path.write_bytes(b"P4 " + p4.encode(header) + b"\nROWS " + p4.encode(rows))
                args = path, arm, 1, 16, digest, lines, refs
                if i == 0 and ops == "1=2I2=":
                    self.assertEqual(p4.read_control(*args)["rescored"], [0])
                else:
                    with self.assertRaises(ValueError):
                        p4.read_control(*args)

    def test_matched_order(self):
        schedule = list(p4.schedule(True))
        self.assertEqual({a.name for n, _, _, a in schedule[:8] if n == "known"}, set(p4.ARMS))
        trials = [[a.kind for n, w, t, a in schedule
                   if (n, w, t, a.mode) == ("strict", 4, i, "score")] for i in range(-2, 10)]
        self.assertEqual(trials[2], ["api", "plain", "gzip"])
        self.assertEqual(trials[4], ["plain", "gzip", "api"])
        for even, odd in zip(trials[::2], trials[1::2]):
            self.assertEqual(even, odd[::-1])


class Replay(unittest.TestCase):
    def test_pilot(self):
        with redirect_stdout(io.StringIO()) as text:
            p4.replay(EVIDENCE)
        self.assertIn("0 failures", text.getvalue())

    def test_resealed_mutations(self):
        for mutate in (
            lambda rows: rows.pop(),
            lambda rows: rows[0].update(unit="ms"),
            lambda rows: rows[0]["optional"]["minimap2"].update(status="compatible"),
            lambda rows: rows[1].update(status="complete"),
            lambda rows: rows[-1].update(input="0"*64),
            lambda rows: rows[-1].update(results="0"*64),
            lambda rows: rows[-1].update(peak_bytes=p4.wk.LIMIT + 1),
            lambda rows: rows[-1]["stages"].update(validate=0),
            lambda rows: rows[5].pop("rescored"),
            lambda rows: rows.insert(2, rows.pop(1)),
        ):
            *rows, _ = map(json.loads, EVIDENCE.read_bytes().splitlines())
            mutate(rows)
            body = b"".join(p4.encode(r) + b"\n" for r in rows)
            with tempfile.TemporaryDirectory() as tmp, redirect_stdout(io.StringIO()):
                path = Path(tmp) / "bad"
                path.write_bytes(body + p4.encode(dict(sha256=p4.sha(body))) + b"\n")
                with self.assertRaises(ValueError):
                    p4.replay(path)


if __name__ == "__main__":
    unittest.main()
