"""Headless P4 replay checks with synthetic timings and locked real oracles."""
import unittest

import wk_tiled as tiled


class Tiled(unittest.TestCase):
    def test_work_model(self):
        jobs = tiled.inputs()["mixed"][1]
        work = tiled.model(jobs)
        self.assertEqual((work["cells"], work["tiles"], work["longest_tiles"]),
                         (25125903, 99871, 17375))
        self.assertEqual(work["staging_payload_bytes"], 141112)
        self.assertEqual(work["scratch_bytes"], 10430140)

    def test_incomplete_changed_and_misordered(self):
        panels = tiled.inputs()
        records = [dict(type="p4", profile="release", session=1, adapter="Apple M5",
                        workers=10, cap=640, lanes=256, warmups=2, trials=10,
                        scratch_per_pair=298004, workgroup_bytes=2112,
                        limits=dict(storage=16384, buffer=2**28, binding=2**27,
                                    x=256, invocations=256, groups=65535),
                        cold_ns=dict(single=1, pool=1, metal=1))]
        for cell, (counts, _) in tiled.PANELS.items():
            records.append(panels[cell][0])
            for n in counts:
                for repeat in range(12):
                    for arm in tiled.order(repeat, tiled.ARMS):
                        records.append(dict(type="call", n=n, repeat=repeat, arm=arm,
                                            elapsed_ns=106 if arm == "metal" else 100,
                                            misses=[], verified=True))
        self.assertEqual(tiled.audit(records, panels)[35]["paired"]["losses"], 10)
        for bad in (records[:-1], records[1:], records + records[-1:]):
            with self.assertRaises(ValueError):
                tiled.audit(bad, panels)
        for i, change in [(0, dict(cap=288)), (1, dict(checksum="changed")),
                          (1, dict(scores=records[1]["scores"][::-1])), (2, dict(arm="metal")),
                          (3, dict(misses=[1])), (7, dict(verified=False)), (98, dict(elapsed_ns=0))]:
            bad = records.copy()
            bad[i] = dict(records[i], **change)
            with self.subTest(change=change), self.assertRaises(ValueError):
                tiled.audit(bad, panels)


if __name__ == "__main__":
    unittest.main()
