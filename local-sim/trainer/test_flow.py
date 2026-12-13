import unittest

from oml import flow


class FlowTest(unittest.TestCase):
    def test_mix_and_sampling_density(self):
        settings = {"imitation": {"mix_leaderboard": .4, "mix_solver": .3, "mix_hindsight": .3},
                    "selfplay": {"macro_batch_share": .1}}
        counts = dict.fromkeys(flow.KINDS, 300_000)
        for n, share in flow.RAMP:
            counts["selfplay"] = n
            mix = flow.mix(counts, settings, "selfplay")
            self.assertAlmostEqual(mix["selfplay"], .9 * share)
            self.assertAlmostEqual(mix["macro"], .1)
            self.assertAlmostEqual(sum(mix.values()), 1)
            for k, w in zip(flow.KINDS, flow.weights(counts, mix)):
                self.assertAlmostEqual(w * counts[k], mix[k])
        self.assertEqual(flow.mix(counts, settings, "imitation")["selfplay"], 0)
        counts["solver"] = counts["macro"] = 0
        self.assertAlmostEqual(flow.mix(counts, settings, "selfplay")["selfplay"], .7)
        self.assertAlmostEqual(flow.own_share(75_000), .425)

    def test_reuse_counts_only_fresh_decisions_and_bounds_resume_burst(self):
        r = flow.Reuse()
        def ready(fresh, drawn, limit=8):
            return r.ready({"produced": fresh, "sampled": drawn, "by_source": {"selfplay": 900_000}}, limit, 2048)
        self.assertTrue(ready(900_000, 0))
        self.assertFalse(ready(900_000, 80_001))
        self.assertTrue(ready(900_001, 80_001))
        self.assertFalse(ready(900_001, 80_008))
        self.assertTrue(ready(900_001, 80_008, 0))

    def test_recovery_requires_earlier_better_comparable_exam(self):
        exam = dict(attempts=480, attempts_solved=34, lookaheads=64, layouts_per_puzzle=8,
                    classical_runner="same", classical_ms=5000)
        def row(i, solved, stage="selfplay", **extra):
            return {"id": str(i), "step": i, "stage": stage, "eval": dict(exam, attempts_solved=solved, **extra)}
        rows = [row(1, 42, "imitation"), row(2, 48, lookaheads=128), row(3, 34), row(12, 72)]
        self.assertIsNone(flow.better_checkpoint(rows, exam, 10))
        self.assertEqual(flow.better_checkpoint(rows + [row(4, 41), row(6, 39)], exam, 10), "4")


class TrainerFlowTest(unittest.TestCase):
    def setUp(self):
        from oml.train import Trainer
        self.t = Trainer.__new__(Trainer)
        self.t.stage = "selfplay"
        self.t.settings = {"selfplay": {"lookaheads": 16}}
        self.t.auto_sims = None
        self.t.reuse = flow.Reuse()

    def test_warmup_and_missing_history(self):
        t = self.t
        t.recovering = False
        def wait(n):
            return t.wait_reason({"produced": n, "sampled": 0, "by_source": {"selfplay": n}}, 2048)
        self.assertTrue(wait(9999))
        self.assertIsNone(wait(10000))
        t.recovering = True
        self.assertTrue(wait(10000))
        self.assertIsNone(wait(200000))
        self.assertFalse(t.recovering)
        self.assertEqual(t.macro_budget(), 8)
        t.settings["selfplay"]["macro_lookaheads"] = 32
        self.assertEqual(t.macro_budget(), 16)

    def test_inference_unsorts_partial_buckets(self):
        import numpy as np
        import torch
        t = self.t
        n = 1537
        t.max_tok, t.S, t.A = 11, 1, 2
        lengths = (np.arange(n, dtype=np.int32) * 7) % t.max_tok + 1
        tokens = np.arange(n * t.max_tok, dtype=np.uint8).reshape(n, t.max_tok)
        def model(x, p, nt, m):
            self.assertFalse(torch.is_grad_enabled())
            self.assertEqual(x.shape[1], int(nt.max()))
            return torch.stack((x[:, 0, 0], nt), 1).float(), nt.float()
        width = t.inference_width(n)
        order = np.argsort(lengths, kind="stable").astype(np.int32)
        parts = [order[i:i + width] for i in range(0, n, width)]
        buf = b"".join(tokens[idx, :lengths[idx].max()].tobytes() for idx in parts)
        pend = n, buf, bytes(len(buf) * 4), lengths.tobytes(), bytes(n * t.A), order.tobytes()
        logits, values = t.infer(model, torch.device("cpu"), pend)
        np.testing.assert_array_equal(values, lengths)
        np.testing.assert_array_equal(logits[:, 0], tokens[:, 0])
        np.testing.assert_array_equal(logits[:, 1], lengths)
