"""Rank pickup layouts by the probability of a verified fixed-budget search hit."""
import argparse
import json

import numpy as np
import om
import torch
from torch import nn


def features(lib, names):
    """Rotation invariant counts from the initial board. No solver queries."""
    sp = om.SelfPlay(lib, names, len(names), sims=0, one_pass=True, threads=1)
    if sp.advance() != len(names):
        raise RuntimeError("expected one initial observation per candidate")
    n, raw, pos, _, _ = sp.pending(160)
    tokens = np.frombuffer(raw, np.uint8).reshape(n, 160, -1)
    xy = np.frombuffer(pos, np.int16).reshape(n, 160, 2)
    xy = xy - xy[:, :1]
    kind = tokens[:, :, 0]
    u, v = xy.transpose(2, 0, 1)
    radius = np.maximum(np.maximum(abs(u), abs(v)), abs(u + v))
    length = (radius * (kind == 7)).max(axis=1)
    reachable = (radius == length[:, None]) & ((u == 0) | (v == 0) | (u + v == 0))
    grip = kind == 7
    on_grip = np.zeros_like(grip)
    for i in range(1, 7):
        at = np.argmax(grip & (tokens[:, :, 6] == i), axis=1)
        on_grip |= (xy == xy[np.arange(n), at, None]).all(axis=2) & (at[:, None] > 0)
    cols = [length, grip.sum(axis=1)]
    # Glyph cells, input cells and output cells. Separate the two ends of
    # asymmetric reaction glyphs. Slot 4 encodes 1 + 8 * glyph + cell.
    glyph = tokens[:, :, 4].astype(int) - 1
    groups = [kind == k for k in (3, 4, 5)]
    groups += [(kind == 3) & (glyph // 8 == k) for k in range(12)]
    groups += [(kind == 3) & (glyph % 8 == i) for i in range(3)]
    for group in groups:
        cols.extend([group.sum(1), (group & reachable).sum(1), (group & on_grip).sum(1),
                     (radius * group).max(1)])
    return torch.tensor(np.stack(cols, axis=1), dtype=torch.float32)


def model(width):
    return nn.Sequential(nn.Linear(width, 48), nn.ReLU(), nn.Linear(48, 16),
                         nn.ReLU(), nn.Linear(16, 1))


def load(path):
    data = torch.load(path, map_location="cpu", weights_only=True)
    net = model(data["width"])
    net.load_state_dict(data["weights"])
    return net.eval()


@torch.no_grad()
def rank(lib, names, net):
    if not names:
        return []
    scores = net(features(lib, names)).flatten()
    return [names[i] for i in scores.argsort(descending=True, stable=True).tolist()]


def main():
    from .sample import pickup_layouts
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--save", required=True)
    parser.add_argument("--seeds", type=int, default=20)
    parser.add_argument("--pool", type=int, default=24)
    parser.add_argument("--budget", type=int, default=180)
    args = parser.parse_args()
    torch.manual_seed(17)
    torch.set_num_threads(2)
    seen = set()

    def collect(seeds):
        result = []
        for seed in seeds:
            lib = om.Library()
            lib.add_generated(seed, 24)
            for i in range(1, 25):
                pid = f"g{seed}-{i}"
                p = json.loads(lib.puzzle_json(pid))
                key = json.dumps([p["reagents"], p["products"]], sort_keys=True)
                if key in seen:
                    continue
                seen.add(key)
                names = pickup_layouts(lib, pid, args.pool, seed + i)
                if names:
                    x = features(lib, names)
                    y = torch.tensor([s is not None for s in lib.probe_layouts(names, args.budget)])
                    result.append((x, y))
        return result

    # Reserve test chemistry first, including the two policy sampling seeds.
    test = collect([71, 888, 771, 1001, 1907])
    train = collect(range(501, 501 + args.seeds))
    x, y = [torch.cat(a) for a in zip(*train)]
    net = model(x.shape[1])
    opt = torch.optim.AdamW(net.parameters(), lr=0.004)
    print(f"Train {len(train)} puzzles, {len(y)} layouts, {int(y.sum())} hits", flush=True)
    for _ in range(500):
        idx = torch.randint(len(y), (256,))
        loss = nn.functional.binary_cross_entropy_with_logits(net(x[idx]).flatten(), y[idx].float())
        opt.zero_grad()
        loss.backward()
        opt.step()
    torch.save(dict(width=x.shape[1], weights=net.state_dict(), budget=args.budget), args.save)
    net = load(args.save)
    print(f"Test {len(test)} puzzles, {sum(int(y.any()) for _, y in test)} with a hit in the pool")
    with torch.no_grad():
        for k in (1, 4, 8):
            prior = sum(int(y[:k].any()) for _, y in test)
            learned = sum(int(y[net(x).flatten().argsort(descending=True, stable=True)[:k]].any())
                          for x, y in test)
            print(f"Top {k} layouts: pickup {prior}, learned {learned}")


if __name__ == "__main__":
    main()
