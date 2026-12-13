"""Fit the two small native Orbit networks from the orbit_data example's JSONL."""
import argparse
import json
from pathlib import Path

import torch
from torch import nn


def fit(rows, name):
    def tensors(test):
        subset = [(x, y) for held, x, y in rows if held == test]
        if not subset:
            raise ValueError(f"no {name} rows for test={test}, generate more trials")
        x, y = zip(*subset)
        return torch.tensor(x, dtype=torch.float32), torch.tensor(y, dtype=torch.float32)

    train, labels = tensors(False)
    test, expected = tensors(True)
    mean, std = train.mean(0), train.std(0, unbiased=False).clamp_min(.2)
    net = nn.Sequential(nn.Linear(train.shape[1], 16), nn.Tanh(), nn.Linear(16, 1))
    optimizer = torch.optim.AdamW(net.parameters(), lr=.015)
    for _ in range(160):
        loss = (net((train - mean) / std).flatten() - labels).square().mean()
        optimizer.zero_grad()
        loss.backward()
        optimizer.step()
    with torch.no_grad():
        pred = net((test - mean) / std).flatten()
        print(name, "training", len(train), "validation", len(test),
              "MSE", float((pred - expected).square().mean()),
              "constant baseline", float((expected - labels.mean()).square().mean()))
        # Fold standardisation into the first affine layer.
        w = net[0].weight / std
        return dict(w=w.tolist(), b=(net[0].bias - w @ mean).tolist(),
                    v=net[2].weight[0].tolist(), c=net[2].bias.item())


def selection_report(groups, model):
    """Compare the predicted first board against a uniform pick within each puzzle."""
    w, b, v = (torch.tensor(model[k]) for k in ("w", "b", "v"))
    selected, uniform = [], []
    for group in groups:
        if len(group) < 2 or not any(y for _, y in group):
            continue
        x, y = zip(*group)
        scores = torch.tanh(torch.tensor(x) @ w.T + b) @ v
        selected.append(y[scores.argmax().item()])
        uniform.append(sum(y) / len(y))
    if selected:
        print("validation puzzles with a working layout", len(selected),
              "top choice", sum(selected) / len(selected), "uniform", sum(uniform) / len(uniform))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("data", type=Path)
    parser.add_argument("save", type=Path)
    args = parser.parse_args()
    torch.set_num_threads(2)
    torch.manual_seed(931)
    routes, layouts, validation = [], [], []
    for line in args.data.read_text().splitlines():
        p = json.loads(line)
        # Whole puzzles stay together. The generator deduplicates chemistry.
        held = sum(map(ord, p["pid"])) % 5 == 0
        costs = [s for _, s in p["rows"] if s]
        compact = p["compact"]
        routes.append((held, p["x"], float(bool(compact and (not costs or compact <= min(costs))))))
        group = []
        for features, score in p["rows"]:
            # Within-puzzle quality, with failed builds at zero.
            group.append((p["x"] + features, min(costs) / score if score else 0.))
        if held:
            validation.append(group)
        layouts.extend((held, x, y) for x, y in group)
    model = dict(route=fit(routes, "route"), layout=fit(layouts, "layout"))
    selection_report(validation, model["layout"])
    args.save.write_text(json.dumps(model, allow_nan=False, separators=(",", ":")) + "\n")


if __name__ == "__main__":
    main()
