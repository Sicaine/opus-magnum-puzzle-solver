# A learned solver for Opus Magnum on two RTX 4090s

This is the design for training a model that **suggests** machines: next instructions, whole programs
and, later, part placements and Sum-lowering edits. It builds on four things:

- the Rust simulator (`om-core`), which reproduces omsim on 99 % of the community leaderboard records (§8);
- the classical solvers;
- the Training tab;
- the RL stack in `om-core/src/rl`, `om-py` and `trainer/`, which is built and tested on CPU (§9).

The plan is **AlphaZero with a warm start**, in two stages:

1. **Imitation.** Learn from leaderboard records, classical-solver solutions and hindsight-relabelled
   random machines.
2. **Self-play.** Gumbel AlphaZero search with the network as prior and value. The network trains on the
   search's improved policies and the episodes' ranked rewards.

An intermediate "plug the network into the classical solvers" stage was considered and dropped as a
stage. It remains a possible *product* of a trained checkpoint (§2).

---

## 1. What kind of problem this is

| Property | Consequence for the design |
|---|---|
| Deterministic, fully observed, single agent | No learned dynamics model (MuZero) is needed. Search uses the real simulator, as AlphaZero does. |
| The output is a **program + layout**, checked by a simulator | Program synthesis with a verifier. The closest published successes are **AlphaDev** (AlphaZero over assembly programs) and **DeepCubeA** (learned cost-to-go inside batched A\*). |
| Validity is a cliff (one collision = worthless) | The network never proposes illegal moves. The environment computes **action masks** by simulating each candidate (§4.2). |
| Reward is sparse and long-horizon | Programs are written cycle by cycle for one loop of the machine. The episode ends when the agent closes the loop. The full 6-output run is evaluated once, at the end. |
| Sum scales differ wildly between puzzles | **Ranked reward** (§5.2) is used, never raw Sum. |
| Strong hand-written solvers and 10 000 top-human solutions exist | Self-play starts from imitation, not from scratch. |

**GPU vs CPU.** The simulator is branchy, sequential and collision-checked, a poor fit for a GPU. The GPU
work is the network, which evaluates thousands of board states per batch. So the simulator and search run
on CPU threads (Rust), and inference and training run on the two 4090s.

---

## 2. What the model suggests

1. **Next-instruction prior.** For a board state and the arm being decided: a distribution over the 11
   instructions plus END. It is used by the search and shown in the tab's "live look inside" panel.
2. **Value.** From a state: the expected ranked reward of finishing the program from here. Search uses it
   to prune hopeless branches.
3. Later products of the same network (not trained yet):
   - a **layout head**: pointer over candidate placements;
   - an **edit head**: rank small edits of a valid solution;
   - **neural versions of the classical solvers**: Planner with the value head as A\* heuristic, NRPA with
     the policy as playout prior. These become new runner versions behind the Race tab's Compare button.

---

## 3. Data

### 3.1 Leaderboard demonstrations (`leaderboard_demos`)
`opus-lab verify` replays every record of the zachtronics-leaderboards/om-leaderboard repository. Of the
9 020 records on puzzles we simulate, 8 934 reproduce cycles, cost and area exactly.

Each reproduced record becomes a decision sequence for its own layout:

- **Decisions.** Each cycle, the instruction each arm executes becomes the target. Instructions that do
  nothing are relabelled as no-ops.
- **END label.** Added only when no arm's tape wraps past the period, because only then does replaying
  the sequence give exactly the same program. Many records start arms on different cycles; those keep their
  per-cycle targets without the END label.
- **Value target.** The record's rank by Sum among that puzzle's records: best +1, worst −0.5.

With programs up to 64 cycles long, this gives 7 665 demonstrations and 1.47 M decisions. Raising the
maximum length adds more.

### 3.2 Hindsight relabelling (`hindsight`)
Any machine that runs without collision and leaves some molecule lying free is a correct solution to the
puzzle "make that molecule". The hindsight generator works like this:

