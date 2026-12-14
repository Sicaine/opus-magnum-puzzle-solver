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
        # Learn which local arrangements occur in working machines. Timing is
        # a target, never an input from the answer when ranking a blank board.
        self.stations = ridge(rows[:, :36], rows[:, 46:52])
        self.startup = ridge(rows[:, :52], rows[:, 52:53])
        self.performance = ridge(rows[:, :53], rows[:, 53:56])

    def scores(self, lib, names):
        raw = np.frombuffer(lib.pattern_features(names), np.float32).reshape(-1, 52)
        x = np.log1p(raw)
        mismatch = np.abs(self.hardware(x[:, :36]) - x[:, 36:42]).sum(axis=1)
        mismatch += .5 * np.abs(self.stations(x[:, :36]) - x[:, 46:52]).sum(axis=1)
        startup = self.startup(x).clip(0, np.log1p(96))
        period, reuse, total = self.performance(np.column_stack((x, startup))).T
        return -total - .15 * mismatch - .1 * period + .05 * reuse
