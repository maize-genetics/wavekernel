"""P3 confirmation guard and replay tests. No scoring of fresh inputs."""
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import wk_long as wk
import wk_long_confirm as confirm


class Confirmation(unittest.TestCase):
    @unittest.skipUnless(sys.platform == "darwin", "M5 launch clock")
    def test_shared_awake_clock(self):
        start = confirm.awake_ns()
        child = subprocess.check_output(
            [sys.executable, "-B", "-c", "import wk_long_confirm as c; print(c.awake_ns())"],
            cwd=Path(__file__).resolve().parent)
        self.assertTrue(start <= int(child) <= confirm.awake_ns())

    def test_no_implicit_attestation(self):
        with patch.dict(os.environ, {}, clear=True):
            with self.assertRaisesRegex(ValueError, "operator"):
                confirm.launch(Path("absent"), "a")

    def test_new_background_per_input(self):
        rows = confirm.protocol()["manifest"]
        self.assertEqual(len({row["sha256"][0] for row in rows}), 8)
        self.assertTrue(all(row["seed"] > 20261218+227 for row in rows))
        self.assertTrue(set(confirm.inputs("selected")) < set(confirm.inputs("mixed")))
        self.assertTrue(set(confirm.inputs("mixed")).isdisjoint(confirm.inputs("mixed", True)))


class Offline(unittest.TestCase):
    def setUp(self):
        # Mock clocks and hosts, using only the old development vectors.
        meta, *runs, _ = map(json.loads, wk.DOC.with_name("P3-excess.jsonl").read_bytes().splitlines())
        original = confirm.inputs
        mock = patch.object(confirm, "inputs", side_effect=lambda panel, _=False: original(panel, True))
        mock.start()
        self.addCleanup(mock.stop)
        meta.update(schema=confirm.SCHEMA, protocol=confirm.protocol(), rehearsal_seed=meta.pop("seed"),
                    frozen_ns=meta["started_ns"], awake_ns=1000, rehearsal_sha256="b"*64)
        self.records = [meta]
        for j, name in enumerate(confirm.ROUNDS):
            rows = []
            for panel, arms in [("selected", confirm.ARMS), ("mixed", confirm.ARMS),
                                ("mixed", ["cap640"])]:
                mode, pairs, data = confirm.block(name, panel)
                results = [runs[i//2]["rows"][0]["oracle"][0] for i, _, _ in pairs]
                rows.append(dict(mode=mode, workers=1, unit="ns", wfa2="2.3.5", rustc=meta["rustc"],
                                 input_sha256=wk.sha(data), oracle=results, arms=arms, setup=1))
                if len(arms) == 1:
                    traces = [runs[i//2]["rows"][8]["traces"][0].copy() for i, _, _ in pairs]
                    rows.append(dict(arm="cap640", trial=0, wall=10**9, results=results, traces=traces))
                    continue
                for trial in range(12):
                    k = max(0, trial-2)//2
                    order = arms[k:] + arms[:k]
                    for arm in reversed(order) if trial % 2 else order:
                        rows.append(dict(trial=trial, arm=arm, wall=100 if arm == "cap640" else 110,
                                         results=results, traces=[]))
            offset = (j+1)*(confirm.REST+3*10**9)
            start, awake = meta["frozen_ns"]+offset, meta["awake_ns"]+offset
            self.records.append(dict(round=name, plan=wk.sha(wk.encode(meta)), rested=True,
                                     command=["mock"], before=meta["host"], after=meta["host"],
                                     start_ns=start, start_awake_ns=awake, end_ns=start+2*10**9,
                                     end_awake_ns=awake+2*10**9, peak_bytes=100, wall_ns=2*10**9,
                                     raw_sha256="a"*64, rows=rows))

    def replay(self):
        with TemporaryDirectory() as folder:
            wk.save_records(Path(folder), self.records)
            return confirm.replay(Path(folder)/"evidence.jsonl")

    def test_both_rounds_and_strict_threshold(self):
        self.assertTrue(self.replay()["decisions"]["selected"]["confirmed"])
        for row in self.records[2]["rows"][1:73]:
            if row["arm"] == "trim" and 2 <= row["trial"] <= 4:
                row["wall"] = 105
        result = self.replay()["decisions"]
        self.assertFalse(result["selected"]["confirmed"])
        self.assertTrue(result["mixed"]["confirmed"])

    def test_missing_b(self):
        self.records.pop()
        with self.assertRaisesRegex(ValueError, "process"):
            self.replay()

    def test_not_awake_long_enough(self):
        self.records[2]["start_awake_ns"] -= 10**10
        with self.assertRaisesRegex(ValueError, "awake"):
            self.replay()

    def test_unattested(self):
        self.records[1]["rested"] = False
        with self.assertRaisesRegex(ValueError, "rest"):
            self.replay()

    def test_wrong_input(self):
        self.records[2]["rows"][0]["input_sha256"] = "c"*64
        with self.assertRaisesRegex(ValueError, "input"):
            self.replay()

    def test_missing_restart(self):
        self.records[1]["rows"][-1]["traces"][6]["wfa_input"] = [0, 0]
        with self.assertRaisesRegex(ValueError, "recovery"):
            self.replay()


if __name__ == "__main__":
    unittest.main()
