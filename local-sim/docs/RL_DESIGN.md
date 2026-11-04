# A learned solver for Opus Magnum on two RTX 4090s

Design for training a model that **suggests** machines: next instructions, part placements, whole
solutions and Sum-lowering edits. It builds on what exists: the Rust simulator (`om-core`, ~1 M simulated
cycles/s per core, verified identical to the browser engine) and four working solver families.

---

## 1. What kind of problem this is (and is not)

| Property | Consequence for the design |
|---|---|
| Deterministic, fully observed, single agent | No need for a learned dynamics model (MuZero); use the real simulator inside search, as AlphaZero does. |
| The output is a **program + layout**, checked by a simulator | Program synthesis with a verifier. Closest published successes: **AlphaDev** (Mankowitz et al., *Nature* 2023: AlphaZero over assembly programs, reward = correctness + latency) and **DeepCubeA** (Agostinelli et al., *Nat. Mach. Intell.* 2019: learned cost-to-go inside batched weighted A\*). |
| Validity is a cliff (one collision = worthless) | Never let the network propose illegal moves: the environment computes **action masks** by trying each move in the simulator (cheap: a step is 1–5 µs). |
| Reward is sparse and long-horizon (30–80 decisions) | Keep the **cyclic formulation** the planner already uses: an episode ends when the board is back at its start state with every product made once. That cuts the horizon by ~6× versus simulating 6 outputs. Add a value function and shaped auxiliary targets. |
| Objective is a scalar we can compute exactly (Sum), but scales differ wildly between puzzles | Use **relative rewards** (ranked reward, §5.3), never raw Sum. |
| Strong hand-written solvers already exist | Start with **imitation + learned guidance for those solvers** (fast wins), then expert iteration; do not start RL from scratch. |
| The simulator approximates the game (area in particular) | RL will exploit any gap. Every improvement that leaves the lab must be re-verified with **omsim's `libverify`** (C library, callable from Rust via FFI). |

**GPU vs CPU.** The simulator is branchy, sequential and collision-checked: a poor fit for a GPU. The GPU
work is the neural network — evaluating thousands of board states per batch. So: simulator and search on
CPU threads (Rust), network inference and training on the two 4090s.

---

## 2. What the model suggests (the four products)

1. **Next-move prior** — for a given board state and arm, a distribution over instructions
   (rotate ±, pivot ±, grab, drop, extend/retract, track ±). Used by search; shown in the UI as
   "suggested next instruction".
2. **Layout prior** — for an empty or partial layout, a distribution over placements of the next part
   (pointer over candidate cells × rotations). UI: a heatmap of good spots for each glyph/input/output.
3. **Value / cost-to-go** — from a state: expected cycles until the loop closes, probability of closing
   it, and the expected final Sum relative to the best known. Replaces the hand-written A\* heuristic and
   prunes NRPA/evolution candidates without simulating them to the end.
4. **Edit proposer** — given a *valid* solution, propose small edits (delete/swap instruction, move a
   part, change arm type…) ranked by predicted Sum gain. A learned version of the Hybrid's
   neighbourhood descent.

All four are heads of **one network** (shared encoder), so every training signal helps the others.

---

## 3. Data — where the training examples come from

### 3.1 Expert demonstrations (immediately available)
* **Community leaderboard solutions.** The zachtronics-leaderboards/om-leaderboard repository stores every
  Pareto-frontier record as a `.solution` file next to its score (tens of thousands of solutions over
  ~224 Sum-ranked puzzles plus every other category). Write a `.solution` → `Solution` importer (format is
  in omsim's `parse.c`/`decode.c`, including reset/repeat expansion), keep the ones our simulator
  reproduces exactly (same cycles/cost, area within tolerance), and convert each into a decision
  trajectory (layout decisions + per-cycle instructions). These are top-human quality.
* **Our own solvers.** The Rust pool already produces thousands of valid solutions per hour across
  generated puzzles; log every solution plus the search traces (A\* paths, NRPA best sequences,
  descent before/after pairs for the edit head).

### 3.2 Hindsight relabelling — unlimited verified data
Any machine that runs without collision and emits *some* molecule is a correct solution to the puzzle
"make that molecule". So: sample random layouts + tapes (the Evolution v2 generator does this), simulate,
collect every molecule that leaves a glyph/arm cycle in a steady loop, prune the machine to its minimal
form (descent), and emit `(puzzle = reagents → that molecule, solution)` pairs. This is Hindsight
Experience Replay (Andrychowicz et al., 2017) applied to synthesis, and the same trick AlphaGeometry
(Trinh et al., *Nature* 2024) used to make 100 M synthetic theorems. It removes the sparse-reward problem
for pretraining: every sample is a success.

### 3.3 Procedural curriculum
Extend `gen.rs` so the generated mix matches the **leaderboard's statistics** (molecule sizes, glyph mix,
number of inputs/outputs) with a difficulty knob. Train easy→hard; keep held-out seeds and ~20 % of
leaderboard puzzles out of all training for evaluation.

