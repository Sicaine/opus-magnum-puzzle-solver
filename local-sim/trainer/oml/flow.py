"""Replay scheduling. Counts here are decisions, never episodes."""
KINDS = ("leaderboard", "solver", "hindsight", "selfplay", "macro")
FULL = 200_000
RAMP = ((0, 0.), (10_000, .10), (25_000, .20), (50_000, .35), (100_000, .50), (FULL, .70))


def own_share(n):
    for (lo, a), (hi, b) in zip(RAMP, RAMP[1:]):
        if n <= hi:
            return a + (b - a) * (n - lo) / (hi - lo)
    return RAMP[-1][1]


def mix(counts, settings, stage):
    im, sp = settings["imitation"], settings["selfplay"]
    demos = {k: im["mix_" + k] * min(1., counts[k] / FULL) for k in KINDS[:3]}
    own = own_share(counts["selfplay"]) if stage == "selfplay" else 0.
    macro = sp.get("macro_batch_share", .1) * min(1., counts.get("macro", 0) / FULL)
    shares = {k: v / (sum(demos.values()) or 1) * (1 - own) for k, v in demos.items()}
    shares["selfplay"] = own
    shares = {k: v * (1 - macro) for k, v in shares.items()}
    shares["macro"] = macro
    total = sum(shares.values()) or 1
    return {k: v / total for k, v in shares.items()}


def weights(counts, shares):
    return [shares[k] / max(1, counts.get(k, 0)) for k in KINDS]


class Reuse:
    """Bound bursts after a pause or checkpoint load. Count actual ordinary draws."""
    def __init__(self):
        self.last = None
        self.credit = 0

    def ready(self, stats, limit, batch):
        made, used = stats["produced"], stats["sampled"]
        if self.last is None or self.last[2] != limit or made < self.last[0] or used < self.last[1]:
            self.credit = min(10_000, stats["by_source"]["selfplay"]) * limit
        else:
            self.credit += (made - self.last[0]) * limit - (used - self.last[1])
        self.last = made, used, limit
        self.credit = min(self.credit, max(batch, 10_000 * limit))
        return not limit or self.credit > 0


def better_checkpoint(checkpoints, exam, step):
    """Only compare the fixed part of exams from this run at the same budget."""
    keys = ("attempts", "lookaheads", "layouts_per_puzzle", "classical_runner", "classical_ms")
    candidates = []
    for c in checkpoints:
        result = c.get("eval") or {}
        if c["stage"] != "selfplay" or c["step"] >= step or any(result.get(k) != exam[k] for k in keys):
            continue
        if result.get("attempts_solved", 0) > exam["attempts_solved"]:
            candidates.append((result["attempts_solved"], c["step"], c["id"]))
    return max(candidates)[2] if candidates else None