1. Sample a random machine with the Evolution v2 generator.
2. Simulate four periods.
3. Prefer molecules that reappear at the same place one period later.
4. Put an output there and evaluate.
5. Prune the machine greedily, keeping it only while it stays valid and its Sum does not get worse.

About 1 in 8 random machines yields a valid puzzle. That is roughly 200 new solved puzzles per second per
core: unlimited data with no sparse-reward problem (Hindsight Experience Replay; AlphaGeometry's
synthetic theorems).

### 3.3 Classical solvers
Best solutions from `opus-lab serve` (`opus-lab-results.json`) and solver runs started by the trainer
(`add_solver_runs`).

### 3.4 Held out
These puzzles never appear in training and are used only for evaluation:

- every 5th leaderboard puzzle (stable split by id);
- the generated set with seed 7, the one shown in the Race tab.

---

## 4. Environment and representation

### 4.1 Episode
The layout is fixed per task:

- **Leaderboard tasks**: expert layouts.
- **Classical tasks**: the solver's layout.
- **Sampled tasks**: the Planner's hub sampler or the evolution generator.

The agent writes the program one cycle at a time. Within a cycle, each arm in turn picks one of
`O a d q e w s g t f r`. The first decision of a cycle may instead be **END**. The simulator runs the cycle
once every arm has chosen.

END turns the written grid into tapes exactly the way the game repeats a program:

- the period is the number of cycles written;
- each arm starts at its first instruction;
- trailing no-ops still count toward the period.

The whole solution is then evaluated by the normal simulator, so every finished episode has a real Sum.
Demonstrations are tested to replay to exactly the same score: 311 of 311 in `tests/rl.rs`.

### 4.2 Masks
An action is legal if it:

- does something: no grab when already grabbing or with nothing under any gripper, no pivot when holding
  nothing, no extend past length 3, no track move off the end; and
- simulates without error, given the choices of the arms already decided and no-ops for the arms still
  to decide.

By induction, no-op is always legal. Masking costs about 11 simulated cycles per decision.

### 4.3 Tokens (`feat.rs`)
A state is a set of up to 160 tokens on the hex grid:

- a global token;
- arms, grippers and track hexes;
- glyph cells;
- input and output cells, where the required product sits;
- board atoms, nearest to the decided arm first.

Each token has 16 small categorical features, embedded and summed. They are:

- kind, element, bond mask and triplex directions;
- glyph type and cell;
- arm type and pose, flags (grabbing, decided arm, held, gripper full);
- reagent or product index;
- the arm's last three instructions and the instruction already chosen this cycle;
- cycle or start time;
- arm offset from its start pose (what the loop must return to), and arm id.

Augmentation applies all six board rotations. Instructions are rotation-invariant, so the targets do not
change. Reflection, which swaps ↺/↻, is not implemented yet.

### 4.4 Network (`trainer/oml/model.py`)
- **Encoder.** Pre-LN transformer:
  - tiny: d 64 / 2 layers, 0.16 M parameters, for CPU tests;
  - small: d 256 / 8 layers, 6.7 M parameters;
  - medium: d 512 / 12 layers, about 40 M parameters.
- **Positions.** 2-D rotary embeddings on the axial coordinates (half of each head's dimensions rotate
  with u, half with v). Attention depends only on the relative hex offset, so the model is
  translation-invariant. This replaces the learned 13×13 relative bias table of the first draft: same
  inductive bias, and it works with fused attention kernels without a T×T bias tensor per layer.
- **Heads.**
  - Policy: the decided arm's token concatenated with the global token, passed through an MLP to 12
    logits, masked.
  - Value: the global token, passed through an MLP and tanh.

---

## 5. Training

### 5.1 Stage 1: imitation
- **Loss.** Soft-target cross-entropy on decisions (one-hot for demonstrations) plus 0.5 × value MSE.
- **Optimiser.** AdamW, lr 3e-4 with a 500-step warm-up, bf16 on GPU.
- **Batch mix.** Sources are mixed by the tab's settings (leaderboard / solver / hindsight shares). The
  sampler accepts each source with probability ∝ share / count.
