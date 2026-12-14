"""Unseeded benchmark. No record solutions, training data or warm starts."""
import argparse
import json
from pathlib import Path
import om

# Frozen before v11 development. All leaderboard holdouts except Hair Product,
# which was inspected during v10 development. Never fetch solutions here.
EXCLUDED = {"P016"}
def reserved(pid):
    return pid not in EXCLUDED and sum(map(ord, "lb:" + pid)) % 5 == 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ms", type=int, default=200)
    parser.add_argument("--seed", type=int, default=12345)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    path = root / "src/leaderboard.json"
    lib = om.Library()
    lib.load_leaderboard(str(path))
    puzzles = [p for p in json.loads(path.read_text()) if reserved(p["id"])]
    for i, p in enumerate(puzzles):
        pid = "lb:" + p["id"]
        row = dict(id=pid, target=p["record"]["sum"], ms=args.ms, seed=args.seed)
        for version in ([10, 11] if i % 2 else [11, 10]):
            key = "orbit@" + str(version)
            result = lib.solve(pid, key, args.ms, args.seed)
            row[key] = None
            if result:
                data = json.loads(result)
                replay = json.loads(lib.evaluate(pid, json.dumps(data["solution"])))
                if not replay["ok"] or replay["score"]["sum"] != data["sum"]:
                    raise ValueError(f"{pid} failed replay")
                row[key] = data["sum"]
        print(json.dumps(row), flush=True)


if __name__ == "__main__":
    main()
