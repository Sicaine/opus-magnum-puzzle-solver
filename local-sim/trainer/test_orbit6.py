import json
import unittest

import numpy as np
import torch

import om
from oml.data import batch_tensors


class Orbit6Test(unittest.TestCase):
    def setUp(self):
        self.lib = om.Library()
        self.lib.add_generated(7, 24)

    def test_seed_and_training_polish(self):
        pid = "g7-3"
        seed = json.loads(self.lib.solve(pid, "orbit@5", 100, 12345))["solution"]
        for arm in seed["arms"]:
            arm["tape"] += "ad"
        raw = json.dumps(seed)
        before = json.loads(self.lib.evaluate(pid, raw))["score"]["sum"]
        polished = json.loads(self.lib.polish(pid, raw, 100))
        self.assertGreater(polished["joint_improvements"], 0)
        for result in (polished, json.loads(self.lib.solve(pid, "orbit@6", 50, 12345, [raw]))):
            actual = json.loads(self.lib.evaluate(pid, json.dumps(result["solution"])))
            self.assertTrue(actual["ok"])
            self.assertEqual(actual["score"]["sum"], result["sum"])
            self.assertLess(result["sum"], before)

    def test_replay_order(self):
        replay = om.Replay(10000)
        replay.add_solver_runs(self.lib, ["g7-1", "g7-3"], "orbit@6", 100, 1, 512)
        sample = replay.sample(31, 128, 7, True, 4)
        self.assertEqual(sample[0], 31)
        self.assertEqual(sample, replay.sample(31, 128, 7, True, 1))
        args = (sample, 128, len(sample[1]) // (31 * 128), len(sample[4]) // 31, "cpu")
        plain = batch_tensors(*args)
        order = np.argsort(np.frombuffer(sample[3], np.int32), kind="stable")
        packed = batch_tensors(*args, order)
        for k in ("toks", "pos", "ntok", "mask", "value", "policy"):
            self.assertTrue(torch.equal(plain[k][order], packed[k]), k)
        np.testing.assert_array_equal(plain["source"][order], packed["source"])

    def test_adaptive_only_for_confident_training(self):
        tasks = self.lib.make_layouts("g7-3", 3, 17)
        self.assertTrue(tasks)

        def episode(enabled, exam=False, gap=16):
            sp = om.SelfPlay(self.lib, tasks[:1], 1, sims=24, max_len=8, threads=1, one_pass=exam)
            sp.set_adaptive(enabled)
            calls = 0
            for _ in range(500):
                n = sp.advance()
                finished = json.loads(sp.drain())
                if finished:
                    return finished[0]["shortened"], calls
                if n:
                    mask = np.frombuffer(sp.pending(128)[4], np.uint8).reshape(n, -1)
                    logits = np.zeros(mask.shape, np.float32)
                    logits[np.arange(n), mask.argmax(1)] = gap
                    sp.feed(logits.tobytes(), np.zeros(n, np.float32).tobytes())
                    calls += n
            self.fail("no episode completed")

        self.assertEqual(episode(True, exam=True), episode(False, exam=True))
        self.assertEqual(episode(True, gap=0)[0], 0)
        self.assertEqual(episode(False)[0], 0)
        self.assertGreater(episode(True)[0], 0)
