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

    def test_native_book_checkpoint_and_isolation(self):
        lib = om.Library()
        lib.add_generated(7, 24)
        book = om.TechniqueBook("{}")
        pid = "g7-1"
        raw = json.dumps(json.loads(lib.solve(pid, "orbit@12", 150, 12345))["solution"])
        result = json.loads(lib.polish(pid, raw, 50, native=book))
        self.assertIsNone(result["techniques"])
        self.assertEqual(result["motion_status"], json.loads(book.status()))
        self.assertGreater(result["motion_status"]["count"], 0)
        self.assertEqual(result["motion_status"]["limit"], 4096)
        snapshot = book.snapshot()
        restored = om.TechniqueBook(snapshot)
        self.assertEqual(json.loads(restored.snapshot()), json.loads(snapshot))
        self.assertEqual(json.loads(om.TechniqueBook().status())["count"], 0)
        with self.assertRaises(ValueError):
            lib.polish(pid, raw, 10, techniques=snapshot, native=restored)

    def test_thread_budget(self):
        from oml.train import simulator_threads
        self.assertEqual(simulator_threads(24, 0), 23)
        self.assertEqual(simulator_threads(24, 6), 17)
        self.assertEqual(simulator_threads(24, 24), 11)
        self.assertEqual(simulator_threads(24, 6, 12), 12)
        self.assertEqual(simulator_threads(1, 1), 1)

    def test_large_book_reuses_native_state_and_returns_compact_status(self):
        lib = om.Library()
        lib.add_generated(7, 24)
        pid = "g7-2"
        raw = json.dumps(json.loads(lib.solve(pid, "orbit@12", 150, 12345))["solution"])
        entries = [dict(moves="a" + "".join("aq"[(i >> bit) & 1] for bit in range(12)),
                        source=str(i), name="Synthetic", runner="orbit@12", cargo=2,
                        attempts=5, wins=0) for i in range(4096)]
        book = om.TechniqueBook(json.dumps({"entries": entries}))
        result = json.loads(lib.polish(pid, raw, 50, native=book))
        status = result["motion_status"]
        self.assertEqual(status["count"], 4096)
        self.assertNotIn("entries", status)
        self.assertIsNone(result["techniques"])
        self.assertEqual(json.loads(book.status()), status)
        self.assertGreater(json.loads(book.snapshot())["replacements"], 0)

    def test_training_insights_are_checkpointed_and_private(self):
        lib = om.Library()
        lib.add_generated(7, 24)
        book = om.TechniqueBook()
        for pid in ("g7-1", "g7-2"):
            sol = json.loads(lib.solve(pid, "orbit@12", 150, 12345))["solution"]
            if pid == "g7-2":
                sol["arms"][0]["tape"] = sol["arms"][0]["tape"].replace("f", "fOO")
            lib.polish(pid, json.dumps(sol), 150, native=book)
        report = json.loads(book.insights())
        self.assertGreater(report["week"]["saved"], 0)
        self.assertGreater(report["predictor"]["samples"], 0)
        self.assertEqual(len(report["hours"]["series"]), 24)
        self.assertEqual(len(report["quarter"]["series"]), 90)
        saved = om.TechniqueBook(book.snapshot())
        self.assertEqual(json.loads(saved.insights())["week"]["rows"], report["week"]["rows"])
        self.assertEqual(json.loads(om.TechniqueBook().insights())["predictor"]["samples"], 0)
