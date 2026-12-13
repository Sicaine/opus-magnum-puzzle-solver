"""One restart journal per run. Only whole, deterministic exam passes are reusable."""
import hashlib
import json


class InterruptedExam(Exception):
    pass


class PassJournal:
    def __init__(self, checkpoint, options):
        self.path = checkpoint.with_name("exam-progress.json")
        self.key = [1, checkpoint.name, checkpoint.stat().st_mtime_ns, options]
        self.passes = {}
        try:
            saved = json.loads(self.path.read_text())
            if saved["key"] == self.key and isinstance(saved["passes"], dict):
                self.passes = saved["passes"]
        except (OSError, ValueError, TypeError, KeyError):
            pass

    @staticmethod
    def digest(layouts):
        # Task names contain process-local serial numbers. Hash actual layouts in order.
        h = hashlib.sha256()
        for layout in layouts:
            h.update(layout.encode())
            h.update(b"\n")
        return h.hexdigest()

    def get(self, label, digest):
        entry = self.passes.get(label)
        if entry and entry["digest"] == digest:
            return entry["best"], entry["solved"]

    def save(self, label, digest, best, solved):
        self.passes[label] = dict(digest=digest, best=best, solved=solved)
        tmp = self.path.with_suffix(".tmp")
        tmp.write_text(json.dumps(dict(key=self.key, passes=self.passes)))
        tmp.replace(self.path)


def pending(run):
    """Retry interrupted work, or catch up a run that has never had a score."""
    jobs = run.get("jobs") or {}
    exam = jobs.get("eval") or {}
    if exam.get("state") == "running" and exam.get("checkpoint"):
        return exam["checkpoint"]
    if jobs.get("queued_exam"):
        return jobs["queued_exam"]
    checkpoints = run.get("checkpoints", [])
    if run["stage"] == "selfplay" and checkpoints and not any(c.get("eval") for c in checkpoints):
        return checkpoints[-1]["id"]


def manual_rows(tests, spec, ids):
    """Continue at a completed group boundary if the ordered puzzle set still matches."""
    for test in tests:
        if test["id"] != spec["id"] or test.get("status") != "running":
            continue
        if any(test.get(k) != spec.get(k) for k in ("checkpoint", "lookaheads", "layouts", "puzzles")):
            continue
        rows = test.get("results") or []
        if test.get("total") == len(ids) and [r["pid"] for r in rows] == ids[:len(rows)]:
            return rows.copy()
    return []
