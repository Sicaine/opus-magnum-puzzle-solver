"""Sample programs on blank boards, with optional Orbit scheduling and refinement."""
import argparse
import json
from pathlib import Path
import om
import torch
from .model import Net
from .data import obs_tensors


def pickup_layouts(lib, pid, count, seed):
    """Match the teacher's initial pose using geometry alone, with no tape search."""
    puzzle = json.loads(lib.puzzle_json(pid))
    candidates = []
    directions = [(1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)]
    for name in lib.make_layouts(pid, count * 12, seed):
        layout = json.loads(lib.task_json(name))["layout"]
        if len(layout["arms"]) != 1:
            continue
        arm = layout["arms"][0]
        if arm.get("track") or arm["type"] == "piston":
            continue
        poses = set()
        for part in layout["inputs"]:
            for atom in puzzle["reagents"][part["idx"]]["atoms"]:
                u, v = atom["u"], atom["v"]
                for _ in range(part["rot"] % 6):
                    u, v = -v, u + v
                delta = (u + part["u"] - arm["u"], v + part["v"] - arm["v"])
                for j, (x, y) in enumerate(directions):
                    if delta == (x * arm["len"], y * arm["len"]):
                        poses.add(j)
        for j in sorted(poses):
            arm["rot"] = j
            priority = (arm["len"] != 1, arm["type"] != "arm1", len(layout["glyphs"]))
            candidates.append((priority, name + "-" + str(j), json.dumps(layout)))
    names = []
    for _, name, layout in sorted(candidates, key=lambda x: x[0])[:count]:
        lib.add_task(name, pid, layout)
        names.append(name)
    return names


def factory_tasks(lib, pid, count, seed):
    """Split a fixed board budget between construction macros and raw instructions."""
    pool = lib.add_macro_tasks([pid], min(32, count * 2), max(1, seed), 1)
    compact, scores = lib.factory_scores(pid, pool)
    slots = round((1 - compact) * count)
    if count > 1:
        slots = min(count - 1, max(1, slots))
    ranked = sorted(zip(scores, pool), reverse=True)
    lib.drop_tasks([name for _, name in ranked[slots:]])
    return [name for _, name in ranked[:slots]]


