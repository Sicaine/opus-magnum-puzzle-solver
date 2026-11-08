# `modulo@1`: period-first machines with exact timing

Strategy for the last runner, reviewed against the simulator (`om-core/src/sim.rs`) before any code. The research is in
`reports/New Opus Magnum solver approach.md`. Nothing here is built. Numbers marked *estimate* are not measured.

## The idea in one paragraph

Records differ from our machines in structure, not in instruction count: about twice the arms, short tapes, one shared
period. Every runner we have searches tapes first and finds parallelism by accident (Evolution's `split`, Width's
`compress`). `modulo@1` turns the order around, the way record setters and robot-cell schedulers work. It first chooses a
*topology*: which arms sit where, and which arm carries which molecule between which two poses. A microsecond bound
says what period that topology could reach at best. Only the best topologies go to an exact cyclic scheduler. The
scheduler places every motion of every arm on a ring of P ticks, with collisions, hand-offs and glyph firings as bit
masks, and proves the lowest period the topology allows. The simulator then checks the finished machine from an
empty board.

## What the review changed

The report's plan has the right core but ten problems. Each is listed with its fix, and the fixes are in the design
below.

1. **The objective was "period first".** Sum trades parts against cycles. Cycles ≈ L + (6/m − 1)·P for m products per
   period, so one tick of period is worth about 5 Sum. An arm1 (20) pays for itself only if it removes 4 ticks, an arm2,
   arm3 or arm6 (30) only at 6 ticks, a piston (40) at 8.
   *Fix:* the outer search ranks topologies by an **estimated Sum**: cost, plus area from the motion sweeps, plus
   L_lb + 5·P_lb. The scheduler minimises cycles for its topology, not P alone. It walks P upward from the bound and
   stops when 5·(P − P_best) exceeds the latency it could still save.

2. **OR-Tools in Python, through `om-py`.** That adds a C++ dependency and FFI round trips. It also does not fit the
   runner contract (`iterate(ms)`, resumable, time-shared in the race). The problem is tiny: a few arms, a few dozen
   motions and P ≤ 64. *Fix:* an **exact depth-first search in Rust over bit masks**, built into the runner. If a model
   ever outgrows it, a SAT backend (`rustsat` with CaDiCaL) can be added behind the same interface.

3. **The report's "Level B" (Booleans for every atom and pose per tick) is a trap.** Glyphs fire after *every*
   half-cycle on whatever rests on them. Bonds change molecule identity, and inputs respawn when their cells clear.
   Encoding that would rebuild the simulator in clauses. *Fix:* keep only **Level A**. Atoms move only while held, so
   their whole trajectory follows from the arms' motions. Freedom at the instruction level comes from the **motion
   library**: several alternative instruction words per transfer, such as turning the other way round, pivoting
   before or after, or riding the track first. The scheduler picks one per transfer.

4. **Multi-gripper arms were missing from the model.**
   - `f` grabs with *every* gripper that sits over an atom (`grab_phase`), so the other grippers' cells must be empty
     at grab time.
   - A loop closes when the arm's rotation returns modulo 6/g for g grippers, not modulo 6. The commonest record shape
     (arm1 + arm6) depends on this: the spinner advances one gripper per period.
   - *Fix:* both become constraints. A gripper-advance step joins the library as a cheap way to close a loop, and it
     replaces the walk back.

5. **Glyph side effects.** Atoms resting on a glyph cell at the end of a half-cycle fire it. A bonder bonds *any* two
   atoms on its two cells, from different molecules too, so two transfers that each pause on one bonder cell bond
   each other. Calcification, projection and the others are not idempotent on the wrong atom.
   - *Fix:* every glyph cell is a resource with a list of intended users at intended ticks. Any other rest on it is a
     conflict. A moving atom crossing a glyph cell *during* a motion does not fire it, which matches the simulator:
     glyphs see positions only after a half-cycle.

6. **Inputs are permanent obstacles.**
   - An input respawns after the half-cycle in which its cells clear (`spawn_inputs` in `post_half`).
   - In steady state an input cell is therefore occupied at every tick: free only while the motion that carries its
     atom off is under way, and refilled at the end of that half-cycle.
   - The input rate limit is one grab every 2 ticks per input: grab, then move away.
   - *Fix:* each input is a static obstacle with a one-tick opening after its grab. The rate bound uses 2 ticks per
     grab per input copy.

