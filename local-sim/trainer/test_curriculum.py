import unittest
from oml.curriculum import balance_programs, training_tasks, weights


class CurriculumTest(unittest.TestCase):
    def test_registry(self):
        registry = {"lbdemo:x": "lb:x", "lbdemo:y": "lb:y", "solver:7": "g7-1", "layout:1": "g1-1"}
        self.assertEqual(training_tasks(registry, ["g1-1"], ["lb:x"]),
                         {"lbdemo:x": "lb:x", "layout:1": "g1-1"})

    def test_mixed_programs(self):
        names = ["solver:g", "layout:g", "design:g", "layout:r", "result:x", "lbdemo:y", "layout:y"]
        mass = [2., 2., 3., 1., 0., 1., 1.]
        balance_programs(names, ["gen", "gen", "gen", "rich", None, "lb", "lb"], mass, .75)
        self.assertEqual(mass, [3., 1., 3., 1., 0., 1.5, .5])

    def test_mass(self):
        ids = {"lbdemo:x": "lb:x", "solver:1": "g1", "layout:1": "g1", "layout:2": "g2"}
        puzzles = {"g1": {"difficulty": 3}, "g2": {"difficulty": 10}}
        w = weights(list(ids), ids, puzzles, 2, 4, .2, .75)
        for actual, expected in zip(w, [.2, .6, .2, 0]):
            self.assertAlmostEqual(actual, expected)
        self.assertEqual(weights(["layout:1"], ids, puzzles, 2, 4, .2, .75), [1.])


if __name__ == "__main__":
    unittest.main()
