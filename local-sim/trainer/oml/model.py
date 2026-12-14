"""The network: a transformer over hex-grid tokens.

Each token has N_SLOTS categorical features (embedded and summed) and an axial hex position.
Positions enter only through 2-D rotary embeddings on (u, v), so attention depends on the
*relative* offset between two tokens: the model is translation-invariant by construction and
works with fused attention kernels (no T x T bias tensor to materialise).

Heads:
  * policy - logits over the 12 actions for the arm being decided (masked to legal actions);
    reads the query arm's token together with the global token,
  * value  - expected ranked reward in [-1, 1], read from the global token,
  * layout scorer - from the features of a starting state: will the network solve this layout, and
    how large is its Sum against the puzzle's other solved layouts. Trained on finished attempts,
    without touching the shared layers, and used to choose layouts.
"""
from __future__ import annotations

import math

import torch
import torch.nn as nn
import torch.nn.functional as F

SIZES = {
    "tiny": dict(d=64, layers=2, heads=4, ff=4),
    "tiny (CPU test)": dict(d=64, layers=2, heads=4, ff=4),
    "small (7M)": dict(d=256, layers=8, heads=8, ff=4),
    "medium (40M)": dict(d=512, layers=12, heads=8, ff=4),
}
T_ARM = 6
N_INS = 12  # instructions and END; the actions after them point at tokens (docs/P3.md)
S_POINTER = 16  # the slot that labels a token as action N_INS + label - 1
F_QUERY = 2


class HexRope(nn.Module):
    """Rotary embedding over the two axial coordinates: half the head dims rotate with u, half with v."""

    def __init__(self, head_dim: int, base: float = 64.0):
        super().__init__()
        assert head_dim % 4 == 0, "head dim must be a multiple of 4"
        n = head_dim // 4
        self.register_buffer("inv", base ** (-torch.arange(n, dtype=torch.float32) / n), persistent=False)

    def angles(self, pos: torch.Tensor):
        # pos [B, T, 2] -> cos, sin [B, 1, T, D/2]
        a = torch.cat([pos[..., 0:1] * self.inv, pos[..., 1:2] * self.inv], dim=-1)
        return a.cos()[:, None], a.sin()[:, None]

    @staticmethod
    def apply(x: torch.Tensor, cos: torch.Tensor, sin: torch.Tensor) -> torch.Tensor:
        h = x.shape[-1] // 2
        x1, x2 = x[..., :h], x[..., h:]
        cos, sin = cos.to(x.dtype), sin.to(x.dtype)
        return torch.cat([x1 * cos - x2 * sin, x1 * sin + x2 * cos], dim=-1)


class Block(nn.Module):
    def __init__(self, d: int, heads: int, ff: int):
        super().__init__()
        self.h, self.dh = heads, d // heads
        self.ln1 = nn.LayerNorm(d)
        self.qkv = nn.Linear(d, 3 * d)
        self.proj = nn.Linear(d, d)
        self.ln2 = nn.LayerNorm(d)
        self.mlp = nn.Sequential(nn.Linear(d, ff * d), nn.GELU(), nn.Linear(ff * d, d))

    def forward(self, x, cos, sin, attn_mask):
        B, T, D = x.shape
        q, k, v = self.qkv(self.ln1(x)).view(B, T, 3, self.h, self.dh).permute(2, 0, 3, 1, 4)
        q, k = HexRope.apply(q, cos, sin), HexRope.apply(k, cos, sin)
        a = F.scaled_dot_product_attention(q, k, v, attn_mask=attn_mask)
        x = x + self.proj(a.transpose(1, 2).reshape(B, T, D))
        return x + self.mlp(self.ln2(x))


