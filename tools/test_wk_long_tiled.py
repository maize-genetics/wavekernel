"""P5B device-free replay, including resealed damage to chunk evidence."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import wk_long as wk
import wk_long_tiled as tiled


EVIDENCE = wk.DOC.with_name("P5-tiled.jsonl")


class Replay(unittest.TestCase):
    def setUp(self):
        self.meta, self.edges, self.selected, _ = map(json.loads, EVIDENCE.read_bytes().splitlines())

    def reject(self, message):
        with TemporaryDirectory() as folder:
            path = Path(folder)
            wk.save_records(path, [self.meta, self.edges, self.selected])
            with self.assertRaisesRegex(ValueError, message):
                tiled.replay(path / "evidence.jsonl")

    def test_replay(self):
        edges, selected = tiled.replay(EVIDENCE)
        self.assertEqual(edges["rows"][1]["misses"], [8, 9])
        self.assertEqual(edges["rows"][-3]["misses"], [0, 128])
        self.assertEqual(selected["rows"][-1]["scratch"], 64*298004)

    def test_changed_grant(self):
        self.edges["rows"][0]["device"]["granted"]["buffer"] = 64*298004-1
        self.reject("capacity")

    def test_wrong_retained_size(self):
        self.edges["rows"][-1]["scratch"] = 298004
        self.reject("retained")

    def test_missed_tile(self):
        self.selected["rows"][0]["work"][0][1] -= 1
        self.reject("tile count")

    def test_false_exhaustion_at_limit(self):
        self.edges["rows"][1]["misses"].insert(0, 7)
        self.reject("status")

    def test_missing_recovery(self):
        self.edges["rows"][-3]["recovery_ns"] = 0
        self.reject("recovery")

    def test_local_instead_of_global_index(self):
        self.edges["rows"][4]["misses"] = [0, 0]
        self.reject("status")

    def test_bad_partial_chunk(self):
        self.edges["rows"][-3]["dispatches"] = 2
        self.reject("chunk")

    def test_cpu_only_tiled_result(self):
        self.selected["rows"][4]["dispatches"] = 0
        self.reject("route")

    def test_missing_trial(self):
        self.selected["rows"].pop(-2)
        self.reject("incomplete")

    def test_wrong_workers(self):
        self.selected["rows"][0]["workers"] = 1
        self.reject("configuration")


if __name__ == "__main__":
    unittest.main()
