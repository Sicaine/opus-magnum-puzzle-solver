"""Integration with the native extension and the fixed leaderboard puzzles."""
import json
from pathlib import Path
import unittest

import numpy as np
import torch

import om
from oml.data import packed_tensors
from oml.model import Net
from oml.patterns import Patterns


class Orbit9Test(unittest.TestCase):
    def setUp(self):
        self.lib = om.Library()
        self.lib.load_leaderboard(str(Path(__file__).resolve().parents[2] / "src/leaderboard.json"))
        self.ids = ["lb:P008", "lb:P010"]

    def test_from_scratch(self):
        for pid, expected in zip(self.ids, [148, 163]):
            win = json.loads(self.lib.solve(pid, "orbit@9", 200, 1))
            self.assertLessEqual(win["sum"], expected)
            checked = json.loads(self.lib.evaluate(pid, json.dumps(win["solution"])))
            self.assertEqual(win["sum"], checked["score"]["sum"])
            self.assertGreater(sum(win["progress"]["production"]["tried"]), 0)

    def test_teachers_and_packed_labels(self):
        r = om.Replay(10000)
        names = self.lib.production_layouts(self.ids, r, 128)
        self.assertEqual(len(names), 2)
        for name in names:
            arms = json.loads(self.lib.task_json(name))["layout"]["arms"]
            self.assertTrue(all(not a["start"] and not a["tape"] for a in arms))
        self.assertEqual(r.pattern_examples([], 128), [])
        # Delayed starts retain the true loop without teaching a false END.
        rows = r.pattern_examples(self.ids, 128)
        self.assertEqual(len(rows), 2)
        self.assertEqual(rows[1][-4:-2], [2, 40])
        self.assertEqual(rows[1][-1], 163)
        self.assertEqual(rows[0][-3:], [61, 9.5, 148])
        self.assertTrue(np.isfinite(Patterns(rows).scores(self.lib, names)).all())
        sample = r.sample(512, 128, 42, bucket=32, intents=True)
        self.assertEqual(sample, r.sample(512, 128, 42, threads=1, bucket=32, intents=True))
        c = json.loads(om.constants())
        b = packed_tensors(sample, 32, len(c["slot_vocab"]), c["n_act"], "cpu")
        self.assertEqual(set(b["intent"].tolist()), set(range(5)))
        action = b["policy"].argmax(-1)
        self.assertTrue((action[b["intent"] == 4] == c["actions"].index("r")).all())
        model = Net(c["slot_vocab"], c["n_act"], "tiny")
        old = {k: v for k, v in model.state_dict().items() if not k.startswith("handling.")}
        model.load_state_dict(old)
        sl, inputs = b["chunks"][0]
        logits, value, handling = model(*inputs, handling=True)
        self.assertEqual(handling.shape, (32, 4))
        torch.nn.functional.cross_entropy(handling, b["intent"][sl] - 1, ignore_index=-1,
                                          reduction="sum").backward()
        self.assertGreater(model.handling.weight.grad.abs().sum().item(), 0)