- **Finish criterion.** Held-out instruction accuracy ≥ `target_accuracy` (default 60 %) or `max_steps`.
  The server then advances to self-play if `auto_advance` is on.

### 5.2 Stage 2: self-play (Gumbel AlphaZero, `search.rs`)
For every decision, the search runs as in Danihelka et al., ICLR 2022:

- **Root.** Gumbel-top-k sampling of candidate actions (k = 8), then sequential halving over `lookaheads`
  simulations.
- **Interior nodes.** The deterministic selection argmax π′(a) − N(a)/(1+ΣN), where
  π′ = softmax(logits + σ(completed Q)).
- **Forced moves.** A decision with at most one legal action needs no search and no network call.

Training targets:

- **Policy:** π′ at the root.
- **Value:** the episode's ranked reward.

**Ranked reward** (Laterre et al. 2018) compares the episode's objective with the `reward_percentile`
of the last 64 valid attempts on the same puzzle:

| Episode result | Reward |
|---|---|
| Beats it | +1 |
| Ties it | 0 |
| Valid but worse | −0.5 |
| Fails | −1 + 0.3 × progress (outputs made, best partial match) |

The objective is w_cost·cost + w_cycles·cycles + w_area·area. Weights of 1/1/1 give Sum; other weights
target the other leaderboard categories.

Training batches aim for 70 % self-play and 30 % demonstrations, in the imitation mix, so priors are not
forgotten. Each source's share is scaled by how much it holds, up to 200 000 decisions. The actor's inference copy of the weights is refreshed every 10 s.

**Failed attempts as demonstrations.** A failed program that closed its loop (every arm back at its start
pose, empty grippers) is cut there and relabelled like a random machine (§3.2): what it left lying free
becomes the product of a new puzzle, with END as the last decision. The observation also carries the
number of arms still open, on the global token.

**Teacher.** An optional direction token marks the next place for the decided arm (input, transmutation
glyph, bonding glyph, output), from what it holds compared with the product. Attention only sees relative
positions, so one token works as a pointer. It is a rule, not a model.

**Curriculum.** Generated puzzles are sampled within [difficulty_min, difficulty_max] and leaderboard
puzzles with `leaderboard_share`. Both are live settings.

---

## 6. System on two RTX 4090s

```
            Rust: N searches (SelfPlay.advance, all cores)      ┌── GPU 0: inference ──┐
  tasks ──► masks, simulation, tree bookkeeping ── leaves ────► │ one batched forward  │
            ▲                               ◄── priors/values ─ └──────────────────────┘
            │ finished episodes (actions + π′ + reward)               ▲ weights every 10 s
            ▼                                                         │
  Replay (Rust, compact: layout + 1 byte + 12 floats per decision) ──► GPU 1: learner
            ▲ hindsight / solver / leaderboard demonstrations       (observations rebuilt by
                                                                     replaying, in parallel)
```

- Episodes are stored compactly; observations are regenerated on demand by replaying the simulator. A
  2 M-decision buffer is about 100 MB.
- All of this runs in **one Python process** with four threads: learner, actor, data and eval. Every heavy
  call releases the GIL: the Rust calls (`advance`, `feed`, `sample`) and the PyTorch kernels.
- There is **no NVLink** on the 4090, so each GPU holds the whole model. GPU 0 serves the actors and the
  evaluation; GPU 1 trains. Both are settings in the tab.

### 6.1 Throughput: why "~4 M episodes a day" and what bounds it
The simulator is not the bottleneck. One cycle costs 1–5 µs, so the 30 cores of the box simulate
millions of cycles per second. One episode, however, is about 50 decisions, and each decision runs a
search with 16–32 simulations, **each needing a network evaluation** of a 60–160-token state.

| Item | Estimate |
|---|---|
| Forward pass, 7 M params × ~100 tokens | ≈ 1.4 GFLOP |
| 4090 at a realistic 50–80 TFLOP/s on a small transformer | ~40–60 k evaluations/s |
| Per episode: 50 decisions × 16 simulations, minus forced moves (often half) | ~400–800 evaluations |
| ⇒ episodes on GPU 0 | ~50–150/s ⇒ **4–13 M per day** |
| CPU per evaluation (mask ≈ 11 cycles + step + featurise) | ~20–40 µs ⇒ 4–8 cores keep GPU 0 busy |
| Learner: batch 2048, ~3× forward cost | ~6 steps/s ⇒ ~12 k states/s consumed vs ~25–50 k/s produced |

