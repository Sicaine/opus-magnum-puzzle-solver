import json
import unittest

import om


class MotionTest(unittest.TestCase):
    def test_training_book_replays_a_shorter_machine(self):
        lib = om.Library()
        lib.add_generated(7, 24)
        book = "{}"
        for pid in ("g7-1", "g7-2"):
            sol = json.loads(lib.solve(pid, "orbit@12", 150, 12345))["solution"]
            if pid == "g7-2":
                sol["arms"][0]["tape"] = sol["arms"][0]["tape"].replace("f", "fOO")
            raw = json.dumps(sol)
            original = json.loads(lib.evaluate(pid, raw))["score"]["sum"]
            best = json.loads(lib.polish(pid, raw, 150, None, book))
            book = json.dumps(best["techniques"])
            self.assertTrue(best["techniques"]["entries"])
            replay = json.loads(lib.evaluate(pid, json.dumps(best["solution"])))
            self.assertEqual(replay["score"]["sum"], best["sum"])
        self.assertLess(best["sum"], original)
        self.assertGreater(best["techniques"]["transfers"], 0)
        self.assertGreater(best["techniques"]["saved"], 0)
        self.assertIsNone(json.loads(lib.polish(pid, raw, 5))["techniques"])
