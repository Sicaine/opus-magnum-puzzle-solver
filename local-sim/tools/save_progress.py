"""Keep the project's progress in git: the best machine per puzzle (as game .solution files and a table), every
runner's stored results, and the result logs under runs/, all compressed. Big binaries (checkpoints, self-play
history) stay out of git.

    python3 tools/save_progress.py            # from local-sim/, with the project venv
    python3 tools/save_progress.py --training # also the training runs' history (charts, evaluations)
    python3 tools/save_progress.py --restore  # put opus-lab-results.json back from results/
"""
import gzip, json, shutil, sys
from pathlib import Path

LS = Path(__file__).resolve().parent.parent
OUT = LS / "results"


def gz(src: Path, dst: Path):
    dst.parent.mkdir(parents=True, exist_ok=True)
    with open(src, "rb") as f, open(dst, "wb") as raw, gzip.GzipFile(fileobj=raw, mode="wb", compresslevel=9, mtime=0) as g:
        shutil.copyfileobj(f, g)


def restore():
    src = OUT / "opus-lab-results.json.gz"
    dst = LS / "opus-lab-results.json"
    if dst.exists():
        sys.exit(f"{dst} exists; move it away first")
    with gzip.open(src, "rb") as g, open(dst, "wb") as f:
        shutil.copyfileobj(g, f)
    print("restored", dst)


def main():
    import om
    results = json.loads((LS / "opus-lab-results.json").read_text())
    gz(LS / "opus-lab-results.json", OUT / "opus-lab-results.json.gz")
    for f in sorted((LS / "runs").glob("*.json*")):
        gz(f, OUT / "runs" / (f.name + ".gz"))
    if "--training" in sys.argv:  # the training history: 8 MB a copy, so only when asked
        gz(LS / "opus-lab-training.json", OUT / "opus-lab-training.json.gz")

    lib = om.Library()
    lib.load_leaderboard(str(LS.parent / "src" / "leaderboard.json"))
    names = {p["id"]: p for p in json.loads(lib.puzzles_json())}
    # the seeded copies of the leaderboard puzzles (`seed:<id>`) are the same puzzles: checked and exported as such
    as_lb = lambda pid: "lb:" + pid[5:] if pid.startswith("seed:") else pid
    best = {}
    for r in results:
        s = r["best"]["score"]
        if r["pid"] not in best or s["sum"] < best[r["pid"]]["best"]["score"]["sum"]:
            best[r["pid"]] = r
    sol_dir = OUT / "best"
    shutil.rmtree(sol_dir, ignore_errors=True)
    sol_dir.mkdir(parents=True)
    rows, written = [], 0
    for pid, r in sorted(best.items()):
        s = r["best"]["score"]
        lid, seeded = as_lb(pid), pid.startswith("seed:")
        row = {"puzzle": pid, "name": names.get(lid, {}).get("name"), "runner": r["rid"], "sum": s["sum"], "cost": s["cost"], "cycles": s["cycles"], "area": s["area"], "how": r["best"].get("how")}
        if seeded:
            row["seeded"] = True
        if lid in names:
            # re-checked by our simulator on the way out; a machine it no longer accepts is listed, not exported
            ev = json.loads(lib.evaluate(lid, json.dumps(r["best"]["sol"])))
            row["checked"] = bool(ev.get("score"))
            if row["checked"]:
                fname = pid.split(":")[-1] + " " + "".join(c for c in names[lid]["name"] if c.isalnum() or c in " -") + (" seeded" if seeded else "") + ".solution"
                (sol_dir / fname).write_bytes(bytes(lib.solution_file(lid, json.dumps(r["best"]["sol"]), f"{r['rid']} sum {s['sum']}")))
                row["file"] = f"best/{fname}"
                written += 1
        rows.append(row)
    (OUT / "best.json").write_text(json.dumps(rows, indent=1) + "\n")
    print(f"{len(best)} puzzles with a machine, {written} .solution files, results in {OUT}")


if __name__ == "__main__":
    restore() if "--restore" in sys.argv else main()
