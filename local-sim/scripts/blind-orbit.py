"""Unseeded benchmark. No record solutions, training data or warm starts."""
import argparse
import base64
import json
import subprocess
import sys
import time
from pathlib import Path
import om

# Frozen before v11 development. All leaderboard holdouts except Hair Product,
# which was inspected during v10 development. Never fetch solutions here.
EXCLUDED = {"P016"}


def reserved(pid):
    return pid not in EXCLUDED and sum(map(ord, "lb:" + pid)) % 5 == 0


def worker(path, pid, key, ms, seed):
    # A native search slice may overrun its soft deadline. Isolate the
    # call so the parent can terminate it and still run the other solver.
    lib = om.Library()
    lib.load_leaderboard(path)
    start = time.monotonic()
    result = lib.solve(pid, key, int(ms), int(seed))
    print(json.dumps([result, round((time.monotonic() - start) * 1000, 1)]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ms", type=int, default=200)
    parser.add_argument("--seed", type=int, default=12345)
    parser.add_argument("--out", type=Path, help="export v11 matches and improvements for verification")
    parser.add_argument("--timeout", type=float, help="hard seconds per call including startup")
    args = parser.parse_args()
    timeout = args.timeout if args.timeout is not None else max(10, args.ms / 100)
    if timeout <= 0 or args.ms <= 0:
        parser.error("time budgets must be positive")
    if args.out:
        args.out.mkdir(parents=True, exist_ok=True)
    root = Path(__file__).resolve().parents[2]
    path = root / "src/leaderboard.json"
    lib = om.Library()
    lib.load_leaderboard(str(path))
    puzzles = [p for p in json.loads(path.read_text()) if reserved(p["id"])]
    rows = []
    for i, p in enumerate(puzzles):
        pid = "lb:" + p["id"]
        row = dict(id=pid, target=p["record"]["sum"], ms=args.ms, seed=args.seed)
        for version in ([10, 11] if i % 2 else [11, 10]):
            key = "orbit@" + str(version)
            start = time.monotonic()
            row[key] = None
            try:
                raw = subprocess.check_output(
                    [sys.executable, __file__, "--worker", str(path), pid, key,
                     str(args.ms), str(args.seed)], timeout=timeout, text=True)
            except subprocess.TimeoutExpired:
                row[key + "_ms"] = round((time.monotonic() - start) * 1000, 1)
                row[key + "_timeout"] = True
                continue
            result, row[key + "_ms"] = json.loads(raw)
            if result:
                data = json.loads(result)
                replay = json.loads(lib.evaluate(pid, json.dumps(data["solution"])))
                if not replay["ok"] or replay["score"]["sum"] != data["sum"]:
                    raise ValueError(f"{pid} failed replay")
                row[key] = data["sum"]
                if version == 11:
                    row["discovery"] = data["progress"]["discovery"]
                if args.out and version == 11 and data["sum"] <= row["target"]:
                    name = p["id"]
                    (args.out / (name + ".puzzle")).write_bytes(base64.b64decode(p["file"]))
                    blob = lib.solution_file(pid, json.dumps(data["solution"]), name)
                    (args.out / (name + ".solution")).write_bytes(blob)
        rows.append(row)
        print(json.dumps(row), flush=True)

    for key in ("orbit@10", "orbit@11"):
        solved = [r for r in rows if r[key] is not None]
        print(key, len(solved), "/", len(rows),
              "timeouts", sum(r.get(key + "_timeout", False) for r in rows),
              "matched", sum(r[key] == r["target"] for r in solved),
              "beat", sum(r[key] < r["target"] for r in solved), file=sys.stderr)
    pairs = [(r["orbit@11"], r["orbit@10"]) for r in rows
             if r["orbit@11"] is not None and r["orbit@10"] is not None]
    print("v11 wins/ties/losses on shared solves",
          [sum((a > b) - (a < b) == i for a, b in pairs) for i in (-1, 0, 1)],
          file=sys.stderr)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--worker"]:
        worker(*sys.argv[2:])
    else:
        main()
