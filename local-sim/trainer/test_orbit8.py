import collections
import json
from types import SimpleNamespace
import unittest

import om
from oml.train import Trainer


class ProgramTeacherTest(unittest.TestCase):
    def setUp(self):
        self.lib = om.Library()
        self.lib.add_generated(7, 24)
        self.pid = "g7-3"
        self.row = json.loads(self.lib.solve(self.pid, "orbit@8", 100, 12345))
        self.raw = json.dumps(self.row["solution"])
        self.replay = om.Replay(10000)

    def test_exact_program_or_reject(self):
        def accept(score, limit):
            return self.replay.add_verified_program(self.lib, self.pid, self.raw, score, limit)

        self.assertFalse(accept(self.row["sum"], 1))
        self.assertFalse(accept(self.row["sum"] + 1, 96))
        self.assertEqual(len(self.replay), 0)
        self.assertTrue(accept(self.row["sum"], 96))
        stats = json.loads(self.replay.stats())
        self.assertGreater(stats["by_source"]["solver"], 0)
        self.assertEqual(stats["produced"], 0)

    def test_teaching_scope_run_identity_and_duplicates(self):
        t = Trainer.__new__(Trainer)
        t.run, t.restarting = "test", False
        t.a = SimpleNamespace(max_len=96)
        t.settings = {"selfplay": {"macro_programs": False}}
        t.lib, t.replay = self.lib, self.replay
        t.taught_sums, t.teaching = {}, collections.Counter()
        t.mutation_guide = None
        t.techniques = om.TechniqueBook()
        t.teaching_ids = set()
        t.rates = {"polished": SimpleNamespace(add=lambda: None)}

        def teach(run="test"):
            t.polish_best(run, self.replay, self.pid, self.row["solution"], "macro", self.row["sum"])

        teach()
        t.teaching_ids.add(self.pid)
        teach()
        t.settings["selfplay"]["macro_programs"] = True
        teach("old-run")
        self.assertEqual(len(self.replay), 0)
        teach()
        self.assertGreater(len(self.replay), 0)
        teach()
        self.assertEqual(t.teaching["macro"], 1)

    def test_unequal_deliveries_fold_into_a_verified_loop(self):
        pid = "g7-1"
        seed = json.dumps({
            "arms": [{"len": 1, "rot": 1, "start": 0, "tape": "fdrafdraaaddfdra", "type": "arm1", "u": 0, "v": 0}],
            "glyphs": [], "inputs": [{"idx": 0, "rot": 1, "u": 0, "v": 1}],
            "outputs": [{"idx": 0, "rot": 0, "u": 1, "v": 0}]})
        self.assertEqual(json.loads(self.lib.evaluate(pid, seed))["score"]["sum"], 59)
        result = json.loads(self.lib.solve(pid, "orbit@8", 50, 12345, [seed]))
        self.assertGreater(result["progress"]["routing"]["improved"], 0)
        self.assertEqual(result["sum"], 49)
        self.assertTrue(self.replay.add_verified_program(self.lib, pid, json.dumps(result["solution"]), 49, 4))

    def test_macro_actor_winner_becomes_arm_demo(self):
        import numpy as np
        names = self.lib.add_macro_tasks([self.pid], 1, 1, 1)
        teacher = om.Replay(10000)
        stats = json.loads(teacher.add_macro_demos(self.lib, names, 1))
        self.assertEqual(stats["added"], 1)
        # Drive the actual macro actor with its teacher's unrotated choices.
        # Key on the board, since replay samples decisions in random order.
        batch = teacher.sample(128, 160, 1, False, 1)
        def rows(buf):
            return np.frombuffer(buf, np.uint8).reshape(128, -1)
        policy = {t.tobytes() + p.tobytes(): target.tobytes()
                  for t, p, target in zip(rows(batch[1]), rows(batch[2]), rows(batch[5]))}
        actor = om.SelfPlay(self.lib, names, 1, sims=0, threads=1, one_pass=True, max_len=30000)
        for _ in range(stats["decisions"] + 1):
            if not actor.advance():
                break
            _, tokens, positions, _, _ = actor.pending(160)
            actor.feed(policy[tokens + positions], bytes(4))
        winner, = json.loads(actor.drain())
        self.assertTrue(winner["outcome"]["ok"])
        self.assertTrue(self.replay.add_verified_program(
            self.lib, self.pid, json.dumps(winner["solution"]), winner["outcome"]["sum"], 96))
        counts = json.loads(self.replay.stats())["by_source"]
        self.assertEqual(counts["macro"], 0)
        self.assertGreater(counts["solver"], 0)
