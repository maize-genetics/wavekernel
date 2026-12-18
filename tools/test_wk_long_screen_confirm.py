"""P4 confirmation guards; only development scores and mock trial clocks."""
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import wk_long as wk
import wk_long_screen_confirm as confirm


class Plan(unittest.TestCase):
    def test_fresh_ordered_inputs(self):
        manifest = confirm.protocol()["manifest"]
        rows = [row for panel in manifest.values() for row in panel]
        self.assertEqual(len({tuple(r["sha256"]) for r in rows}), 79)
        self.assertEqual(len({r["seed"] for r in rows}), 16)
        self.assertEqual(len({r["sha256"][1] for r in manifest["reuse"]}), 1)
        self.assertEqual(len({r["edit_seed"] for r in manifest["reuse"]}), 64)
        self.assertTrue(all(r["seed"] > confirm.screen.paths.SEED+51008 for r in rows))
        for panel in manifest:
            self.assertTrue(set(confirm.inputs(panel)).isdisjoint(confirm.inputs(panel, True)))

    def test_attestation_required(self):
        with patch.dict(os.environ, {}, clear=True):
            with self.assertRaisesRegex(ValueError, "operator"):
                confirm.launch(Path("absent"), "a")


class Offline(unittest.TestCase):
    def setUp(self):
        # Restrict mock rounds to the existing development mixed panel.
        meta, _, _, mixed, *_ = map(json.loads, wk.DOC.with_name("P4-screen.jsonl")
                                   .read_bytes().splitlines())
        patches = [
            patch.object(confirm, "PANELS", {"mixed": confirm.PANELS["mixed"]}),
            patch.object(confirm, "inputs", return_value=confirm.screen.pairs("mixed")),
        ]
        for p in patches:
            p.start()
            self.addCleanup(p.stop)
        meta.update(confirm.CONFIG, schema=confirm.SCHEMA, protocol=confirm.protocol(),
                    frozen_ns=meta["started_ns"], awake_ns=1, rehearsal_sha256="a"*64)
        self.records = [meta]
        h, *dev = mixed["rows"]
        methods = confirm.arms("mixed")
        for j, name in enumerate(confirm.guard.ROUNDS):
            mode, _, data = confirm.block(name, "mixed")
            rows = [dict(h, mode=mode, input_sha256=wk.sha(data), arms=methods)]
            for trial in range(13):
                k = (trial-2)//2 if 2 <= trial < 12 else 0
                order = methods[k:] + methods[:k]
                for arm in reversed(order) if trial % 2 else order:
                    row = next(r for r in dev if r["arm"] == arm and r["trial"] == trial)
                    if trial != 12:
                        row = dict(row, elapsed=[100 if arm == "unmasked" else 110])
                    rows.append(row)
            offset = (j+1)*(confirm.guard.REST+3*10**9)
            start, awake = meta["frozen_ns"]+offset, meta["awake_ns"]+offset
            self.records.append(dict(round=name, plan=wk.sha(wk.encode(meta)), command=["mock"],
                                     rested=True, before=meta["host"], after=meta["host"],
                                     start_ns=start, start_awake_ns=awake, end_ns=start+2*10**9,
                                     end_awake_ns=awake+2*10**9, wall_ns=2*10**9, peak_bytes=100,
                                     raw_sha256="c"*64, rows=rows))

    def replay(self):
        with TemporaryDirectory() as folder:
            wk.save_records(Path(folder), self.records)
            return confirm.replay(Path(folder)/"evidence.jsonl")

    def test_requires_both_rounds_against_all_controls(self):
        self.assertTrue(self.replay()["decisions"]["mixed"]["confirmed"])
        for row in self.records[2]["rows"][1:]:
            if row["arm"] == "length" and 2 <= row["trial"] <= 4:
                row["elapsed"] = [105]
        self.assertFalse(self.replay()["decisions"]["mixed"]["confirmed"])

    def test_missing_round(self):
        self.records.pop()
        with self.assertRaisesRegex(ValueError, "process"):
            self.replay()

    def test_missing_rest(self):
        self.records[2]["start_awake_ns"] -= 10**10
        with self.assertRaisesRegex(ValueError, "awake"):
            self.replay()

    def test_changed_order(self):
        self.records[2]["rows"][0]["oracle"].reverse()
        with self.assertRaisesRegex(ValueError, "oracle"):
            self.replay()

    def test_changed_screen_across_rounds(self):
        # Detach B from shared mock trace objects before mutation.
        self.records[2] = json.loads(wk.encode(self.records[2]))
        self.records[2]["rows"][-1]["traces"][0][0]["shift"] += 1
        with self.assertRaisesRegex(ValueError, "drift"):
            self.replay()

    def test_wrong_input(self):
        self.records[1]["rows"][0]["input_sha256"] = "b"*64
        with self.assertRaisesRegex(ValueError, "input"):
            self.replay()


if __name__ == "__main__":
    unittest.main()
