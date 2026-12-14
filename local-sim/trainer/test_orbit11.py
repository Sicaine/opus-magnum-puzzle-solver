import json
import unittest

import om


class DiscoveryTest(unittest.TestCase):
    def test_replay_and_transfer(self):
        lib = om.Library()
        lib.add_generated(7, 24)
        pid = "g7-3"
        row = json.loads(lib.solve(pid, "orbit@11", 220, 12345))
        self.assertIn("discovery", row["progress"])
        raw = json.dumps(row["solution"])
        guide = None
        samples = 0
        for _ in range(2):
            best = json.loads(lib.polish(pid, raw, 200, guide))
            self.assertLessEqual(best["sum"], row["sum"])
            replay = json.loads(lib.evaluate(pid, json.dumps(best["solution"])))
            self.assertTrue(replay["ok"])
            self.assertEqual(best["sum"], replay["score"]["sum"])
            self.assertGreater(best["guide"]["samples"], samples)
            guide = json.dumps(best["guide"])
            samples = best["guide"]["samples"]
