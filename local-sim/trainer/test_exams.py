from pathlib import Path
import tempfile
import unittest

from oml import exams
from oml.train import Trainer


class ExamTests(unittest.TestCase):
    def test_resume_only_matching_pass(self):
        cache = Path(__file__).resolve().parents[1] / ".cache"
        cache.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=cache) as d:
            ck = Path(d) / "ckpt-0001.pt"
            ck.touch()
            journal = exams.PassJournal(ck, [64, 256])
            key = journal.digest(["a", "b"])
            journal.save("sampled", key, {"p": {}}, 2)
            fresh = exams.PassJournal(ck, [64, 256])
            self.assertEqual(fresh.get("sampled", key), ({"p": {}}, 2))
            self.assertIsNone(fresh.get("sampled", journal.digest(["b", "a"])))
            self.assertIsNone(exams.PassJournal(ck, [32, 256]).get("sampled", key))
            journal.path.write_text("{")
            self.assertIsNone(exams.PassJournal(ck, [64, 256]).get("sampled", key))

    def test_recover_before_periodic_work(self):
        run = dict(stage="selfplay", checkpoints=[dict(id="latest")])
        self.assertEqual(exams.pending(run), "latest")
        run["checkpoints"][0]["eval"] = {"solve_rate": 0}
        self.assertIsNone(exams.pending(run))
        run["jobs"] = {"queued_exam": "next", "eval": {"state": "running", "checkpoint": "in_progress"}}
        self.assertEqual(exams.pending(run), "in_progress")

    def test_manual_test_restores_completed_groups_only(self):
        spec = dict(id="test-1", checkpoint="a", lookaheads=32, layouts=8, puzzles="heldout")
        rows = [{"pid": "p1"}]
        tests = [dict(spec, status="running", results=rows, total=2)]
        self.assertEqual(exams.manual_rows(tests, spec, ["p1", "p2"]), rows)
        self.assertEqual(exams.manual_rows(tests, spec, ["p2", "p1"]), [])
        self.assertEqual(exams.manual_rows(tests, dict(spec, layouts=4), ["p1", "p2"]), [])

    def test_chart_counts_unique_puzzles_before_extras(self):
        t = Trainer.__new__(Trainer)
        t.exam_solved, t.eval_state = set(), {}
        t.exam_progress({"a": 1}, 4, 8)
        t.exam_progress({"a": 1, "b": 1}, 6, 8)
        self.assertEqual(t.eval_state["puzzles_solved"], 2)
        t.eval_state["score_ready"] = True
        t.exam_progress({"c": 1}, 1, 8)
        self.assertEqual(t.eval_state["puzzles_solved"], 2)
