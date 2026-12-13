"""Measure dense and packed replay preparation with the same replay and seeds."""
import argparse
import json
from statistics import median
from time import perf_counter

import numpy as np
import torch

import om
from oml.data import batch_tensors, packed_tensors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("replay", help="path to a saved selfplay.bin")
    parser.add_argument("--batch", type=int, default=2048)
    parser.add_argument("--max-tok", type=int, default=160)
    parser.add_argument("--threads", type=int, default=6)
    parser.add_argument("--device", default="cpu")
    parser.add_argument("--runs", type=int, default=20)
    a = parser.parse_args()
    c = json.loads(om.constants())
    r = om.Replay(14_000_000)
    r.load_more(a.replay)
    if not len(r):
        parser.error("empty replay")
    device = torch.device(a.device)
    args = (c["n_slots"], c["n_act"], device)
    width = (a.batch + 3) // 4
    timings = {"dense": [], "packed": []}
    sizes = {k: [] for k in timings}

    def prepare(mode, seed):
        sample = r.sample(a.batch, a.max_tok, seed, True, a.threads, bucket=width if mode == "packed" else 0)
        if mode == "packed":
            batch = packed_tensors(sample, width, *args)
            size = len(sample[1]) + len(sample[2])
        else:
            order = np.argsort(np.frombuffer(sample[3], np.int32), kind="stable")
            batch = batch_tensors(sample, a.max_tok, *args, order)
            size = batch["toks"].numel() + 2 * batch["pos"].numel()
        if device.type == "cuda":
            torch.cuda.synchronize(device)
        return size

    for i in range(4 + a.runs):
        for mode in (list(timings) if i % 2 else list(reversed(timings))):
            start = perf_counter()
            size = prepare(mode, 7 + i)
            if i >= 4:
                timings[mode].append((perf_counter() - start) * 1000)
                sizes[mode].append(size)
    for mode in timings:
        print(f"{mode} median preparation {median(timings[mode]):.2f} ms, "
              f"mean token and position bytes {sum(sizes[mode]) / a.runs:,.0f}")


if __name__ == "__main__":
    main()
