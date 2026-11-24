"""Is the leaderboard coverage limited by search time? Fixed-budget test of the classical solvers.

    python -m oml.budget run --threads 20     # about 70 minutes, resumes where it stopped
    python -m oml.budget report               # results; every machine that counts is checked with omsim
    python -m oml.budget publish              # add the machines to the Race results; repeats do no harm

Three parts, on the supported leaderboard puzzles:
  polish    the polisher over every stored machine, since planner@3 and nrpa@1 output never received it
  solved    the puzzles we have a machine for, 60 s and 3 seeds
  unsolved  the puzzles we have none for and no earlier part solved, 300 s
  fresh     the puzzles an earlier run of this test solved first, 60 s and 3 seeds
  polymer   the polymer puzzles, which only pipeline@1 can make, at the `unsolved` time

Writes to runs/budget-test.jsonl, which the trainer does not load. It covers held-out puzzles, so keep these
machines out of replay. `run` also adds each machine to the server's results as it goes, when a server is up, and
only if omsim agrees with our simulator; the trainer leaves held-out puzzles out of those.
"""
from __future__ import annotations

import argparse
import base64
import json
import os
import statistics
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.request
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import om

from .data import is_holdout_lb

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
LOCAL = REPO / "local-sim"
RUNS = Path(os.environ.get("OML_RUNS") or LOCAL / "runs")
OMSIM = LOCAL / "data" / "omsim" / "omsim"
RUNNERS = ["evolution@3", "width@1"]
SOLVED_MS, UNSOLVED_MS, POLISH_MS = 60000, 300000, 20000
SOLVED_SEEDS = [101, 102, 103]


def stored_machines(lib):
    """(pid, rid, sum, solution) of every machine kept so far that still works on a leaderboard puzzle."""
    found = []
    for f in (LOCAL / "opus-lab-results.json", RUNS / "results-train.json"):
        if f.exists():
            found += [(x["pid"], x["rid"], x["best"]["sol"]) for x in json.loads(f.read_text()) if not x["best"]["how"].startswith("budget test")]
    for f in (RUNS / "solver-demos.jsonl", RUNS / "eval-solvers.jsonl"):
        if f.exists():
            for x in map(json.loads, f.read_text().splitlines()):
                if x.get("solution"):
                    found.append((x["pid"], x["rid"], x["solution"]))
    out = []
    for pid, rid, sol in found:
        if pid.startswith("lb:"):
            score = json.loads(lib.evaluate(pid, json.dumps(sol))).get("score")
            if score:
                out.append((pid, rid, score["sum"], sol))
    return out


