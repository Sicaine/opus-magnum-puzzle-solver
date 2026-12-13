"""Measure program synthesis on unseen, teacher-solvable layouts, before and after imitation."""
import argparse
from pathlib import Path
import json
import torch
import om
from .data import obs_tensors, batch_tensors
from .model import Net, losses


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--steps", type=int, default=600)
    parser.add_argument("--seeds", type=int, default=10)
    parser.add_argument("--teacher", default="orbit@4")
    parser.add_argument("--eval-teacher", default="orbit@4")
    parser.add_argument("--exam", type=Path, help="create once or reuse fixed test solutions (JSONL)")
    parser.add_argument("--ms", type=float, default=50)
    parser.add_argument("--sims", type=int, default=4)
    parser.add_argument("--device", default="cuda:0" if torch.cuda.is_available() else "cpu")
    parser.add_argument("--samples", type=int, default=16)
    parser.add_argument("--save")
    args = parser.parse_args()
    torch.set_num_threads(2)
    torch.manual_seed(42)
    lib = om.Library()
    c = json.loads(om.constants())
    shape = (128, c["n_slots"], c["n_act"], args.device)
    seen = set()

    def examples(seeds, runner, exam=None):
        replay = om.Replay(400000)
        ids = []
        for seed in seeds:
            lib.add_generated(seed, 24)
            for i in range(1, 25):
                pid = f"g{seed}-{i}"
                puzzle = json.loads(lib.puzzle_json(pid))
                key = json.dumps([puzzle["reagents"], puzzle["products"]], sort_keys=True)
                if key not in seen:
                    seen.add(key)
                    ids.append(pid)
        if exam:
            if not exam.exists():
                with exam.open("x") as f:
                    for i, pid in enumerate(ids, 1):
                        row = lib.solve(pid, runner, args.ms, i)
                        if row:
                            print(json.dumps(dict(pid=pid, rid=runner, **json.loads(row))), file=f)
            if any(json.loads(line)["pid"] not in ids for line in exam.read_text().splitlines()):
                raise ValueError("exam contains unexpected puzzle IDs")
            print("Fixed exam", replay.add_solver_file(lib, str(exam), [], 32), flush=True)
            tasks = sorted(lib.task_names("solver:"))
            if not tasks:
                raise ValueError("empty exam")
            return replay, tasks
        sums = json.loads(replay.add_solver_runs(lib, ids, runner, args.ms, 3, 32))
        print(f"Teacher solved {len(sums)}/{len(ids)}, {len(replay)} decisions", flush=True)
        if not sums:
            raise RuntimeError("No demonstrations. Increase --ms.")
        return replay, ["solver:" + pid for pid in sorted(sums)]

    test, tasks = examples([7, 10007, 20007], args.eval_teacher, args.exam)
    multi = {json.loads(lib.task_json(t))["puzzle"] for t in tasks if json.loads(lib.task_json(t))["arms"] > 1}
    train, train_tasks = examples(range(101, 101 + args.seeds), args.teacher)
    net = Net(c["slot_vocab"], c["n_act"], "tiny").to(args.device)
    opt = torch.optim.AdamW(net.parameters(), lr=0.001)

    def batch(replay, seed, aug):
        return batch_tensors(replay.sample(64 if aug else 512, 128, seed, aug, 2), *shape)

    def forward(b):
        return losses(*net(b["toks"], b["pos"], b["ntok"], b["mask"]), b["policy"], b["value"])

    @torch.no_grad()
    def measure(step, samples=1):
        net.eval()
        acc = forward(batch(test, 12, False))[-1].item()
        rng = torch.Generator().manual_seed(765)
        sp = om.SelfPlay(lib, tasks * samples, min(256, len(tasks)*samples), sims=args.sims if samples == 1 else 0, max_len=32, threads=2, one_pass=True)
        finished = []
        while True:
            n = sp.advance()
            if n:
                logits, values = net(*obs_tensors(*sp.pending(128), *shape))
                logits = logits.cpu()
                if samples > 1:
                    # Gumbel-max samples the masked policy directly, without tree search.
                    logits -= torch.empty_like(logits).exponential_(generator=rng).log()
                sp.feed(logits.numpy().tobytes(), values.cpu().numpy().tobytes())
            finished.extend(json.loads(sp.drain(None, False)))
            if not n and not json.loads(sp.stats())["active"]:
                break
        assert len(finished) == len(tasks)*samples
        solved = {f["task"] for f in finished if f["outcome"]["ok"]}
        print(json.dumps(dict(step=step, samples=samples, accuracy=acc, solved=len(solved), total=len(tasks),
                              multi_solved=len(solved & multi), multi_total=len(multi), ids=sorted(solved))), flush=True)
        net.train()

    measure(0)
    measure(0, args.samples)
    for i in range(1, args.steps + 1):
        loss = forward(batch(train, i, True))[0]
        opt.zero_grad(set_to_none=True)
        loss.backward()
        torch.nn.utils.clip_grad_norm_(net.parameters(), 1.)
        opt.step()
        if i % 200 == 0 or i == args.steps:
            measure(i)
    measure(args.steps, args.samples)
    if args.save:
        torch.save(dict(model=net.state_dict(), size="tiny", step=args.steps, args={**vars(args), "exam": str(args.exam) if args.exam else None}), args.save)


if __name__ == "__main__":
    main()