class Net(nn.Module):
    def __init__(self, slot_vocab: list[int], n_act: int, size: str = "small (7M)"):
        super().__init__()
        cfg = SIZES[size]
        d = cfg["d"]
        self.size, self.slot_vocab, self.n_act = size, list(slot_vocab), n_act
        self.emb = nn.ModuleList(nn.Embedding(v, d) for v in slot_vocab)
        self.rope = HexRope(d // cfg["heads"])
        self.blocks = nn.ModuleList(Block(d, cfg["heads"], cfg["ff"]) for _ in range(cfg["layers"]))
        self.ln_f = nn.LayerNorm(d)
        self.pol = nn.Sequential(nn.Linear(2 * d, d), nn.GELU(), nn.Linear(d, N_INS))
        # pointer: the query's features against each labelled token's
        self.ptr_q, self.ptr_k = nn.Linear(2 * d, d), nn.Linear(d, d)
        self.val = nn.Sequential(nn.Linear(d, d), nn.GELU(), nn.Linear(d, 1))
        lay_head = lambda: nn.Sequential(nn.Linear(2 * d, d), nn.GELU(), nn.Dropout(0.1), nn.Linear(d, 1))
        self.lay_solved, self.lay_sum = lay_head(), lay_head()
        self.register_buffer("lay_steps", torch.zeros(1, dtype=torch.long))
        for e in self.emb:
            nn.init.normal_(e.weight, std=0.02 / math.sqrt(len(slot_vocab)))
        # unlabelled tokens get nothing from the pointer slot: a checkpoint from before it answers as it did
        if len(self.emb) > S_POINTER:
            nn.init.zeros_(self.emb[S_POINTER].weight)

        # Auxiliary training head. Inference still returns exactly policy and value.
        self.handling = nn.Linear(2 * d, 4)

    def load_state_dict(self, state_dict, *a, **k):
        # parts newer than the checkpoint (layout scorer, pointer) keep their fresh weights
        own = {n: v for n, v in self.state_dict().items() if n not in state_dict}
        return super().load_state_dict({**own, **state_dict}, *a, **k)

    def for_inference(self):
        """Weights in bf16 without autocast. torch.compile under autocast gave wrong answers on padded batches:
        up to 72 % of the moves changed. The angles stay float32, cast to bf16 only after the sine."""
        self.bfloat16().eval()
        self.rope.inv = self.rope.inv.float()
        return self

    def encode(self, toks, pos, ntok):
        """Token features [B,T,D] and the mask of real tokens [B,T]."""
        B, T, S = toks.shape
        x = self.emb[0](toks[..., 0])
        for s in range(1, S):
            x = x + self.emb[s](toks[..., s])
        valid = torch.arange(T, device=toks.device)[None, :] < ntok[:, None]
        attn_mask = valid[:, None, None, :]
        cos, sin = self.rope.angles(pos)
        for blk in self.blocks:
            x = blk(x, cos, sin, attn_mask)
        return self.ln_f(x), valid

    def layout_scores(self, toks, pos, ntok):
        """Starting states -> (logit of solving [B], predicted log Sum relative to the puzzle [B])."""
        with torch.no_grad():
            x, valid = self.encode(toks, pos, ntok)
            w = valid[..., None].to(x.dtype)
            f = torch.cat([x[:, 0], (x * w).sum(1) / w.sum(1)], dim=-1).float()
        return self.lay_solved(f).squeeze(-1), self.lay_sum(f).squeeze(-1)

    def forward(self, toks, pos, ntok, mask, handling=False):
        """toks long [B,T,S]; pos float [B,T,2]; ntok long [B]; mask bool [B,A] -> (logits [B,A], value [B])."""
        B, T = toks.shape[:2]
        x, valid = self.encode(toks, pos, ntok)
        is_q = (toks[..., 0] == T_ARM) & ((toks[..., 7] & F_QUERY) > 0) & valid
        q_idx = is_q.to(torch.int32).argmax(dim=1)
        hq = x[torch.arange(B, device=x.device), q_idx]
        hc = x[:, 0]
        h = torch.cat([hq, hc], dim=-1)
        logits = self.pol(h).float()
        if self.n_act > N_INS:
            # each labelled token scores its own action; unlabelled ones land in a spare column that is dropped
            score = torch.einsum("bd,btd->bt", self.ptr_q(h), self.ptr_k(x)).float() / math.sqrt(x.shape[-1])
            lab = toks[..., S_POINTER].clamp(0, self.n_act - N_INS) if toks.shape[-1] > S_POINTER else torch.zeros_like(toks[..., 0])
            col = torch.where((lab > 0) & valid, lab - 1, self.n_act - N_INS)
            # an offer may show as several tokens: it scores as the best of them
            ptr = torch.full((B, self.n_act - N_INS + 1), -1e9, device=x.device, dtype=score.dtype).scatter_reduce(1, col, score, "amax")
            logits = torch.cat([logits, ptr[:, :-1]], dim=-1)
        logits = logits.masked_fill(~mask, -1e9)
        value = torch.tanh(self.val(hc).squeeze(-1).float())
        if handling:
            return logits, value, self.handling(h).float()
        return logits, value


@torch.no_grad()
def padding_error(fast, plain, n_slots: int, n_act: int, device, n=16, T=64) -> tuple[float, float]:
    """Random padded batch through `fast` against each sample alone through `plain`: (mean logit gap, share of
    moves that changed). Padding must not change an answer, and it is a silent failure when it does."""
    g = torch.Generator().manual_seed(1)
    toks = torch.zeros(n, T, n_slots, dtype=torch.long)
    toks[:, :, 0] = torch.randint(1, 6, (n, T), generator=g)
    toks[:, 0, 0], toks[:, 1, 0], toks[:, 1, 7] = 1, T_ARM, F_QUERY
    pos = torch.randint(-8, 9, (n, T, 2), generator=g).float()
    nt = torch.randint(4, T, (n,), generator=g)
    nt[0] = T
    toks, pos, nt = toks.to(device), pos.to(device), nt.to(device)
    mask = torch.ones(n, n_act, dtype=torch.bool, device=device)
    batch = fast(toks, pos, nt, mask)[0].float()
    alone = torch.cat([plain(toks[i:i + 1, :nt[i]], pos[i:i + 1, :nt[i]], nt[i:i + 1], mask[i:i + 1])[0] for i in range(n)]).float()
    return float((batch - alone).abs().mean()), float((batch.argmax(1) != alone.argmax(1)).float().mean())


def n_params(m: nn.Module) -> int:
    return sum(p.numel() for p in m.parameters())


def losses(logits, value, policy, value_t, value_weight: float = 0.5, assembly=None):
    """Soft-target cross-entropy (search policies or one-hot demonstrations) + value MSE."""
    logp = F.log_softmax(logits, dim=-1)
    per_move = -(policy * logp.clamp_min(-1e4)).sum(-1)
    # Bounded emphasis for coordinated demonstration moves. No change
    # to the observation vocabulary, inference or the value target.
    if assembly is not None:
        per_move = per_move * (1.0 + .25 * assembly.float())
    pl = per_move.mean()
    vl = F.mse_loss(value, value_t)
    acc = (logits.argmax(-1) == policy.argmax(-1)).float().mean()
    return pl + value_weight * vl, pl.detach(), vl.detach(), acc.detach()
