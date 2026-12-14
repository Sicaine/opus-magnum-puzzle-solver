"""Station search, periodic demonstrations and training-only layout sampling."""
import json
from pathlib import Path
import tempfile
import unittest

import numpy as np
import om
from oml.patterns import Patterns


class Orbit10Test(unittest.TestCase):
    def setUp(self):
        self.lib = om.Library()
        self.root = Path(__file__).resolve().parents[1]
        self.lib.load_leaderboard(str(self.root.parent / "src/leaderboard.json"))
        self.targets = {"lb:P014": 117, "lb:P016": 134, "lb:P026": 210,
                        "lb:P028": 198, "lb:P032": 284}

    def test_unseeded_station_search(self):
        for pid, target in self.targets.items():
            with self.subTest(pid=pid):
                result = json.loads(self.lib.solve(pid, "orbit@10", 200, 12345))
                self.assertLessEqual(result["sum"], target)
                check = json.loads(self.lib.evaluate(pid, json.dumps(result["solution"])))
                self.assertEqual(check["score"]["sum"], result["sum"])
                self.assertGreater(result["progress"]["stations"]["matched"], 0)

    def test_delayed_training_and_roundtrip(self):
        ids = list(self.targets)
        replay = om.Replay(10000)
        boards = self.lib.production_layouts(ids, replay, 96)
        self.assertEqual(len(boards), len(ids))
        rows = replay.pattern_examples(ids, 128)
        self.assertEqual([x[-1] for x in rows], list(self.targets.values()))
        self.assertEqual(rows[-1][-4:-2], [11, 91])
        self.assertEqual(replay.pattern_examples(ids[-1:], 128), rows[-1:])
        self.assertTrue(np.isfinite(Patterns(rows).scores(self.lib, boards)).all())
        for name in boards:
            for a in json.loads(self.lib.task_json(name))["layout"]["arms"]:
                self.assertFalse(a["tape"] or a["start"])
        cache = self.root / ".cache"
        cache.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=cache) as tmp:
            path = str(Path(tmp) / "demos.bin")
            replay.save_all(path)
            restored = om.Replay(10000)
            restored.load_more(path)
            self.assertEqual(rows, restored.pattern_examples(ids, 128))
        short = om.Replay(10000)
        self.lib.production_layouts(ids[-1:], short, 90)
        self.assertEqual(len(short), 0)

    def test_fixed_exam_sampling_is_opt_in_for_multi(self):
        def sample(**kwargs):
            names = self.lib.make_layouts_many(["lb:P028"], 32, 1234, 1, **kwargs)
            return [json.loads(self.lib.task_json(n))["layout"] for n in names]
        fixed = sample()
        self.assertEqual(fixed, sample(competitive=False))
        self.assertTrue(any(g["type"] == "multi" for s in sample(competitive=True)
                            for g in s["glyphs"]))