@torch.no_grad()
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checkpoint")
    parser.add_argument("--seed", type=int, default=71)
    parser.add_argument("--leaderboard", help="path to leaderboard.json instead of generated puzzles")
    parser.add_argument("--limit", type=int, default=24)
    parser.add_argument("--samples", type=int, default=32)
    parser.add_argument("--layouts", type=int, default=16)
    parser.add_argument("--refine-ms", type=int, default=0, help="give orbit@11 each sampled winner as a seed for this many ms")
    parser.add_argument("--orbit", action="store_true", help="use v5 routing, ranked factory macros, assembly and retiming")
    parser.add_argument("--assembly", action="store_true", help="prefer blank multi-arm assembly proposals, then fill remaining slots normally")
    parser.add_argument("--pickup", action="store_true", help="prefer short fixed arms starting at an input")
    parser.add_argument("--ranker", help="optional layout_rank checkpoint for pickup candidates")
    parser.add_argument("--pool", type=int, help="pickup candidates to consider before selection")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--device", default="cuda:0" if torch.cuda.is_available() else "cpu")
    args = parser.parse_args()
    if args.refine_ms < 0 or (args.refine_ms and not args.orbit):
        parser.error("--refine-ms requires --orbit and a nonnegative budget")
    if args.orbit:
        args.assembly = args.pickup = True
    torch.set_num_threads(2)
    lib = om.Library()
    if args.leaderboard:
        lib.load_leaderboard(args.leaderboard)
    else:
        lib.add_generated(args.seed, 24)
    puzzles = [p for p in json.loads(lib.puzzles_json())
               if p["supported"] or (args.orbit and "polymer" in p["reason"].lower())][:args.limit]
    c = json.loads(om.constants())
    d = torch.load(args.checkpoint, weights_only=True, map_location="cpu")
    net = Net(c["slot_vocab"], c["n_act"], d["size"]).to(args.device).eval()
    net.load_state_dict(d["model"])
    tok = d.get("max_tok", 128)
    if (args.ranker or args.pool is not None) and not args.pickup:
        parser.error("--pool and --ranker require --pickup")
    pool = args.pool if args.pool is not None else (3 * args.layouts if args.ranker else args.layouts)
    if args.layouts < 1 or pool < args.layouts:
        parser.error("require pool >= layouts >= 1")
    if args.ranker:
        from .layout_rank import load, rank
        ranker = load(args.ranker)
    tasks = []
    for i, p in enumerate(puzzles):
        factories = factory_tasks(lib, p["id"], args.layouts, args.seed + i) if args.orbit else []
        tasks.extend(factories)
        if not p["supported"]:
            continue  # polymers use construction macros only
        slots = args.layouts - len(factories)
        if not slots:
            continue
        if args.orbit:
            boards = lib.production_layouts([p["id"]])
            tasks.extend(boards)
            slots -= len(boards)
            if not slots:
                continue
        proposals = lib.assembly_layouts(p["id"], slots, args.seed + i) if args.assembly else []
        tasks.extend(proposals)
        remaining = slots - len(proposals)
        if not remaining:
            continue
        if args.pickup:
            names = pickup_layouts(lib, p["id"], pool, args.seed + i)
            if args.ranker:
                names = rank(lib, names, ranker)
            tasks.extend(names[:remaining])
        else:
            tasks.extend(lib.make_layouts(p["id"], remaining, args.seed + i))
    if not tasks or args.samples < 1:
        parser.error("Need at least one layout and one sample")
    rng = torch.Generator().manual_seed(args.seed)
    best = {}
    sp = om.SelfPlay(lib, tasks * args.samples, 256, sims=0, max_len=32, threads=3, one_pass=True)
    while True:
        n = sp.advance()
        if n:
            logits, values = net(*obs_tensors(*sp.pending(tok), tok, c["n_slots"], c["n_act"], args.device))
            logits = logits.cpu()
            logits -= torch.empty_like(logits).exponential_(generator=rng).log()
            sp.feed(logits.numpy().tobytes(), values.cpu().numpy().tobytes())
        for f in json.loads(sp.drain(None, True)):
            pid = f["task"]
            if f["outcome"]["ok"] and f["outcome"]["sum"] < best.get(pid, {}).get("sum", float("inf")):
                best[pid] = dict(sum=f["outcome"]["sum"], solution=f["solution"])
        if not n and not json.loads(sp.stats())["active"]:
            break
    args.out.mkdir(exist_ok=True, parents=True)
    for pid, row in best.items():
        raw = json.dumps(row["solution"])
        if args.orbit:
            row["sampled_sum"] = row["sum"]
            timed = lib.retime_best(pid, raw)
            if timed and (candidate := json.loads(timed))["sum"] < row["sum"]:
                row.update(candidate)
                raw = json.dumps(row["solution"])
            if args.refine_ms:
                result = lib.solve(pid, "orbit@11", args.refine_ms, args.seed, [raw])
                if result and (refined := json.loads(result))["sum"] < row["sum"]:
                    row.update(sum=refined["sum"], solution=refined["solution"], refined_by=refined["how"])
                    raw = json.dumps(row["solution"])
        if not json.loads(lib.evaluate(pid, raw))["ok"]:
            raise RuntimeError(f"replay failed for {pid}")
        name = "".join(ch if ch.isalnum() or ch == "-" else "_" for ch in pid)
        (args.out / (name + ".solution")).write_bytes(lib.solution_file(pid, raw, "Sampled policy"))
    (args.out / "scores.json").write_text(json.dumps(best, indent=2))
    print(f"Solved {len(best)}/{len(puzzles)} using {len(tasks)} layouts x {args.samples} samples")


if __name__ == "__main__":
    main()
