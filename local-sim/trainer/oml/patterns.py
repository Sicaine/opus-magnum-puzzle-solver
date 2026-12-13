"""Small CPU priors rebuilt from replay when training data loads."""
import numpy as np


def ridge(x, y):
    center = x.mean(axis=0)
    scale = x.std(axis=0).clip(min=.2)
    z = (x - center) / scale
    mean = y.mean(axis=0)
    coef = np.linalg.solve(z.T @ z + 16 * np.eye(z.shape[1]), z.T @ (y - mean))
    return lambda v: ((v - center) / scale) @ coef + mean


class Patterns:
    """Predict hardware from chemistry alone, then loop properties given hardware.

    See rl/patterns.rs for the column order. Each target is log(1 + count).
    """
    def __init__(self, examples):
        rows = np.log1p(np.asarray(examples, dtype=np.float64))
        self.hardware = ridge(rows[:, :36], rows[:, 36:42])
        self.performance = ridge(rows[:, :46], rows[:, 46:49])

    def scores(self, lib, names):
        raw = np.frombuffer(lib.pattern_features(names), np.float32).reshape(-1, 46)
        x = np.log1p(raw)
        mismatch = np.abs(self.hardware(x[:, :36]) - x[:, 36:42]).sum(axis=1)
        period, reuse, total = self.performance(x).T
        return -total - .15 * mismatch - .1 * period + .05 * reuse
