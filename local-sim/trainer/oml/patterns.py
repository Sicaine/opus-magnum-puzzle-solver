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
        # Geometry of the product is known even before choosing hardware.
        chemistry = np.r_[0:36, 52:55]
        self.chemistry = chemistry
        self.hardware = ridge(rows[:, chemistry], rows[:, 36:42])
        self.stations = ridge(rows[:, chemistry], rows[:, np.r_[46:52, 55:60]])
        # Six process labels and startup are training targets only.
        self.process = ridge(rows[:, :60], rows[:, 60:67])
        self.performance = ridge(rows[:, :67], rows[:, 67:70])

    def scores(self, lib, names):
        raw = np.frombuffer(lib.pattern_features(names), np.float32).reshape(-1, 60)
        x = np.log1p(raw)
        chemistry = x[:, self.chemistry]
        mismatch = np.abs(self.hardware(chemistry) - x[:, 36:42]).sum(axis=1)
        mismatch += .5 * np.abs(self.stations(chemistry) - x[:, np.r_[46:52, 55:60]]).sum(axis=1)
        process = self.process(x).clip(0, np.log1p(3000))
        period, reuse, total = self.performance(np.column_stack((x, process))).T
        parallel, _, _, _, travel, cadence, _ = process.T
        return (-total - .15 * mismatch - .1 * period + .05 * reuse
                + .04 * parallel - .04 * travel - .08 * cadence)
