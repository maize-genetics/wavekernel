"""Device-free P6 tests. Corrupt individual records after checksum verification."""
from copy import deepcopy
import json
from pathlib import Path
import tempfile
import unittest

import wk_long_dispatch as pilot
import wk_long_opportunity as work


class DispatchReplay(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.runs = pilot.replay(pilot.DEFAULT)
        cls.meta = json.loads(pilot.DEFAULT.read_bytes().splitlines()[0])

    def invalid(self, change, index=-1):
        record = deepcopy(self.runs[index])
        change(record["rows"])
        with self.assertRaises(ValueError):
            pilot.audit(self.meta, pilot.JOBS[index], record)

    def test_schedule_and_metadata(self):
        self.invalid(lambda rows: rows.pop(1))
        self.invalid(lambda rows: rows[0]["oracle"].reverse())
        self.invalid(lambda rows: rows[0].update(unit="ms"))
        self.invalid(lambda rows: rows[0].update(input_sha256="0"*64))
        self.invalid(lambda rows: rows[1].update(scores="0"*64))
        self.invalid(lambda rows: rows[2].update(trial=1))
        self.invalid(lambda rows: rows[0]["device"].update(cap=639))

    def test_status_and_recovery(self):
        def first(rows, arm):
            return next(r for r in rows[1:-1] if r["arm"] == arm)
        self.invalid(lambda rows: first(rows, "tiled")["raw"][0].__setitem__(1, 2))
        self.invalid(lambda rows: first(rows, "ordinary")["raw"].reverse())
        self.invalid(lambda rows: first(rows, "cap640")["stages"].update(recovered=[]))
        self.invalid(lambda rows: first(rows, "overlap")["stages"].update(residual=0))
        self.invalid(lambda rows: first(rows, "split")["stages"].update(bypass=0))
        self.invalid(lambda rows: first(rows, "tiled")["stages"]["phases"].update(waiting_ns=10**12))

    def test_repeated_inputs_chunk_and_pool(self):
        # Repeated backgrounds are not additional independent pairs.
        lines = pilot.synthetic(128).splitlines()
        self.assertEqual(len(set(lines)), 128)
        self.assertEqual(len({line.split(b"\t", 1)[1] for line in lines}), 64)
        self.invalid(lambda rows: rows[-1].update(scratch=128*298004), -2)
        self.invalid(lambda rows: rows[4]["stages"]["phases"].update(dispatches=1), -2)
        self.invalid(lambda rows: rows[4]["copies"].update(base_bytes=0), -2)

    def test_limits_are_not_interchangeable(self):
        tasks = [[1, 100000, 99713, 288], [2, 100000, 99712, 289],
                 [3, 100000, 100000, 289], [4, 100000, 94000, 6001],
                 [5, 100000, 93999, 6641], [6, 90000, 100000, 10641],
                 [7, 100000, 89999, 10002]]
        self.assertEqual(pilot.statuses("ordinary", tasks)[0], [[1, 1, 288], [3, 2, 0]])
        for arm in ("cap640", "tiled", "overlap", "split"):
            self.assertEqual(pilot.statuses(arm, tasks)[0], [[5, 1, 6641], [6, 3, 0]])


class OpportunityReplay(unittest.TestCase):
    def test_partition_and_p2_proofs(self):
        jobs, cases, schedules = work.replay(work.DEFAULT)
        self.assertEqual(len(schedules), 6)
        self.assertEqual({i for i, *_ in jobs}, set(range(16)))
        self.assertTrue(all(q or c for _, _, q, c in jobs))
        rejected = [r["id"] for r in cases["score"] if r["upper"] != r["cost"]]
        self.assertEqual(rejected, [2, 6, 9, 10, 11, 12])

    def test_shift_preserving_endpoints_is_not_the_same_chain(self):
        rows = list(map(json.loads, work.DEFAULT.read_bytes().splitlines()))
        spaces = rows[0]["spaces"]
        j = next(i for i, (q, _) in enumerate(spaces[:-1]) if q)
        spaces[j][0] -= 1
        spaces[j+1][0] += 1
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/"changed.jsonl"
            path.write_bytes(b"".join(pilot.encode(r)+b"\n" for r in rows))
            with self.assertRaisesRegex(ValueError, "changed partition"):
                work.replay(path)

    def test_predicted_not_certified(self):
        stats = work.summarize([(0, 0, 288, 288), (0, 1, 288, 287), (0, 2, 287, 0),
                                (0, 3, 288, 0), (0, 4, 14001, 8000)])
        self.assertEqual((stats["ordinary"], stats["guaranteed"], stats["tiled"]), (3, 2, 1))
        self.assertEqual(stats["one_sided"], 2)


if __name__ == "__main__":
    unittest.main()
