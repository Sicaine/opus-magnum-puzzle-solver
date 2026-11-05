"""Conversion of the raw buffers returned by the `om` extension into torch tensors."""
from __future__ import annotations

import numpy as np
import torch


def is_holdout_lb(pid: str) -> bool:
    """20 % of the leaderboard puzzles never appear in training (stable split by id)."""
    return sum(map(ord, pid)) % 5 == 0


def obs_tensors(n, toks, pos, ntok, mask, max_tok: int, n_slots: int, n_act: int, device):
    """Observation part of a batch -> (toks long [n,T,S], pos float [n,T,2], ntok long [n], mask bool [n,A]).
    T is cut to the longest observation in the batch."""
    nt = np.frombuffer(ntok, np.int32)[:n]
    t_eff = max(1, int(nt.max()) if n else 1)
    tk = np.frombuffer(toks, np.uint8).reshape(n, max_tok, n_slots)[:, :t_eff]
    ps = np.frombuffer(pos, np.int16).reshape(n, max_tok, 2)[:, :t_eff]
    mk = np.frombuffer(mask, np.uint8).reshape(n, n_act)
    # widened on the device: the bytes that cross the bus stay u8/i16
    return (torch.from_numpy(tk.copy()).to(device, non_blocking=True).long(),
            torch.from_numpy(ps.copy()).to(device, non_blocking=True).float(),
            torch.from_numpy(nt.astype(np.int64)).to(device, non_blocking=True),
            torch.from_numpy(mk.copy()).to(device, non_blocking=True).bool())


def root_tensors(n, toks, pos, ntok, max_tok: int, n_slots: int):
    """`Library.root_obs` -> numpy (toks [n,max_tok,S], pos [n,max_tok,2], ntok [n])."""
    return (np.frombuffer(toks, np.uint8).reshape(n, max_tok, n_slots), np.frombuffer(pos, np.int16).reshape(n, max_tok, 2),
            np.frombuffer(ntok, np.int32)[:n])


def batch_tensors(sample, max_tok: int, n_slots: int, n_act: int, device):
    """Replay.sample(...) tuple -> dict of tensors."""
    b, toks, pos, ntok, mask, pol, val, src = sample
    t, p, n, m = obs_tensors(b, toks, pos, ntok, mask, max_tok, n_slots, n_act, device)
    policy = torch.from_numpy(np.frombuffer(pol, np.float32).reshape(b, n_act).copy()).to(device)
    value = torch.from_numpy(np.frombuffer(val, np.float32)[:b].copy()).to(device)
    source = np.frombuffer(src, np.uint8)[:b].copy()
    return dict(toks=t, pos=p, ntok=n, mask=m, policy=policy, value=value, source=source, b=b)
