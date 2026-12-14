"""Solve the training puzzles with the classical solvers and keep every machine as a demonstration.

    python -m oml.demos --threads 12                # about 2.5 h at 5 s per puzzle and solver
    python -m oml.demos --limit 24 --ms 300 --out /tmp/demos.jsonl

Writes one JSON object per line (pid, rid, sum, solution) to runs/solver-demos.jsonl, which the trainer loads
when it starts. Finished (puzzle, solver) pairs are skipped on the next run, so it can stop and resume at any
time. Held-out puzzles are never solved here. Keep --threads below the core count while training runs.
"""
from __future__ import annotations

import argparse
import json
import os
import random
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import om

from .data import is_holdout_lb

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
RUNNERS = ["width@1", "planner@3", "hybrid@1", "evolution@3"]
EVAL_GEN_SEED = 7


def training_puzzles(lib, lb_json, gen_seeds):
    lib.load_leaderboard(str(lb_json))
    for s in range(1, gen_seeds + 1):
        if s != EVAL_GEN_SEED:
            lib.add_generated(s, 24)
    return [p["id"] for p in json.loads(lib.puzzles_json()) if p["supported"] and not (p["id"].startswith("lb:") and is_holdout_lb(p["id"]))]


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--out", default=str(Path(os.environ.get("OML_RUNS") or REPO / "local-sim" / "runs") / "solver-demos.jsonl"))
    p.add_argument("--leaderboard-json", default=str(REPO / "src" / "leaderboard.json"))
    p.add_argument("--runners", default=",".join(["orbit@12", "evolution@7", "orbit@11", "orbit@10", "orbit@9", "orbit@8", "orbit@7", "orbit@6", "orbit@5", "orbit@4", *RUNNERS]))
    p.add_argument("--threads", type=int, default=12)
    p.add_argument("--ms", type=float, default=5000, help="search time per puzzle and solver")
    p.add_argument("--gen-seeds", type=int, default=200, help="as the trainer's profile")
    p.add_argument("--limit", type=int, default=0, help="only this many puzzles")
    a = p.parse_args(argv)
    lib = om.Library()
    ids = training_puzzles(lib, a.leaderboard_json, a.gen_seeds)
    random.Random(1).shuffle(ids)  # a partial file still covers every family and difficulty
    if a.limit:
        ids = ids[:a.limit]
    out = Path(a.out)
    done = set()
    if out.exists():
        for line in out.read_text().splitlines():
            try:
                r = json.loads(line)
                done.add((r["pid"], r["rid"]))
            except ValueError:
                pass  # a line cut short by a stop
    done |= {tuple(x.split("\t")) for x in (out.with_suffix(".unsolved").read_text().splitlines() if out.with_suffix(".unsolved").exists() else [])}
    jobs = [(pid, rid) for pid in ids for rid in a.runners.split(",") if (pid, rid) not in done]
    print(f"{len(ids)} puzzles, {len(jobs)} solver runs to do, {len(done)} done, about {len(jobs) * a.ms / 1000 / a.threads / 3600:.1f} h on {a.threads} threads", flush=True)
    lock, t0 = threading.Lock(), time.time()
    count = {"solved": 0, "unsolved": 0}

    def run(job):
        pid, rid = job
        r = lib.solve(pid, rid, a.ms, sum(map(ord, pid + rid)) + 1)
        with lock:
            if r:
                x = json.loads(r)
                with open(out, "a") as f:
                    f.write(json.dumps({"pid": pid, "rid": rid, **x}) + "\n")
                count["solved"] += 1
            else:
                with open(out.with_suffix(".unsolved"), "a") as f:
                    f.write(f"{pid}\t{rid}\n")
                count["unsolved"] += 1
            n = count["solved"] + count["unsolved"]
            if n % 100 == 0 or n == len(jobs):
                print(f"{time.strftime('%H:%M:%S')} {n}/{len(jobs)} runs, {count['solved']} solved, {(time.time() - t0) / n * (len(jobs) - n) / 3600:.1f} h left", flush=True)

    with ThreadPoolExecutor(a.threads) as ex:
        list(ex.map(run, jobs))
    print("done", count, flush=True)


if __name__ == "__main__":
    main()