---

## 4. Representation and network

### 4.1 Tokens
Everything is a set of tokens on the hex grid; positions are **relative** (to the arm under decision, or
to the product's first atom), so the model is translation-invariant by construction.

| Token | Features |
|---|---|
| board atom | element (17), normal-bond mask (6 bits), triplex mask (18 bits), grabbed flag, on-which-glyph |
| part cell | part type (input k / output k / each glyph / track / arm base), cell index within the part |
| arm | type, rotation, length, grabbing, track index, gripper offsets |
| target atom | the product molecule (what must be built), and the *start state* (what the loop must return to) |
| global | cycle within loop, products made (mask), objective weights (see §5.4) |

Typical state: 30–80 tokens. Hex geometry enters as an **attention bias indexed by the relative hex
offset** (du, dv) clipped to radius 6 — a 13×13 learned table per head — so the model sees "adjacent",
"two apart on the same axis", etc. directly.

### 4.2 Symmetry
Augment with the 6 rotations and the reflection. A reflection swaps clockwise/counter-clockwise
instructions (rotate ↺/↻, pivot ↺/↻) — relabel actions accordingly, and it is an exact symmetry. That is
12× the data for free and a strong regulariser.

### 4.3 Network
* Encoder: transformer, d = 256, 8 layers, 8 heads, ~7 M parameters (scale to d = 512 / 12 layers,
  ~40 M, once data allows).
* Heads: instruction logits per arm (≤ 10, masked); placement pointer (dot product between a part
  embedding and cell tokens, masked to legal cells); value (expected relative Sum, success probability,
  cycles-to-close); edit scores (pointer over (tape position | part) × edit type).
* The puzzle prefix (reagents, products, start state) is encoded once per episode and cached; per-step
  inference only re-encodes the board tokens (KV cache for the prefix).

---

## 5. Training

### 5.1 Stage A — imitation (days 1–3 of GPU time)
Behaviour cloning on §3.1 + §3.2: cross-entropy on decisions, regression on value targets (true remaining
cycles; final Sum relative to the puzzle's best). bf16, AdamW, lr 3e-4 cosine, batch 2048 states, 12×
symmetry augmentation. This alone gives usable priors and a usable cost-to-go.

### 5.2 Stage B — plug the network into the existing solvers (no RL yet)
* **Planner v4 (DeepCubeA-style):** replace the hand-written heuristic in weighted A\* with the value
  head's cycles-to-close, and expand nodes in **batches** (pop 512 nodes, evaluate all children in one GPU
  call). Order children by the policy head. This is the most direct attack on puzzles like generated #23,
  where the hand heuristic gives no gradient.
* **NRPA with a neural prior:** initialise the playout policy from the network instead of uniform.
* **Evolution / Hybrid:** use the edit head as a learned mutation operator (sample edits ∝ predicted
  gain); use the value head to skip simulating hopeless children.
These become new runner versions (`planner@4`, `nrpa@2`, …) and are compared with the existing
**Compare** button.

### 5.3 Stage C — expert iteration (AlphaZero with Gumbel search)
Self-play on the curriculum: for each decision run **Gumbel AlphaZero** search (Danihelka et al., ICLR
2022) — it gives a policy improvement guarantee with only 16–32 simulations per move, which matters
because every simulation costs a network call. Targets: the improved policy from search; the value from the
episode's outcome.

**Reward.** Single-player, scale-free: **ranked reward** (Laterre et al., 2018): an episode's reward is +1
if its Sum beats the α-percentile (α ≈ 75 %) of recent episodes on the same puzzle, −1 otherwise; failed
episodes get −1 plus a small shaped term (products made, best partial molecule match — the features the
evolution fitness already computes). This turns "lower Sum" into a self-competition that keeps pushing.

**Layout and program in one episode.** Phase 1 places parts (pointer actions), phase 2 writes the loop one
cycle at a time (per-arm instructions, autoregressive over arms when there are several). Actions that
collide are masked by the environment.

### 5.4 One model for every leaderboard category
Feed the objective as input: weights (w_cost, w_cycles, w_area, w_instructions) sampled per episode;
reward ranks the weighted score. The same network then suggests Sum-, cost- or cycle-optimised machines
on request (preference-conditioned policy).

---

## 6. System architecture on two RTX 4090s

```
                         ┌──────────────── GPU 0 (inference) ────────────────┐
  Rust actors            │  batched forward, ~7 M-param model, bf16          │
  (om-core + MCTS,       │  dynamic batching: wait ≤ 2 ms or 1024 states     │
   N CPU threads) ──────►│                                                   │
     states, masks       └───────────────────────────────────────────────────┘
        ▲     │  priors / values                     ▲ new weights every ~2 min
        │     ▼                                      │
   trajectories ─► replay buffer (CPU RAM, ~2 M states, sharded) ─► GPU 1 (learner)
                                                                  PyTorch, bf16, AdamW
   evaluation thread: held-out puzzles, omsim libverify on every new best
```

* **No NVLink on the 4090**, so no model parallelism; each GPU holds the whole model. One GPU serves
  inference to the actors (SEED-RL style central inference, Espeholt et al. 2020), the other trains. For
  pure search/serving, both serve inference; for stage A, both train (DDP over PCIe is fine: a 7 M-param
  gradient is 14 MB).
* **Environment bindings:** a new `om-py` crate (PyO3) exposing a *batched* environment — `reset(puzzles)`,
  `step(actions)`, `masks()`, `observe()` → numpy arrays — in the style of EnvPool (Weng et al., 2022).
  Search (MCTS/Gumbel) runs **in Rust** with leaf evaluations collected into batches and handed to Python
  through one call per batch; Python never loops over states.
* **Serving in the app:** export to ONNX; `om-server` loads it with the `ort` crate (CUDA execution
  provider) as a new runner family `neural@1`, plus a **Suggest** mode in the UI (heatmap of placements,
  top-3 next instructions, "apply best edit").

### 6.1 Throughput budget (estimates to check in week 1)
| Item | Estimate |
|---|---|
| Forward cost, 7 M params × 64 tokens | ≈ 2·P·T ≈ 0.9 GFLOP |
| 4090 effective throughput on a small transformer | 50–80 TFLOP/s of the ≈ 165 bf16 dense on the spec sheet |
| ⇒ network evaluations per GPU | ~60–90 k / s |
| Gumbel search, 32 simulations × ~50 decisions | ~1 600 evaluations per episode ⇒ ~40–55 episodes / s on GPU 0 |
| CPU work per evaluation (simulate step + featurise) | ~5–10 µs ⇒ 1–2 cores keep GPU 0 busy; the rest run classical solvers and verification |
| Learner, batch 2048, ~3× forward cost | ~0.1 s / step ⇒ ~20 k states/s consumed vs ~80 k/s produced: replay ratio ≈ 0.25, fine |
| Per day | ~4 M self-play episodes |

### 6.2 Software stack
Rust (`om-core`, `om-py` via PyO3/maturin, `om-server` + `ort`), Python 3.11, PyTorch 2.x with
`torch.compile`, bf16, Weights & Biases (or TensorBoard) for curves, omsim's `libverify` for ground truth.

---

## 7. Milestones and how to know each worked

| # | Deliverable | Success criterion (held-out puzzles, equal wall time vs the current best runner) |
|---|---|---|
| M0 | `.solution` importer + verifier; `om-py` batched env; dataset builder incl. hindsight relabelling | ≥ 90 % of simulable leaderboard solutions reproduce omsim's cycles/cost exactly |
| M1 | Imitation model (stage A) | instruction top-1 accuracy ≥ 60 %, value MAE < 15 % of Sum |
| M2 | Planner v4 (learned heuristic, batched A\*) | solves generated #23 class; ≥ 2× faster to first solution on the generated mix |
| M3 | NRPA/Evolution with neural priors and learned edits | lower median Sum than Hybrid at 30 s per puzzle |
| M4 | Expert iteration (stage C) | beats every classical runner on Sum at equal time; gap to leaderboard records shrinks week over week |
| M5 | `neural@1` runner + Suggest UI | suggestions accepted by the user improve Sum in > 50 % of tries |

## 8. Risks and mitigations
* **Simulator ≠ game (area, rare collision cases).** Exact area as omsim computes it before trusting any
  area-heavy result; omsim `libverify` on every new best; keep the differential tests and add omsim to them.
* **Reward hacking.** RL will find simulator bugs. Treat every surprising improvement as a bug report
  until omsim confirms it.
* **Coverage of mechanics.** The 41 polymer puzzles and wheel parts are not simulated yet; the model can
  only learn what the simulator models. Add them before chasing those records.
* **Distribution shift** from generated to real puzzles. Match generator statistics to the leaderboard;
  measure on held-out real puzzles, not only generated ones.
* **Long multi-arm programs.** Factorise per arm and per cycle; add macro-actions ("move molecule from
  station A to B", computed by the existing A\*) if horizons stay too long.

## 9. First week, concretely
1. `.solution` reader in `om-core` (omsim decode rules), verified against the leaderboard repo.
2. `om-py`: batched env + `solution → trajectory` (the NRPA `seq_for` logic generalised to multi-arm).
3. Hindsight generator: random machines → minimal machines → (puzzle, solution) pairs; 10 M states.
4. Stage A model on one 4090 while the other runs the data generators; check M1.
5. Planner v4 behind the Compare button.
