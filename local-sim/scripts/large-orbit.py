"""Large development case followed by fixed transfer cases. No imported solutions."""
import argparse
import json
import subprocess
import sys
import time
from pathlib import Path
import om

CASES = ["P221", "P042", "P280", "P295", "P313", "P262", "P279", "P067", "P294", "P072", "P312", "P306"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ms", type=int, default=500)
    parser.add_argument("--seed", type=int, default=12345)
    parser.add_argument("--timeout", type=float, default=8, help="hard seconds per run including worker startup")
    parser.add_argument("--worker", nargs=2, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.ms < 1 or args.timeout <= 0:
        parser.error("budgets must be positive")
    if args.worker:
        pid, key = args.worker
        start = time.monotonic()
        lib = om.Library()
        lib.load_leaderboard(str(Path(__file__).resolve().parents[2] / "src/leaderboard.json"))
        result = lib.solve(pid, key, args.ms, args.seed)
        row = dict(id=pid, runner=key, ms=args.ms, seed=args.seed, score=None)
        if result:
            data = json.loads(result)
            replay = json.loads(lib.evaluate(pid, json.dumps(data["solution"])))
            if not replay["ok"] or replay["score"]["sum"] != data["sum"]:
                raise ValueError(f"{pid} failed replay")
            row.update(score=replay["score"], how=data["how"])
        row["elapsed_ms"] = round((time.monotonic() - start) * 1000)
        print(json.dumps(row))
        return
    for i, case in enumerate(CASES):
        pid = "lb:" + case
        keys = ["orbit@11", "orbit@12", "evolution@6", "evolution@7"]
        for key in keys[i % 4:] + keys[:i % 4]:
            try:
                line = subprocess.check_output(
                    [sys.executable, __file__, "--ms", str(args.ms), "--seed", str(args.seed),
                     "--worker", pid, key], text=True, timeout=args.timeout)
                print(line.strip(), flush=True)
            except subprocess.TimeoutExpired:
                print(json.dumps(dict(id=pid, runner=key, ms=args.ms, seed=args.seed,
                                      score=None, timeout=True)), flush=True)


if __name__ == "__main__":
    main()