7. **The start-up transient.** Leading blanks delay an arm only on the first loop (`start` in `compile`). In a modulo
   schedule each motion belongs to an iteration stage. During the first loops, motions of earlier stages act on atoms
   that do not exist yet: they grab nothing and move nothing, which is harmless. Partial molecules on a bonder bond
   the atoms that are there, as in steady state.
   - *Fix:* each arm's `start` is the first tick of its stage-0 work. The simulator check from the empty board is the
     final gate, and a rare start-up failure retries with one more lead tick on the offending arm.

8. **The topology half was vague** ("line balancing plus mined patterns"). That is the half with no exact method.
   *Fix:* two concrete sources, in this order:
   - **Redistribute (source R).** Start from any working machine of any runner: Pipeline, Width, Evolution, the race's
     stored best, or a record. Trace its transfers (generalising Evolution's `trace` to multi-gripper arms), then
     re-solve who carries what with new arm seats. Coverage comes for free: 192 of 224 leaderboard puzzles already
     have a machine. Pipeline's long track rides split into relay legs between a few compact arms.
   - **Grow (source G).** Compact hub clusters built around the recipe's glyphs from a small library of station shapes
     (hub arm1, arm2 shuttle, arm6 spinner, piston push, two arms per input). Seat priors are mined from non-held-out
     records.
   R first, because it turns existing coverage into multi-arm machines on day one. G is what can reach record shapes
   on puzzles where every existing machine is badly structured.

9. **Area was called "invisible to balancing".** It is not. The motion library's sweep masks are exactly the cells
   the simulator marks as area, since they come from the same sampling code. Area of a topology is the union of part
   cells and sweep cells, known before scheduling. *Fix:* use it in the Sum estimate.

10. **Expectations.** No automated system has reached record Sums in any Zachtronics game. Campaign cycle records sit
    at proven bounds after years of hand design.
    - An honest target is 2–4 × the record Sum on puzzles `modulo@1` handles, against 11–15 × now (*estimate*).
    - Polymers, wheels, and puzzles needing many glyph kinds stay with Pipeline and Evolution at first.

## The design

```
puzzle ─► M0 bounds ─► M1 transfers ─► M2 topologies ─► M3 exact schedule ─► M4 finish ─► Base::record
            ▲             (from a seed machine,        (ranked by estimated    (DFS over bit masks,   (simulator from
            │              or from the recipe)          Sum, pruned by M0)      P from the bound up)   empty board, polish,
            └──────────────── every new best machine becomes a new seed for M1 (fixpoint loop) ──────── seed to Evolution)
```

### M0 Bounds (microseconds, pure arithmetic)

- **Rate.**
  - P ≥ 2 · grabs per period per input, divided by that input's copies.
  - P ≥ busy ticks of the busiest arm: its transfers' shortest words plus the shortest cyclic return through them,
    which is exact by DP over at most 6 transfers.
  - P ≥ uses per period of each glyph cell times its hold ticks.
- **Recurrence.** A hand-off cell holds one atom at a time, so the drop-to-grab interval plus the next arrival must fit
  in P.
- **Latency.** L ≥ the longest dataflow chain of shortest words from the first grab to the first output.
- **Sum estimate.** Cost (exact) + area (union of sweeps, exact for the topology) + L_lb + (6/m − 1)·P_lb.
  - It is a lower bound for that topology, so branch and bound against the best Sum so far is sound.

### M1 Transfers

A transfer is: molecule shape S (relative to the gripper), pose before (cells and turn), pose after, and which glyph
events must happen while it rests at the far end. Precedence edges come from dataflow. The atom dropped at cell c is
the one grabbed there next.

- **From a seed machine (R):** run it once in the simulator with events on, and cut every grab…drop interval of every
  gripper into a transfer. Multi-gripper arms give one transfer per gripper. A transfer whose held molecule changes on
  the way (a bond formed at a bonder mid-carry) is split at the event.
- **From the recipe (G):** Pipeline's `analysis`, `reactions` and `embed` already decide which atom goes to which glyph
  and where it ends up in the product. Their plan becomes transfers between station cells instead of track rides.

### M2 Topologies

A topology is a set of arm seats (type, base, length, track or none, gripper used per transfer) plus an assignment of
each transfer to one arm, or to a relay of two arms through a new hand-off cell.

- **Candidate seats** are the hexes from which both ends of a transfer are reachable at length 1–3. Glyph cells,
  inputs and outputs stay where the seed or the station template put them. Moves that slide a station one hex closer
  to an arm are part of the search.
- **Search:** beam search over adding arms and reassigning transfers, scored by the M0 Sum estimate. Duplicates are
  removed by a canonical hash of the topology under rotation and translation (mirrors change molecule chirality and
  are not used). Branch and bound: a topology whose estimate is no better than the best machine is dropped before M3.
- **Arm-count trade:** item 1 above. An arm is added only where it can lower the busiest arm's load by more than its
  cost / 5.

### M3 Exact schedule

**Motion library**, per (arm type, length, gripper, held shape, start pose, end pose):
- A small set of instruction words found by BFS over the arm's own kinematics in its local frame, with no scene. Each
  word carries, per half-tick, a mask of the cells its atoms and moving base touch.
- Rest positions come at the end of each half-tick, for the glyph and grab checks.
- Words are computed in the arm's frame once, then rotated or translated by table lookup (6 rotations). They are
  cached across puzzles in a global map, because shapes and arms repeat.
- **Fidelity:** the masks come from the simulator's own sampling in `motion_phase` (same increments, same radii),
  recorded by a hook, so the model and the simulator agree by construction.
- **Moving against moving atoms:** two moving atoms at the same half-tick conflict if their touched cells intersect.
  That is conservative: it never accepts a collision, and it may give up a tick now and then.

**Variables.** Per arm: a cyclic order of its transfers, one library word per transfer and per return, and the blank
ticks between them. Per arm: a phase. The arm's tape is one row of length P.

**Constraints**, all as AND tests on `[u64; N]` ring masks (N = 2 lanes covers P ≤ 64 at half-tick resolution; the
type is const-generic, so P ≤ 128 also works):
- **Cell occupancy:** at most one atom or base per cell per half-tick. Static parts, resting atoms and the input
  obstacles from item 6 count too.
- **Hand-off:** drop before grab on the shared cell, the resting interval occupies the cell, and it fits before the
  next delivery.
- **Glyph cells:** only the intended rest at the intended tick; bonder pairs are checked as pairs.
- **Grab cleanliness:** the other grippers' cells are empty at grab ticks (item 4).
- **Holds:** two arms holding one molecule move identically or not at all, which follows the simulator's rule.
- **Loop closure:** rotation modulo 6/g, piston length and track position return to the start.

**Search.**
- Arms are ordered upstream first along the dataflow, so precedence narrows each downstream window before it is
  searched. Within an arm the order is phase, then the transfer order (at most 6! and usually 1–3 transfers), then
  words, then blanks.
- Propagation: an occupancy conflict with the partial assignment cuts a branch at once.
- Nogoods (failed partial assignments) are hashed and remembered within one topology solve.
- P ascends from P_lb. Feasibility is not monotone in P (respawns and waiting arms), so the walk is linear, not binary
  search.
- The search state is an explicit stack, so it pauses at the end of an `iterate(ms)` slice and resumes.

**Output.** The tapes, each arm's `start`, and L and P from the schedule.

### M4 Finish

1. Build the `Solution` and evaluate it with the stored options from the empty board (`evaluate`). This gives the true
   Sum, start-up included.
2. On a start-up failure, add one lead tick to the arm in the error and retry, at most a few times. Then hand the
   counterexample back to M3 as a nogood.
3. Polish with the existing `Polisher`, plus Evolution's `tighten` for drift.
4. `Base::record`. Every new best goes back to M1 as a seed (the fixpoint loop) and is offered to Evolution through
   `seed()`.
5. New machine kinds need omsim confirmation (project rule). `modulo@1` uses only parts the simulator already matches
   omsim on, so the existing publish path (`oml.budget publish`) applies unchanged.

## Compute and performance

All *estimates* until the runner runs in the race.

| Step | Cost per call | Calls | Where |
|---|---|---|---|
| M0 bound and Sum estimate | ~1 µs | 10^5–10^6 per puzzle | any thread |
| Motion word (BFS in arm frame + sweep recording) | ~10–100 µs, cached forever | a few hundred per puzzle, fewer over time | any thread |
| M3 schedule of one topology | ~0.1–10 ms | 10^2–10^4 per puzzle | one thread per topology |
| Simulator check from empty board (6 outputs) | ~1–5 ms | one per scheduled topology | same thread |

- **Parallelism** is across topologies and puzzles, never inside one search. That matches the race's thread pool
  (`iterate(ms)` slices), and nothing needs a lock except the global motion cache (sharded, read-mostly).
- **Memory:** a topology is under 1 KB, the motion cache a few MB.
- **Hot-path rules:**
  - No allocation in the DFS: preallocated stacks, masks on the stack, `FxHash`.
  - Rotate masks with a two-word funnel shift.
  - Only the arms a transfer touches are re-checked when it changes.
- **GPU:** none in the core. The two 4090s have one honest job here: a small learned ranker for M2 (below), trained
  on the runner's own logs and used only once it beats the M0 order on held-out puzzles. The research found no case
  where porting this kind of branchy simulation or search to a GPU beats 24 optimised cores.

## Machine learning on the same machinery (parity rule)

- **The classical side gets:** the bounds, the motion library and the exact scheduler. The classical side does not
  learn anything.
- **The ML side gets the same three through `om-py`.**
  1. **A topology ranker.** A small network on CPU or GPU predicts, from a topology's features (per-arm loads, bound,
     hand-offs, cost, area), the Sum the exact scheduler will reach. It reorders M2's beam. Every M3 call gives an
     exact label, so there is no long-horizon credit assignment.
  2. **The scheduler as the network's action.** Like P3's macro moves, but one decision is "add this arm seat" or
     "give this transfer to that arm", and the solver does the rest. Episodes are tens of decisions, not thousands of
     instructions.

  Both run only on logs `modulo@1` produces anyway, so they cost nothing until switched on.

