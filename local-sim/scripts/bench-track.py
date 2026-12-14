"""Offline straight-track experiment on frozen Evolution 7 machines. No training or race writes."""
import argparse
import copy
import json
from pathlib import Path
import tempfile
import subprocess
import base64

import om

ROOT = Path(__file__).resolve().parents[2]
CASES = Path(__file__).resolve().with_name("track-cases")


def candidates(sol):
    # These fixtures use equal-length expanded tapes, no halts, disjoint
    # horizontal tracks and no attempts to drive past the end of a track.
    arms = sol["arms"]
    period = len(arms[0]["tape"])
    busy = []
    for arm in arms:
        assert len(arm["tape"]) == period and 0 <= arm["start"] < period
        busy.append({(j + arm["start"]) % period for j, op in enumerate(arm["tape"]) if op != "O"})
    for i, arm in enumerate(arms):
        if "track" not in arm:
            continue
        path = arm["track"]["hexes"]
        assert all(y == 0 and x == path[0][0] + j for j, (x, y) in enumerate(path))
        edges = {}
        pos = arm["u"]
        for j, op in enumerate(arm["tape"]):
            end = pos + (op == "g") - (op == "t")
            assert path[0][0] <= end <= path[-1][0]
            if end != pos:
                edges.setdefault(min(pos, end), set()).add((j + arm["start"]) % period)
            pos = end
        assert pos == arm["u"]
        others = set().union(*(b for r, b in enumerate(busy) if r != i))
        for x, rides in sorted(edges.items()):
            yield i, x, rides, rides - others


def contract(sol, candidate):
    owner, x, rides, drop = candidate
    out = copy.deepcopy(sol)

    def shift(u):
        return u - int(u > x)

    for key in ["arms", "glyphs", "inputs", "outputs"]:
        for part in out[key]:
            part["u"] = shift(part["u"])
    for i, arm in enumerate(out["arms"]):
        if "track" in arm:
            path = arm["track"]["hexes"]
            arm["track"]["hexes"] = [[shift(u), v] for u, v in path if i != owner or u != x + 1]
        offset = arm["start"]
        arm["start"] -= sum(t < offset for t in drop)
        tape = []
        for j, op in enumerate(arm["tape"]):
            phase = (j + offset) % len(arm["tape"])
            if phase not in drop:
                tape.append("O" if i == owner and phase in rides else op)
        arm["tape"] = "".join(tape)
    return out


def search(lib, pid, sol, strategy, limit):
    def score(machine):
        replay = json.loads(lib.evaluate(pid, json.dumps(machine)))
        return replay["score"] if replay["ok"] else None

    best = score(sol)
    before = best
    trials = cuts = 0
    cursor = (0, 0)
    while trials < limit:
        options = list(candidates(sol))
        if strategy == "ranked":
            options.sort(key=lambda c: -len(c[3]))
        elif strategy == "sweep":
            # Stay on a successful seam, then continue downstream before
            # revisiting upstream failures on the changed machine.
            options.sort(key=lambda c: c[:2] < cursor)
        winner = None
        for option in options:
            if trials >= limit:
                break
            trials += 1
            candidate = contract(sol, option)
            result = score(candidate)
            if result and result["sum"] < best["sum"]:
                winner, best = candidate, result
                cursor = option[:2]
                if strategy != "best":
                    break
        if winner is None:
            break
        sol = winner
        cuts += 1
    print(pid, strategy, trials, cuts, before["sum"], best, flush=True)
    return sol


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--strategy", choices=["best", "first", "ranked", "sweep"], default="sweep")
    parser.add_argument("--limit", type=int, default=2000)
    parser.add_argument("--omsim", type=Path)
    args = parser.parse_args()
    lib = om.Library()
    board = ROOT / "src/leaderboard.json"
    lib.load_leaderboard(str(board))
    puzzles = {row["id"]: row for row in json.loads(board.read_text())}
    for path in sorted(CASES.glob("P*.json")):
        pid = "lb:" + path.stem
        sol = search(lib, pid, json.loads(path.read_text()), args.strategy, args.limit)
        if args.omsim:
            with tempfile.TemporaryDirectory(dir=ROOT / "local-sim/.cache") as tmp:
                puzzle = Path(tmp) / "case.puzzle"
                solution = Path(tmp) / "case.solution"
                puzzle.write_bytes(base64.b64decode(puzzles[path.stem]["file"]))
                solution.write_bytes(lib.solution_file(pid, json.dumps(sol), path.stem))
                subprocess.run([args.omsim, "-p", puzzle, "-m", "cost", "-m", "cycles",
                                "-m", "area", "-m", "overlap", "-i", solution], check=True)


if __name__ == "__main__":
    main()