The levers, in order:

1. Fewer look-aheads (Gumbel stays a policy improvement down to about 8).
2. A smaller model, or `torch.compile` with bf16.
3. Both GPUs for inference, with the learner sharing GPU 1.
4. Caching the puzzle-prefix tokens.

Measured on this repository's 4-core box with no GPU, the tiny model and a dummy network: about 20 k
leaf evaluations/s on the Rust side.

---

## 7. Evaluation and milestones

**Evaluation** (eval thread, after every `eval_every` checkpoints):

- greedy search (no Gumbel noise) on every held-out puzzle, over sampled layouts plus the classical
  solver's layout;
- the best Sum is compared with Hybrid@1 (cached baseline) and with the leaderboard record.

The tab shows the solve rate, the median gap and a per-puzzle table for every evaluated checkpoint.

| # | Deliverable | Criterion (held-out puzzles) | Status |
|---|---|---|---|
| M0 | `.solution` importer + verifier, environment, bindings, hindsight, trainer | ≥ 90 % of simulable records reproduce exactly | **done**: 99.0 % |
| M1 | Imitation model | instruction top-1 ≥ 60 %, value MAE < 15 % of Sum | runs on CPU (tiny: 60 % in under 1 min on generated data); needs the GPU box for the leaderboard data |
| M2 | Self-play | beats Hybrid@1 on median Sum at equal wall time | pending GPU time |
| M3 | Layout head, so the network chooses parts too | solves puzzles without sampled layouts | design only |
| M4 | `neural@1` runner in the Race tab (ONNX via `ort`) + Suggest mode | suggestions improve Sum in > 50 % of tries | export is done (promote → ONNX); runner pending |

---

## 8. Simulator fidelity (what RL will exploit)

`opus-lab verify --repo <om-leaderboard>` currently gives:

- 8 934 of 9 020 records exact (99.0 %);
- 39 with area off by at most ±4;
- 47 failing.

41 of the failures are a single 2025 tournament puzzle (PASS_THROUGH_ALLOY) whose two-atom input
collides on cycle 2 under our rules. Its records rely on behaviour we do not model.

The rules now ported from omsim:

- identical movements may share a molecule;
- an arm executing no motion fails if it holds a moving atom;
- collision checks sample at fractions 2^-k, chosen by the largest rotation radius, with the end point
  excluded;
- moving arm bases collide with each other and with atoms;
- the swing area of long arms;
- shared tracks;
- trailing no-ops lengthen the period.

Not simulated:

- polymer and production puzzles;
- the equilibrium glyph;
- Van Berlo's wheel and the other baron parts;
- halt instructions.

The risk is that RL exploits a remaining gap. The mitigation is that every candidate record is written
as a `.solution` file and only counts once omsim confirms it.

## 9. Implementation map

| Piece | Where | Tests |
|---|---|---|
| `.solution` reader, verify | `om-core/src/files.rs`, `opus-lab verify` | leaderboard replay (§8) |
| Environment, masks, END semantics | `om-core/src/rl/env.rs` | `tests/rl.rs`: demos replay to the same score; masked-legal actions never fail |
| Tokens | `om-core/src/rl/feat.rs` | vocab bounds checked in `tests/rl.rs` |
| Demonstrations, hindsight, replay store | `om-core/src/rl/data.rs` | hindsight validity, replay sampling |
| Gumbel search, batched self-play | `om-core/src/rl/search.rs` | uniform-network episodes finish and replay |
| Python bindings | `om-py` (PyO3, abi3) | `scripts/smoke-test.sh` |
| Network, trainer, protocol client | `trainer/oml` | offline `--profile cpu-smoke`; live against `opus-lab serve` |
| GPU box setup | `scripts/setup-gpu-box.sh` | – |
