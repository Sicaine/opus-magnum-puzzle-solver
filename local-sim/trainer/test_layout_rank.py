"""Run after rebuilding the om extension."""
import json
import unittest
import om
import torch
from oml.layout_rank import features, model, rank
from oml.sample import pickup_layouts


class LayoutRankTest(unittest.TestCase):
    def setUp(self):
        self.lib = om.Library()
        self.lib.add_generated(7, 24)
        self.names = pickup_layouts(self.lib, "g7-1", 8, 77)
        self.assertGreater(len(self.names), 1)

    def test_blank_assembly_boards(self):
        names = [name for i in range(1, 25) for name in self.lib.assembly_layouts(f"g7-{i}", 4, 17)]
        self.assertTrue(names)
        for name in names:
            arms = json.loads(self.lib.task_json(name))["layout"]["arms"]
            self.assertGreater(len(arms), 1)
            for arm in arms:
                self.assertFalse(arm.get("tape"))
                self.assertFalse(arm.get("start"))

    def test_features_preserve_batch_order(self):
        x = features(self.lib, self.names)
        singles = torch.cat([features(self.lib, [n]) for n in self.names])
        torch.testing.assert_close(x, singles)
        net = model(x.shape[1])
        for p in net.parameters():
            p.data.zero_()
        self.assertEqual(rank(self.lib, self.names, net), self.names)
        self.assertEqual(rank(self.lib, [], net), [])

    def test_labels_are_aligned(self):
        probe = self.lib.probe_layouts
        scores = probe(self.names, 180)
        self.assertEqual(scores, [probe([name], 180)[0] for name in self.names])
        self.assertTrue(any(scores))
        with self.assertRaises(KeyError):
            probe(["missing"], 180)


if __name__ == "__main__":
    unittest.main()
