"""Conversion of the raw buffers returned by the `om` extension into torch tensors."""
from __future__ import annotations

import numpy as np
import torch


def is_holdout_lb(pid: str) -> bool:
    """20 % of the leaderboard puzzles never appear in training (stable split by id)."""
    return sum(map(ord, pid)) % 5 == 0


def _pack(array, order):
    """Make one writable host copy, optionally gathering rows before widening on the GPU."""
    return array.copy() if order is None else array[order]


def obs_tensors(n, toks, pos, ntok, mask, max_tok: int, n_slots: int, n_act: int, device, order=None):
    """Observation part of a batch -> (toks long [n,T,S], pos float [n,T,2], ntok long [n], mask bool [n,A]).
    T is cut to the longest observation in the batch."""
    nt = np.frombuffer(ntok, np.int32)[:n]
    t_eff = max(1, int(nt.max()) if n else 1)
    tk = np.frombuffer(toks, np.uint8).reshape(n, max_tok, n_slots)[:, :t_eff]
    ps = np.frombuffer(pos, np.int16).reshape(n, max_tok, 2)[:, :t_eff]
    mk = np.frombuffer(mask, np.uint8).reshape(n, n_act)
    # widened on the device: the bytes that cross the bus stay u8/i16
    return (torch.from_numpy(_pack(tk, order)).to(device, non_blocking=True).long(),
            torch.from_numpy(_pack(ps, order)).to(device, non_blocking=True).float(),
            torch.from_numpy(_pack(nt, order)).to(device, non_blocking=True).long(),
            torch.from_numpy(_pack(mk, order)).to(device, non_blocking=True).bool())


def root_tensors(n, toks, pos, ntok, max_tok: int, n_slots: int):
    """`Library.root_obs` -> numpy (toks [n,max_tok,S], pos [n,max_tok,2], ntok [n])."""
    return (np.frombuffer(toks, np.uint8).reshape(n, max_tok, n_slots), np.frombuffer(pos, np.int16).reshape(n, max_tok, 2),
            np.frombuffer(ntok, np.int32)[:n])


def batch_tensors(sample, max_tok: int, n_slots: int, n_act: int, device, order=None):
    """Replay.sample(...) tuple -> dict of tensors."""
    b, toks, pos, ntok, mask, pol, val, src = sample
    t, p, n, m = obs_tensors(b, toks, pos, ntok, mask, max_tok, n_slots, n_act, device, order)
    policy = torch.from_numpy(_pack(np.frombuffer(pol, np.float32).reshape(b, n_act), order)).to(device)
    value = torch.from_numpy(_pack(np.frombuffer(val, np.float32)[:b], order)).to(device)
    source = _pack(np.frombuffer(src, np.uint8)[:b], order)
    return dict(toks=t, pos=p, ntok=n, mask=m, policy=policy, value=value, source=source, b=b)


def packed_tensors(sample, width, n_slots, n_act, device):
    """Transfer each packed buffer once and expose per-bucket views for the network."""
    n, toks, pos, ntok, mask, *targets, permutation = sample
    order = np.frombuffer(permutation, np.int32)
    lengths = np.frombuffer(ntok, np.int32)[order]
    def tensor(array):
        return torch.from_numpy(array).to(device, non_blocking=True)

    tk = tensor(np.frombuffer(toks, np.uint8).copy()).long().view(-1, n_slots)
    ps = tensor(np.frombuffer(pos, np.int16).copy()).float().view(-1, 2)
    nt = tensor(lengths).long()
    mk = tensor(np.frombuffer(mask, np.uint8).reshape(n, n_act)[order]).bool()
    chunks = []
    offset = 0
    for i in range(0, n, width):
        sl = slice(i, min(i + width, n))
        count = sl.stop - i
        size = count * int(lengths[sl].max())
        rows = slice(offset, offset + size)
        chunks.append((sl, (tk[rows].view(count, -1, n_slots), ps[rows].view(count, -1, 2), nt[sl], mk[sl])))
        offset += size
    if offset != len(tk) or offset != len(ps):
        raise ValueError("native batch and network bucket sizes disagree")
    b = dict(b=n, chunks=chunks, order=order)
    if targets:
        pol, val, src, *extra = targets
        if extra:
            roles = np.frombuffer(extra[0], np.uint8)[order]
            b["intent"] = tensor(roles & 7).long()
            b["assembly"] = tensor((roles & 8) != 0)
        b.update(policy=tensor(np.frombuffer(pol, np.float32).reshape(n, n_act)[order]),
                 value=tensor(np.frombuffer(val, np.float32)[order]),
                 source=np.frombuffer(src, np.uint8)[order])
    return b