def publish(url, row, lib, files, tmp):
    """Hand one machine to the server, which keeps it if it is the runner's best. omsim has the last word. True if kept."""
    if not omsim_check(lib, row["pid"], row, files, tmp):
        print(f"omsim rejects {row['rid']} on {row['pid']}: not published", flush=True)
        return False
    ms = {"polish": POLISH_MS, "solved": SOLVED_MS, "fresh": SOLVED_MS, "unsolved": UNSOLVED_MS, "polymer": UNSOLVED_MS}[row["kind"]]
    body = {"rid": row["rid"], "pid": row["pid"], "solution": row["solution"], "ms": ms, "how": f"budget test {row['kind']}"}
    req = urllib.request.Request(url + "/api/results/add", json.dumps(body).encode(), {"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=30) as r:
        return json.loads(r.read())["kept"]


def publish_all(a):
    rows = [json.loads(line) for line in Path(a.out).read_text().splitlines() if line.strip().endswith("}")]
    rows = [r for r in rows if "solution" in r]
    lib, files = setup()[0], puzzle_files()
    with tempfile.TemporaryDirectory(dir=RUNS) as tmp:
        print(f"{sum(publish(a.server, r, lib, files, tmp) for r in rows)} of {len(rows)} machines kept")


def puzzle_files():
    return {x["id"]: x["file"] for x in json.loads((REPO / "src" / "leaderboard.json").read_text())}


def setup():
    lib = om.Library()
    lib.load_leaderboard(str(REPO / "src" / "leaderboard.json"))
    supported = [p["id"] for p in json.loads(lib.puzzles_json()) if p["supported"] and p["id"].startswith("lb:")]
    machines = stored_machines(lib)
    have = {m[0] for m in machines}
    return lib, machines, sorted(have), [p for p in supported if p not in have]


def polymers(lib):
    return [p["id"] for p in json.loads(lib.puzzles_json()) if p["id"].startswith("lb:") and "polymer" in p["reason"]]


def run(a):
    lib, machines, solved, unsolved = setup()
    out = Path(a.out)
    done = set()
    if out.exists():
        for line in out.read_text().splitlines():
            try:
                done.add(json.loads(line)["job"])
            except ValueError:
                pass  # a line cut short by a stop
    fresh = set()
    for f in {out, RUNS / "budget-test.jsonl"}:
        if f.exists():
            rows = map(json.loads, (x for x in f.read_text().splitlines() if x.strip().endswith("}")))
            fresh |= {r["pid"] for r in rows if "solution" in r}
    fresh, unsolved = sorted(fresh & set(unsolved)), sorted(set(unsolved) - fresh)
    parts = a.parts.split(",")
    runners = a.runners.split(",")
    jobs = [("polish", i) for i in range(len(machines))] if "polish" in parts else []
    jobs += [("solved", pid, rid, seed) for pid in solved for rid in runners for seed in SOLVED_SEEDS] if "solved" in parts else []
    jobs += [("unsolved", pid, rid, 1) for pid in unsolved for rid in runners] if "unsolved" in parts else []
    jobs += [("fresh", pid, rid, seed) for pid in fresh for rid in runners for seed in SOLVED_SEEDS] if "fresh" in parts else []
    jobs += [("polymer", pid, rid, 1) for pid in polymers(lib) for rid in runners] if "polymer" in parts else []
    jobs = [j for j in jobs if "/".join(map(str, j)) not in done]
    print(f"{len(machines)} machines, {len(solved)} solved, {len(unsolved)} unsolved puzzles, {len(jobs)} jobs on {a.threads} threads", flush=True)
    known = defaultdict(list)
    for pid, _, _, sol in machines:
        known[pid].append(json.dumps(sol))
    for f in {out, RUNS / "budget-test.jsonl"} if a.seed_known else ():
        if f.exists():
            for r in map(json.loads, (x for x in f.read_text().splitlines() if x.strip().endswith("}"))):
                if "solution" in r:
                    known[r["pid"]].append(json.dumps(r["solution"]))
    files = puzzle_files()
    lock, t0, count = threading.Lock(), time.time(), Counter()

    def work(job):
        kind = job[0]
        if kind == "polish":
            pid, rid, before, sol = machines[job[1]]
            r = lib.polish(pid, json.dumps(sol), POLISH_MS)
            row = {"pid": pid, "rid": rid, "before": before, **(json.loads(r) if r else {})}
        else:
            pid, rid, seed = job[1:]
            r = lib.solve(pid, rid, a.unsolved_s * 1000 if kind in ("unsolved", "polymer") else SOLVED_MS, seed, known.get(pid, []) if a.seed_known else None)
            row = {"pid": pid, "rid": rid, "seed": seed, **(json.loads(r) if r else {})}
        if "solution" in row:
            try:
                with tempfile.TemporaryDirectory(dir=RUNS) as tmp:
                    publish(a.server, {"kind": kind, **row}, lib, files, tmp)
            except (OSError, urllib.error.URLError):
                pass  # no server, or an older one: `publish` catches up later
        with lock:
            with open(out, "a") as f:
                f.write(json.dumps({"job": "/".join(map(str, job)), "kind": kind, **row}) + "\n")
            count[kind] += 1
            count[kind + " found"] += "solution" in row
            n = sum(count[k] for k in ("polish", "solved", "unsolved", "polymer"))
            if n % 20 == 0 or n == len(jobs):
                print(f"{time.strftime('%H:%M:%S')} {n}/{len(jobs)} {dict(count)} {(time.time() - t0) / 60:.0f} min", flush=True)

    with ThreadPoolExecutor(a.threads) as ex:
        list(ex.map(work, jobs))
    print("done", dict(count), flush=True)


def omsim_check(lib, pid, row, files, tmp):
    """True when omsim agrees with our simulator on cycles and cost and finds no overlapping parts (not legal for Sum)."""
    score = json.loads(lib.evaluate(pid, json.dumps(row["solution"])))["score"]
    puzzle = Path(tmp) / f"{pid[3:]}.puzzle"
    puzzle.write_bytes(base64.b64decode(files[pid[3:]]))
    sol = Path(tmp) / f"{threading.get_ident()}.solution"
    sol.write_bytes(bytes(lib.solution_file(pid, json.dumps(row["solution"]), "x")))
    r = subprocess.run([str(OMSIM), "-p", str(puzzle), "-m", "cycles", "-m", "cost", "-m", "overlap", str(sol)], capture_output=True, text=True, timeout=60)
    got = dict(line.split(": ", 1) for line in r.stdout.splitlines() if ": " in line)
    return r.returncode == 0 and "cycles" in got and "cost" in got and int(got["cycles"]) == score["cycles"] and int(got["cost"]) == score["cost"] and got.get("overlap") == "0"


def report(a):
    lib, machines, solved, unsolved = setup()
    lb = {x["id"]: x for x in json.loads((REPO / "src" / "leaderboard.json").read_text())}
    record = {"lb:" + k: v["record"]["sum"] for k, v in lb.items()}
    files = {k: v["file"] for k, v in lb.items()}
    rows = [json.loads(line) for line in Path(a.out).read_text().splitlines() if line.strip().endswith("}")]
    stored = {}
    for pid, _, s, _ in machines:
        stored[pid] = min(s, stored.get(pid, s))

    def best_of(kind):
        best = {}
        for r in rows:
            if r["kind"] == kind and "solution" in r and (r["pid"] not in best or r["sum"] < best[r["pid"]]["sum"]):
                best[r["pid"]] = r
        return best

    def gaps(best):
        before = [stored[p] - record[p] for p in stored]
        after = [min(stored[p], best[p]["sum"] if p in best else stored[p]) - record[p] for p in stored]
        return statistics.median(before), statistics.median(after), 1 - sum(after) / sum(before)

    def split(best):
        heldout = [p for p in best if is_holdout_lb(p)]
        return f"{len(best)} ({len(heldout)} held-out)"

    with tempfile.TemporaryDirectory(dir=RUNS) as tmp:
        polish = best_of("polish")
        better = [r for r in rows if r["kind"] == "polish" and "sum" in r and r["sum"] < r["before"]]
        print(f"polish: {sum(r['kind'] == 'polish' for r in rows)} machines, {len(better)} improved, by runner {dict(Counter(r['rid'] for r in better))}")
        print("  median gap to record %.1f -> %.1f, total gap closed %.1f %%" % (*gaps(polish)[:2], 100 * gaps(polish)[2]))
        s60 = best_of("solved")
        print(f"solved at 60 s, {len(solved)} puzzles: found {split(s60)}, improved on the stored best on {sum(s60[p]['sum'] < stored[p] for p in s60)}")
        print("  median gap to record %.1f -> %.1f, total gap closed %.1f %%" % (*gaps(s60)[:2], 100 * gaps(s60)[2]))
        for rid in RUNNERS:
            own = defaultdict(list)
            for r in rows:
                if r["kind"] == "solved" and r["rid"] == rid and "sum" in r:
                    own[r["pid"]].append(r["sum"])
            print(f"  {rid}: solves {len(own)} puzzles, median of per-puzzle best Sum {statistics.median(min(v) for v in own.values()) if own else None}")
        new = best_of("unsolved")
        checked = {p: omsim_check(lib, p, r, files, tmp) for p, r in new.items()}
        print(f"unsolved at 300 s, {len(unsolved)} puzzles: newly solved {split(new)}, omsim agrees on {sum(checked.values())}")
        print(f"  by runner {dict(Counter(r['rid'] for r in rows if r['kind'] == 'unsolved' and 'solution' in r))}")
        if new:
            print(f"  median Sum {statistics.median(r['sum'] for r in new.values())}, median ratio to record {statistics.median(r['sum'] / record[p] for p, r in new.items()):.2f}")
        for p, r in sorted(new.items()):
            print(f"  {p} {lb[p[3:]]['name']}: {r['sum']} (record {record[p]}) {r['rid']} {'' if checked[p] else 'OMSIM DISAGREES'}")
        wins = {p: r for p, r in {**s60}.items() if r["sum"] < stored[p]}
        for p, r in polish.items():
            if r["sum"] < stored[p] and r["sum"] < wins.get(p, {"sum": 1 << 30})["sum"]:
                wins[p] = r
        print(f"new bests on solved puzzles: {len(wins)}, omsim agrees on {sum(omsim_check(lib, p, r, files, tmp) for p, r in wins.items())}")


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("command", choices=["run", "report", "publish"])
    p.add_argument("--threads", type=int, default=20)
    p.add_argument("--out", default=str(RUNS / "budget-test.jsonl"))
    p.add_argument("--server", default="http://127.0.0.1:8765")
    p.add_argument("--runners", default=",".join(RUNNERS))
    p.add_argument("--parts", default="polish,solved,unsolved")
    p.add_argument("--unsolved-s", type=float, default=UNSOLVED_MS / 1000)
    p.add_argument("--seed-known", action="store_true", help="give runners every machine found so far on the puzzle")
    a = p.parse_args(argv)
    {"run": run, "report": report, "publish": publish_all}[a.command](a)


if __name__ == "__main__":
    main()
