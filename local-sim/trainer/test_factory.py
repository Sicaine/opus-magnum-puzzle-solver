import json
import unittest

import om
from oml.sample import factory_tasks


class FactoryTest(unittest.TestCase):
    def setUp(self):
        self.lib = om.Library()
        self.lib.add_generated(7, 24)

    def test_blank_macro_boards(self):
        names = factory_tasks(self.lib, "g7-3", 4, 17)
        self.assertTrue(names)
        self.assertLess(len(names), 4)
        self.assertCountEqual(names, self.lib.task_names("macro:"))
        prior, scores = self.lib.factory_scores("g7-3", names)
        self.assertTrue(0 <= prior <= 1)
        self.assertEqual(scores, sorted(scores, reverse=True))
        for name in names:
            task = json.loads(self.lib.task_json(name))
            self.assertTrue(all(not a["tape"] for a in task["layout"]["arms"]))
        with self.assertRaises(ValueError):
            self.lib.factory_scores("g7-1", names)

    def test_factory_teacher(self):
        replay = om.Replay(10000)
        sums = json.loads(replay.add_solver_runs(self.lib, ["g7-1", "g7-3"], "orbit@5", 50, 1, 512))
        self.assertIn("g7-1", sums)
        self.assertGreater(len(replay), 0)
