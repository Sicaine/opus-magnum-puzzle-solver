"""Time weighted replay sampling before and after the buffer starts evicting.

Use the same small saved self-play file and arguments for each native build.
Repeating a file simulates a larger index, without adding diversity.
"""
import argparse
import hashlib
import json
from statistics import median
from time import perf_counter

import om


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("replay")
    parser.add_argument("--copies", type=int, default=1)
    parser.add_argument("--runs", type=int, default=30)
    parser.add_argument("--batch", type=int, default=2048)
    parser.add_argument("--threads", type=int, default=6)
    args = parser.parse_args()
    if min(args.runs, args.batch, args.threads, args.copies) < 1:
        parser.error("all counts must be positive")
    first = om.Replay(1 << 40)
    first.load_more(args.replay)
    if not len(first):
        parser.error("empty replay")
    capacity = len(first) * args.copies
    del first
    replay = om.Replay(capacity)
    for _ in range(args.copies):
        replay.load_more(args.replay)
    print(f"{len(replay):,} decisions")
    lib = om.Library()
    lib.add_generated(7, 24)
    # Insert 256 short, deterministic episodes per round. Time only
    # sampling, including any index rebuild triggered by eviction.
    program = json.dumps({
        "arms": [{"len": 1, "rot": 1, "start": 0, "tape": "fdra", "type": "arm1", "u": 0, "v": 0}],
        "glyphs": [], "inputs": [{"idx": 0, "rot": 1, "u": 0, "v": 1}],
        "outputs": [{"idx": 0, "rot": 0, "u": 1, "v": 0}]})
    digest = hashlib.sha256()
    for name in ("steady", "evicting"):
        times = []
        for i in range(args.runs + 4):
            if name == "evicting":
                for _ in range(256):
                    if not replay.add_solution(lib, "g7-1", program, 1., 3, 96):
                        raise RuntimeError("could not insert replay fixture")
            start = perf_counter()
            batch = replay.sample(args.batch, 160, i + 7, True, args.threads, [1.] * 5, 0.1, bucket=(args.batch + 3) // 4)
            elapsed = perf_counter() - start
            if i >= 4:
                times.append(elapsed * 1000)
                for buf in batch[1:]:
                    digest.update(buf)
        print(f"{name} median {median(times):.2f} ms")
    print("sample SHA-256", digest.hexdigest())


if __name__ == "__main__":
    main()
