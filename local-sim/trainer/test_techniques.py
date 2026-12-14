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

    def test_mutation_creates_a_verified_child_in_training(self):
        lib = om.Library()
        lib.add_generated(7, 24)
        source = json.loads(lib.solve("g7-3", "orbit@12", 150, 12345))["solution"]
        parent = json.loads(lib.polish("g7-3", json.dumps(source), 150, None, "{}"))["techniques"]
        self.assertEqual(parent["entries"][0]["moves"], "aa")
        target = json.loads(lib.solve("g7-2", "orbit@12", 150, 12345))["solution"]
        arm = target["arms"][0]
        arm["tape"] = arm["tape"].replace("f", "fOOOOOOOO")
        result = json.loads(lib.polish("g7-2", json.dumps(target), 250, None, json.dumps(parent)))
        book = result["techniques"]
        child = next(x for x in book["entries"] if x["moves"] == "a")
        self.assertEqual(child["lineage"], {"method": "mutation", "parents": ["aa"], "generation": 1})
        self.assertGreaterEqual(book["evolved"], 1)
        replay = json.loads(lib.evaluate("g7-2", json.dumps(result["solution"])))
        self.assertEqual(result["sum"], replay["score"]["sum"])
