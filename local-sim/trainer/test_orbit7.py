import json
import unittest

import numpy as np
import torch

import om
from oml.data import batch_tensors, obs_tensors, packed_tensors


class PackingTest(unittest.TestCase):
    def setUp(self):
        self.lib = om.Library()
        self.lib.add_generated(7, 24)
        c = json.loads(om.constants())
        self.S, self.A = c["n_slots"], c["n_act"]

    def compare_rows(self, packed, dense):
        for sl, chunk in packed["chunks"]:
            rows = packed["order"][sl].copy()
            size = int(dense[2][rows].max())
            for i, t in enumerate(chunk):
                expected = dense[i][rows]
                if i < 2:
                    expected = expected[:, :size]
                self.assertTrue(torch.equal(t, expected))

    def test_packed_training_matches_dense(self):
        r = om.Replay(10000)
        r.add_solver_runs(self.lib, ["g7-1", "g7-3", "g7-5"], "orbit@7", 75, 1, 512)
        args = (43, 128, 77, True, 2)
        raw = r.sample(*args)
        self.assertEqual(raw[0], 43)
        dense = batch_tensors(raw, 128, self.S, self.A, "cpu")
        for width in (1, 11, 64):
            sample = r.sample(*args, bucket=width)
            b = packed_tensors(sample, width, self.S, self.A, "cpu")
            order = b["order"].copy()
            np.testing.assert_array_equal(order, np.argsort(dense["ntok"].numpy(), kind="stable"))
            self.assertLess(len(sample[1]), len(raw[1]))
            self.compare_rows(b, [dense[k] for k in ("toks", "pos", "ntok", "mask")])
            for k in ("policy", "value"):
                self.assertTrue(torch.equal(b[k], dense[k][order]))
            np.testing.assert_array_equal(b["source"], dense["source"][order])

    def test_packed_pending_preserves_slots(self):
        tasks = self.lib.make_layouts("g7-3", 5, 17) + self.lib.make_layouts("g7-1", 5, 17)
        sp = om.SelfPlay(self.lib, tasks, 13, threads=2)
        n = sp.advance()
        self.assertGreater(n, 4)
        dense = obs_tensors(*sp.pending(128), 128, self.S, self.A, "cpu")
        for width in (4, n):
            b = packed_tensors(sp.pending(128, width), width, self.S, self.A, "cpu")
            self.compare_rows(b, dense)
            if width == n:
                np.testing.assert_array_equal(b["order"], np.arange(n))
