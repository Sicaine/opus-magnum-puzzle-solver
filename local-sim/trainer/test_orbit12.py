import json
from pathlib import Path
import unittest

import numpy as np
import om
from oml.patterns import Patterns


class RadialTest(unittest.TestCase):
    def setUp(self):
        self.lib = om.Library()
        self.lib.load_leaderboard(str(Path(__file__).resolve().parents[2] / "src/leaderboard.json"))
        self.pid = "lb:P221"

    def test_runners(self):
        for key in ["orbit@12", "evolution@7"]:
            with self.subTest(key=key):
                row = json.loads(self.lib.solve(self.pid, key, 100, 12345))
                result = json.loads(self.lib.evaluate(self.pid, json.dumps(row["solution"])))
                self.assertEqual(result["outputs"], 6)
                self.assertLessEqual(result["score"]["sum"], 565)
                self.assertEqual(row["sum"], result["score"]["sum"])
                self.assertEqual(row["progress"]["exploration"]["feedTicks"], 52)

    def test_radial_training(self):
        replay = om.Replay(20000)
        names = self.lib.production_layouts([self.pid], replay, 96)
        self.assertEqual(len(names), 1)
        self.assertEqual(replay.pattern_examples([], 128), [])
        rows = replay.pattern_examples([self.pid], 128)
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0][52:55], [3, 6, 13])
        self.assertEqual(rows[0][63:66], [0, 3, 53])
        self.assertEqual(rows[0][-4:-2], [7, 53])
        self.assertEqual(rows[0][-1], 565)
        x = np.frombuffer(self.lib.pattern_features(names), np.float32)
        np.testing.assert_array_equal(x, rows[0][:60])
        self.assertTrue(np.isfinite(Patterns(rows).scores(self.lib, names)).all())
        arms = json.loads(self.lib.task_json(names[0]))["layout"]["arms"]
        self.assertTrue(all(not a["start"] and not a["tape"] for a in arms))

    def test_coordinated_policy_gradient(self):
        import torch
        from oml.data import packed_tensors
        from oml.model import losses

        r = om.Replay(20000)
        self.lib.production_layouts([self.pid], r, 96)
        batch = r.sample(512, 256, 7, bucket=32, intents=True)
        c = json.loads(om.constants())
        b = packed_tensors(batch, 32, len(c["slot_vocab"]), c["n_act"], "cpu")
        marked = b["assembly"]
        self.assertTrue(marked.any() and (~marked).any())
        self.assertTrue((b["intent"][marked] > 0).all())
        logits = torch.zeros_like(b["policy"], requires_grad=True)
        args = (logits, b["value"], b["policy"], b["value"])
        base = torch.autograd.grad(losses(*args)[0], logits)[0]
        weighted = torch.autograd.grad(losses(*args, assembly=marked)[0], logits)[0]
        torch.testing.assert_close(weighted[marked], base[marked] * 1.25)
        torch.testing.assert_close(weighted[~marked], base[~marked])

    def test_external_seed_checked_before_first_slice(self):
        names = self.lib.production_layouts([self.pid])
        layout = json.loads(self.lib.task_json(names[0]))["layout"]
        # A blank board cannot establish an incumbent.
        for key in ["orbit@12", "evolution@7"]:
            self.assertIsNone(self.lib.solve(self.pid, key, 0, 7, [json.dumps(layout)]))
        result = json.loads(self.lib.solve(self.pid, "orbit@12", 50, 7))
        for key in ["orbit@12", "evolution@7"]:
            seeded = self.lib.solve(self.pid, key, 0, 7, [json.dumps(result["solution"])])
            self.assertEqual(json.loads(seeded)["sum"], result["sum"])
