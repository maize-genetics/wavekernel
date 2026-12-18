"""Offline P3 regression checks; no local inputs or native build."""
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import tempfile
import unittest

import wk_long_cli as cli


EVIDENCE = cli.DOC / "P3-cli-01.jsonl"


class CliReplay(unittest.TestCase):
    def test_development_run(self):
        with redirect_stdout(io.StringIO()):
            cli.replay(EVIDENCE)

    def test_resealed_corruption(self):
        for mutate in (
            lambda rows: rows.pop(),
            lambda rows: rows[0].update(unit="ms"),
            lambda rows: rows[0].update(fixtures="0" * 64),
            lambda rows: rows[1]["result"].__setitem__(0, 1),
            lambda rows: rows[-1].update(status="incomplete"),
            lambda rows: rows[-1].update(rows="0" * 64),
            lambda rows: rows[-1].update(inputs=["0" * 64] * 2),
            lambda rows: rows[-1].update(peak_bytes=cli.wk.LIMIT + 1),
        ):
            *rows, _ = map(json.loads, EVIDENCE.read_bytes().splitlines())
            mutate(rows)
            body = b"".join(cli.encode(r) + b"\n" for r in rows)
            with tempfile.TemporaryDirectory() as tmp, redirect_stdout(io.StringIO()):
                path = Path(tmp) / "invalid.jsonl"
                path.write_bytes(body + cli.encode(dict(sha256=cli.sha(body))) + b"\n")
                with self.assertRaises(ValueError):
                    cli.replay(path)

    def test_raw_path_before_compaction(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "paths.tsv"
            sample = (cli.DOC / "P3-sample.tsv").read_text().splitlines()
            for ops in ["1=2I2=", "1=2I", "1=2D2=", "1=2I2X"]:
                path.write_text(sample[0] + "\n" + sample[1].replace("1=2I2=", ops) + "\n")
                args = (path, [b"0\tGTTAC\tGAC"], [[0, 5, 3, 3]], True)
                if ops == "1=2I2=":
                    self.assertTrue(cli.wk.digest(cli.verify_tsv(*args)))
                else:
                    with self.assertRaises(ValueError):
                        cli.verify_tsv(*args)


if __name__ == "__main__":
    unittest.main()