## What gets built, in one go

| Part | File | Size *estimate* |
|---|---|---|
| Runner, registry entry `modulo@1`, slice loop, seeds | `solvers/modulo/mod.rs` | 300 lines |
| M0 bounds and Sum estimate | `solvers/modulo/bound.rs` | 250 |
| Motion library, sweep hook in `motion_phase` (no change when off) | `solvers/modulo/motion.rs`, `sim.rs` | 450 |
| M1 transfer extraction (seed machines, multi-gripper) and recipe plans | `solvers/modulo/transfer.rs` | 400 |
| M2 topology search (R and G) | `solvers/modulo/topology.rs` | 600 |
| M3 ring-mask DFS scheduler | `solvers/modulo/schedule.rs` | 600 |
| M4 finish | `solvers/modulo/finish.rs` | 200 |
| `om-py` exposure for the ML side | `om-py/src/lib.rs` | 100 |

The runner checks its own work every time: every machine it reports has passed the simulator from an empty board,
exactly as every other runner's does. No benchmark or test campaign is part of this plan. The runner appears in the
Race tab next to Planner, Evolution, Width and Pipeline, and the race shows how it does.

## Risks that remain

1. **Record tricks beyond one-transfer-one-arm:** wands, a molecule held by two arms through a debond, track loops with
   "period 4 that is really 20". Mitigation: holds are in the model, and m products per period covers repeating
   loops. Wands come later.
2. **Topologies from seeds inherit the seed's station placement.** Pipeline's layouts are long and sparse. Station
   sliding helps, but G is what fixes it.
3. **The conservative moving-against-moving rule** may cost a tick against a hand-tuned record where atoms pass within
   a hair of each other.
4. **Coverage:** about 10 % of best-Sum records never settle into a loop, and wheel parts are not simulated. Those
   puzzles stay with the other runners.
