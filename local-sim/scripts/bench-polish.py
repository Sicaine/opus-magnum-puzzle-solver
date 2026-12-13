"""Save one corpus of Orbit v5 winners, then replay identical inputs across native builds."""
import argparse
import json
from pathlib import Path

import om


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("--ms", type=int, default=50)
    args = parser.parse_args()
    lib = om.Library()
    puzzles = []
    for seed in (7, 37, 83):
        lib.add_generated(seed, 24)
        puzzles.extend(f"g{seed}-{i}" for i in range(1, 25))
    if not args.corpus.exists():
        rows = [json.loads(lib.solve(pid, "orbit@5", 50, 12345) or "null") for pid in puzzles]
        args.corpus.parent.mkdir(parents=True, exist_ok=True)
        with args.corpus.open("x") as f:
            json.dump(rows, f)
    rows = json.loads(args.corpus.read_text())
    savings = []
    joint = 0
    for pid, row in zip(puzzles, rows, strict=True):
        if row is None:
            continue
        raw = json.dumps(row["solution"])
        before = json.loads(lib.evaluate(pid, raw))["score"]["sum"]
        result = json.loads(lib.polish(pid, raw, args.ms))
        after = json.loads(lib.evaluate(pid, json.dumps(result["solution"])))["score"]["sum"]
        if before != row["sum"] or after != result["sum"] or after > before:
            raise ValueError(f"{pid} failed replay or got worse")
        joint += result.get("joint_improvements", 0)
        savings.append(before - after)
    print(f"{sum(x > 0 for x in savings)}/{len(savings)} improved, "
          f"{sum(savings)} Sum saved, {joint} joint edits accepted")


if __name__ == "__main__":
    main()
