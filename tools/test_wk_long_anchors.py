"""Offline Epic 6 P2 regressions. No assemblies, compiler or device required."""
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import tempfile
import unittest

import wk_long_anchors as p2


EVIDENCE = p2.DOC / "P2-anchors-01.jsonl"


class AnchorReplay(unittest.TestCase):
    def test_development_pilot(self):
        with redirect_stdout(io.StringIO()):
            p2.replay(EVIDENCE)

    def corrupt(self, mutate):
        meta, *runs, _ = map(json.loads, EVIDENCE.read_bytes().splitlines())
        mutate(runs)
        # Reseal so each test must fail a semantic check.
        body = b"".join(p2.wk.encode(r) + b"\n" for r in [meta, *runs])
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "bad.jsonl"
            path.write_bytes(body + p2.wk.encode(dict(sha256=p2.sha(body))) + b"\n")
            with self.assertRaises(ValueError):
                p2.replay(path)

    def test_missing_trial_and_corrupt_schedule(self):
        self.corrupt(lambda runs: runs.pop())
        self.corrupt(lambda runs: runs[0]["rows"][0]["results"].reverse())
        self.corrupt(lambda runs: runs[2]["rows"][0]["order"].reverse())
        self.corrupt(lambda runs: runs[0]["rows"][0].update(unit="ms"))
        self.corrupt(lambda runs: runs[0]["rows"][0].update(input_sha256="0"*64))

    def test_candidate_is_never_an_exact_result(self):
        def case(runs, mode):
            return runs[p2.ORDER.index((1, mode))]["rows"][0]["cases"][11]
        self.corrupt(lambda runs: case(runs, "candidate").update(cost=40963))
        self.corrupt(lambda runs: case(runs, "candidate")["features"].update(anchors_sha256="0"*64))
        self.corrupt(lambda runs: case(runs, "score").update(decision="certified"))
        self.corrupt(lambda runs: case(runs, "score").update(decision="exhausted"))
        self.corrupt(lambda runs: case(runs, "path").update(recovery_ns=0))
        self.corrupt(lambda runs: case(runs, "path").update(upper=40963))

    def test_raw_operations_before_compaction(self):
        case = dict(cost=3, cigar=[3, "1=2I2="], features=None)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "raw"
            pairs = [(b"GTTAC", b"GAC")]
            for cigar in ["1=2I2=", "1=2I", "1=2D2=", "1=2I2X"]:
                case["cigar"][1] = cigar
                path.write_bytes(b"P2 " + p2.wk.encode(dict(mode="path", cases=[case])))
                if cigar == "1=2I2=":
                    row, = p2.compact(path, pairs)
                    self.assertEqual(row["cases"][0]["cigar"], [3, p2.sha(cigar.encode())])
                else:
                    with self.assertRaises(ValueError):
                        p2.compact(path, pairs)


if __name__ == "__main__":
    unittest.main()
