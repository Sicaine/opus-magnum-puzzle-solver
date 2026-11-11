# `foundry@1`: the final runner

One solver that does everything this project has learned, with no feature handed off to another runner. It is
designed against the simulator (`om-core/src/sim.rs`) and omsim's source (`data/omsim`), with the research from
`reports/New Opus Magnum solver approach.md` and `reports/Opus Magnum optimization strategy.md`. Nothing is built.
Numbers marked *estimate* are not measured.

The build follows `FOUNDRY_CHECKLIST.md`. It lists every item from the simulator, omsim, both file formats, the code
foundry plugs into, the lessons and `OPTIMIZATIONS.md`, each with the part of this plan that covers it.

## Construction rework (10 Nov), measured

Where construction machines spend their cycles, measured per purpose of each carry (`Pipeline::spent`, shown in the
runner's progress): 60–80 % was travel. Buffers lay at the far end of the track, every atom rode the whole track
twice, and one arm did everything in turn, so the retimer had nothing to overlap. Cycles = atoms × carries per atom ×
cycles per carry, and all three factors were poor (about 6 carries per atom at 12–50 cycles each).

Changes, all options on `Pipeline` that only Foundry switches on (`pipeline@*` are unchanged):

| Option | What it does |
|---|---|
| `near` | Every station and the buffers go below the track, under the assembly area (products grow above it). An atom is then a few hexes from the bonders. The disposal sits after the reagents, where waste turns up. Every fifth attempt keeps the old layout, which a few polymers need |
| lazy parking | Single atoms stay where the unbonder left them until the cells are needed |
| kept waste | On half the attempts waste stays in the buffers and all six rounds are written out, instead of hauling it to the disposal to close a loop |
| `supply` | On half the attempts a second piston on a track below the stations takes reagents apart and runs conversions; the first keeps to the product. It pays only after retiming, so built machines are retimed before they compete (`Pipeline::retime`) |
| Scheduling | Foundry now holds its time shares in wall time. A construction attempt takes seconds and overran its 50 ms slice, so construction had up to 29 of 30 s. Construction gets 5 % where its machines are far behind (small puzzles) and 15–60 % by gain otherwise |

**Measured** on the 131 leaderboard puzzles whose best machine came from construction:
- Construction alone, 10 s: 28 % lower Sum than `pipeline@2` (geometric mean over 124), better on 118, worse on 5.
- Foundry, 20 s: 41 % lower than `pipeline@2`, and better than the stored best of all runners after hours of race on
  88 of 126. Median against the record: 11.9 × → 9.1 ×.
- Five long polymers do not build within 20 s (Sailcloth Thread, Celestial Thread, Virulent Vector, Lubricating
  Filament, Voltaic Coil).
- First 20 leaderboard puzzles, 30 s: geometric-mean Sum 311–316 on the 16 every runner solves (`evolution@6` 314.8,
  Foundry before 323.6), all 20 solved.

**Supply arms (11 Nov).** Three variants, tried in turn once a puzzle has a machine (`supply` in `lay_out`):

| Variant | Arms | Division of work |
|---|---|---|
| 1, low | A piston on a track at row -5 | Takes apart and converts; hands atoms to the first piston on row -2 |
| 2, feeder | A piston on a track at row -1, stations one row lower | Reaches the bonders' lower cells itself: it does all single-atom work, the first piston only moves the product |
| 3, both | Feeder plus a low piston at row -6, buffers on rows -3 and -4 | Low arm takes apart, parks and converts; feeder lifts atoms to the bonders; first piston moves the product |

The product always goes to the assembly arm first, everything else to the supply arms first (`Plant::order`,
reversed for the phases "product to bonder" and "output"). Without that rule the feeder, which reaches everything,
did 94 % of the instructions and nothing overlapped.

Measured on the six sample puzzles, construction alone at 20 s (Sum): variant 3 is the best on five of them, for
example Elemental Jewel Setting 7,640 (no supply arm) → 5,683, Nightmare Fuel 14,970 → 12,875, Film Crystal
5,479 → 4,002. Arms overlap by a factor of about 1.7, not the 3 that three stages could give: the retimer keeps the
order of use of every hex, which ties stages together more than physics requires.

Foundry at 20 s on the 131 construction-only puzzles, after this step: 127 solved; 46 % lower Sum than `pipeline@2`
(geometric mean); better than the stored best of hours of race on 95 of 127; median 8.2 × the record (stored best
11.9 ×). Until a puzzle has a machine, attempts alternate between the old layout and the plain new one, with no
supply arms, so coverage comes first.

## Built (9 Nov), measured

`foundry@1` is registered, in the race's default lineup and the web UI, and runs in budget runs and `om-py`
(`Library.retime`). The parts in the code:

| Part | What is in the code | Where |
|---|---|---|
| R | **Finite-horizon recipe** (`chem::analyze_puzzle_with(p, true)`, `analyze_finite`, `pipeline::analysis_finite`): waste may pile on the board, conversions per run up to 48, the metal search 40 deep and 300,000 states, a product bond whose glyph is forbidden is not fatal. Used only where the usual analysis fails. Supports all 224 leaderboard puzzles (the usual analysis: 216) | `chem.rs`, `lib.rs`, `pipeline.rs` |
| S | `pipeline@2` with Foundry's analysis (`Pipeline::with_analysis`); Pipeline already builds runs that never loop and keeps waste in buffers | `foundry/mod.rs` |
| X | **Exact retimer.** The machine runs once from the empty board to its last product with `State::trace`. Every hex, glyph, input and output is a resource whose uses keep their order (same-cycle uses stay together, so meets and direct hand-offs stay exact; one tick apart otherwise). Each arm keeps its order and closes its loop. The shortest period comes from a binary search over positive-cycle checks (SPFA longest paths), the earliest starts give the tapes, and one instruction that changes nothing holds the period open. Recording the whole run makes start-up, growing polymer chains and waste piles part of the graph (F) | `foundry/retime.rs` |
| Motion recording | `State::trace`: hexes within one hex spacing of every moving atom and base at 33 samples per motion, so a collision in any later combination shares a hex; rest cells and grip cells for glyphs, inputs and outputs. `None` elsewhere, so no other runner's results change | `sim.rs` |
| G | **Offload:** a carry of the busiest one-gripper arm goes to a new arm1 on a seat that the run never uses and that reaches both ends. Grab, turn (both ways round are tried), pivot so the molecule lands turned as before, drop, turn back; the old arm walks empty between the same poses. Every candidate the simulator accepts is retimed; the best goes to Evolution as a stepping stone | `foundry/topology.rs` |
| L | One `Evo3` v6 with Foundry's analysis and the `retime` hook: every split, regrip, keep-hold, copy and seed candidate is also offered retimed (`None` for `evolution@*`) | `evo3.rs` |
| A, P | Every new best and every foreign or restored machine is retimed (queue, larger caps); improvements go back to Evolution. Evolution's own seeds get 4 s alone. Construction 15 % (40 % while it gains clearly faster), topology 10 % to 30 % when the best machine is new to it | `foundry/mod.rs` |
| V | Permission gate (omsim's part and instruction bits) before anything is recorded; stored evaluation | `retime::permitted` |
| Export, race, UI | Shared tracks written once; Foundry in the default lineup, the support check, name, description and colour | `files.rs`, `pool.rs`, `web/` |

**Measured:**
- Retimer, on the 192 stored best machines (`examples/retimecheck.rs`): 86 periods shortened and accepted, their Sum 14.4 % lower in total; 2 rejected, 3 too large, 101 already as short as their order allows. Up to 4.6 s for the largest machine, mostly well under 100 ms.
- Coverage (`examples/coverage.rs`): the finite analysis supports 224 of 224. In 20 s Foundry built machines for 6 of the 8 puzzles no runner could take before (Bulk Transmutation, Pattern Metal, Via Media, Quiet Hours, Inductive Foil, Guipure Lace).
- 30 s, first 20 leaderboard puzzles (before G): solves 20 (`evolution@6` 16, `pipeline@3` 20); geometric-mean Sum on the 16 all solve 323.6 (`evolution@6` 314.8, `pipeline@3` 354.5). G then improved Seal Solvent three times in 15 s (480 → 451).

**Known limits:**
- **Snow Amputation and Bicrystal Transceiver** have a forbidden bonder or triplex bonder. Their products must be cut out of a reagent, and Pipeline always takes reagents apart and bonds them again, so its layout fails. Cut-only construction is not built.
- **One construction attempt cannot be paused** and takes up to about 110 s on the largest finite recipes (Guipure Lace). The race books that time to Foundry's own thread.
- **Not built, by decision:**
  - The ranker: G tries at most 48 candidates per machine, all of them.
  - The steady-state cut-off: speed only, and a risk to exact cycles.
  - Station mining and Grow from scratch: construction covers every puzzle the recipe allows.
  - Offloading to an existing arm.
- **The retimer keeps every arm's instruction order.** New structure comes from G's offloads and Evolution's operators.

## Scope

Every puzzle the project scores by Sum (cost + cycles + area):

- **All 224 leaderboard puzzles:** 183 normal and 41 polymer (35 height, 5 width, 1 skew). That includes the 7 that
  `analysis` marks unsupported today: 5 "no way to balance the elements", 1 with the bonder forbidden, and 1 with the
  triplex bonder forbidden.
- **The generated and rich puzzle sets**, held-out ones included.

Production puzzles are not in the Sum set: they have no area and are scored differently, and the leaderboard file
holds none. They are the only thing outside scope. Adding them would mean simulating conduits and chambers first.

## What everything we tried taught, and where it goes

| Tried | What it taught | In `foundry@1` |
|---|---|---|
| Planner (A\* over one-arm cyclic programs) | Exact search wins on tiny puzzles, dies on long programs | Seed engine for small puzzles; its cyclic-program idea is the scheduler's loop closure |
| Width (BFWS over landmarks) | Coverage on odd chemistry where no plan is known; plans are long and one arm at a time | Seed engine where construction fails; its landmarks feed the bounds |
| NRPA | Learns a decision policy per puzzle; needs a warm start | The topology search's move policy adapts per puzzle the NRPA way |
| Evolution v3–v6 (MAP-Elites, split, regrip, tighten, reroute, keep-hold, copy, neutral) | Stepping stones matter; structural moves beat point mutations; gains flatten | The local improvement layer and the archive, all eight operators |
| Pipeline v1–v3 (construction, relay, polymers) | Coverage comes from construction: 192 of 224 with a machine; machines 11–15 × record, 77 % of cycles spent moving single atoms | The main seed engine (all chemistry, polymers), and the source of transfer plans |
| Hybrid, Polisher, `rl::minimise` | Polishing gives little alone (0.3 %) but is cheap | Last step on every new best |
| Budget runs (`oml.budget`) | More time is the cheapest gain (60 s closed 29 % of the gap); machines must cross runners and survive runs | Internal portfolio with successive halving; a persistent store of best machines |
| AlphaZero network | Thousands of instruction decisions with an end-only reward do not learn on two GPUs | No instruction-level learning. Learning only where labels are exact and decisions few (topology ranking) |
| Research 2026-11 | Records are period-first; exact cyclic scheduling is mature; no GPU win for branchy simulation | The new core: topology + exact scheduler |
| `OPTIMIZATIONS.md` items 1–37 | The list of known moves, most still open | Every open item is a topology move, a scheduler feature or a finish step (table at the end) |

## Every puzzle feature, and the part that handles it

| Feature | Handled by | What is new |
|---|---|---|
| Arms: arm1, arm2, arm3, arm6, piston; tracks, looped tracks | Motion library, topology seats | Multi-gripper grab rule and loop closure modulo 6/g in the scheduler |
| Van Berlo's and Ravari's wheels | Wheels are arms holding six fixed atoms; their atoms are catalysts at duplication (cell 0) and proliferation (cell 0), as `apply_glyphs` reads them | The scheduler presents the needed element by rotation (`spin` in Pipeline's `reactions`) |
| Every glyph: bonder, multi-bonder, triplex, unbonder, calcification, duplication, projection, purification, animismus, disposal, unification, dispersion, rejection, division, proliferation, equilibrium (no-op) | Recipe solver (which reactions), transfers (glyph events at rests), scheduler (glyph cells as resources, produced atoms as timed obstacles) | Conversion outputs (purification, animismus, dispersion, unification, division, proliferation, rejection) occupy their output cells from the tick they appear |
| Quicksilver chemistry, metals | Recipe solver (exact, item R below) | Replaces the bounded `metal_search` with an exact search |
| Bonds no glyph may make (bonder or triplex forbidden) | Recipe solver: product bonds must come from reagents, extra bonds are cut at an unbonder; Pipeline's `embed` finds where reagents fit | Exact embedding search as part of the recipe |
| Element balance impossible per loop (5 puzzles) | Finite-horizon recipe: only 6 × output_scale products are needed, so waste may pile on the board instead of looping out | New: the steady-state recipe is no longer required |
| Disjoint reagents (parts held by invisible links) | Held molecule = bond-and-link component, as `component` and omsim's disjoint-bond table do | Transfers never unbond inside a linked molecule before it is used, since an unbond breaks its links |
| Disjoint products | omsim consumes an output only as one molecule (`consume_single_output`), so its parts must stay linked: they come from one disjoint reagent kept whole | Recipe forces that reagent to be embedded whole |
| Polymer outputs (height, width, skew) | A persistent chain: each iteration bonds one repeat unit to the previous iteration's chain end, then pushes the chain one unit; `Polymer::matches` counts | The scheduler supports molecules carried across iterations (recurrence of distance 1) |
| Several products, output_scale | Recipe counts per product; m products per period; target 6 × scale per product | Mixed-product periods |
| Forbidden parts (no track, no piston, arm subsets) | `Analysis.allowed_*` filter the motion library and seats | Hub-only topologies cover no-track puzzles, which Pipeline cannot |
| Halt instruction, non-looping machines | Finite-horizon refinement (stage F below) | Machines that stop after the last product are allowed and often cheaper |
| Overlap category | Excluded: not legal for Sum | None |

## Architecture

```
            ┌──────────────── R: exact recipe (steady and finite) ────────────────┐
puzzle ───► │ B: bounds (period, latency, Sum)                                    │
            └─────────────┬───────────────────────────────────────────────────────┘
                          ▼
   S: seed engines ──► T: transfers ──► G: topology search ──► X: exact schedule ──► F: finite horizon
   (Pipeline, Width,     (traced from     (redistribute, grow,   (ring masks, DFS,      (unroll 6 iterations,
    Planner, Grow,        seeds, or from   all moves; ranked by   P from the bound up)   cut returns, pile waste,
    records)              the recipe)      estimated Sum)                                halt, pre-grab)
                          ▲                                                                   │
                          │                                                                   ▼
                          └─────────── A: archive (MAP-Elites) ◄── L: local improvement ◄── V: simulator check
                                       every new elite is traced    (Evolution's 8 ops,     from the empty board
                                       again (fixpoint)             Polisher, peephole)
```

A **portfolio controller** (part P) shares the CPU between the stages by measured Sum gained per CPU second, per
puzzle.

### The simulator rules the model encodes

Read from `sim.rs` (`step`, `grab_phase`, `post_half`, `apply_glyphs`, `consume_outputs`, `motion_phase`). The model
must follow them exactly, and the simulator remains the judge.

| Rule | Exact behaviour |
|---|---|
| One cycle | Half 1: every arm's grab or drop. Then mark area, spawn inputs, glyphs (half 1), outputs. Half 2: every motion, with continuous collision checks. Then mark area, spawn inputs, glyphs (half 2), outputs |
| One instruction per arm per cycle | A grab, a drop or one motion. A carry of k motions takes k + 2 cycles from grab to drop |
| Inputs | Respawn at the end of any half in which all their cells are empty, so an input cell is always occupied at half boundaries. Copies of one reagent are allowed and cost nothing |
| Outputs | Consumed at the end of a half when the whole molecule (bonds and links) matches exactly and no atom of it is held. A drop at the output in half 1 is consumed in the same cycle |
| Bonders, multi-bonder, triplex, unbonder | Fire after both halves on whatever sits on their cells, held or not; wheel atoms excluded |
| Calcification, duplication, rejection, projection | After both halves. Duplication cell 0 and rejection's metal may be held; duplication cell 0 may be a wheel atom. Projection needs its quicksilver free (unheld, unbonded, unlinked). Rejection inserts its quicksilver at once, if the cell is free |
| Purification, animismus, dispersion, unification, division, proliferation | Half 1 only, inputs free. Products are announced at once (an obstacle during that cycle's motion) and appear at the end of half 2. Proliferation cell 0 may be a wheel atom |
| Disposal | Removes a free atom after either half |
| Wheels | Grip permanently, never grab or drop, rotate like arms. Their atoms collide like any atom |
| Two grippers on one molecule | It must move identically under both, or not at all. A still arm holding a moving atom fails |
| Period | The longest non-halting tape. Shorter tapes idle to it; `start` delays only the first loop; halting tapes play once |
| Permissions (omsim `decode.c`, not checked by our simulator) | Parts: arm1 bit 0; arm2, arm3, arm6 and the equilibrium glyph bit 1; piston 2; track 3; bonder 8, multi-bonder 10, triplex 11, unbonder 9, glyphs 12–21, Van Berlo 28, Ravari 29. Instructions: rotate and drop 22, grab 23, reset 24, repeat and explicit no-op 25, pivot 26, extend 2, track move 3. Among the 224: pivot forbidden in 1, multi-gripper arms in 1, piston in 2, track in 2 |

### R: exact recipe

- **Problem:** an integer program over the reaction network the puzzle allows. Variables: reagents of each kind
  taken, reactions of each kind fired (with wheel spins), products made, waste atoms left.
- **Two modes:**
  - *steady*: balanced per period, waste to disposal or none;
  - *finite*: exactly 6 × output_scale products in total, waste stays on the board.
- **Bonds:** a product bond either comes from a reagent (an `embed` placement) or is made at a glyph the puzzle
  allows. A reagent bond either goes into a product or is cut at an unbonder.
- **Method:** branch and bound in Rust over small integers, ordered by the cost of the glyphs needed, with the
  current `balance` result as the first incumbent. It is exact: no `searches` budget.
- **Output:** a ranked list of recipes, not one, because the cheapest recipe is not always the fastest machine.
- **One recipe loop is one iteration** of the schedule. A loop may make several products, of several kinds, from
  reagent counts that are not multiples of one product: m per product comes from here.
- Each recipe is also converted to the existing `Recipe` struct for the embedded `Evo3`, whose `rate_floor` reads it.

### B: bounds (microseconds, used everywhere)

- **Period:**
  - 2 ticks per grab per input copy;
  - the busiest arm's shortest transfer words plus its shortest cyclic return (exact DP over at most 6 transfers);
  - glyph-cell occupancy per period;
  - hand-off recurrences.
- **Latency:** the longest dataflow chain of shortest words, from the first grab to the first output.
- **Sum lower bound for a topology:** cost (exact) + area (union of part cells and motion sweeps, exact) + L_lb +
  (T/m − 1)·P_lb, where T = 6 × output_scale is the target count and m the products per period.
  - Branch and bound against the best Sum is sound with it.
  - Price of an arm against period: one tick is worth T/m − 1 Sum. At T = 6, m = 1 that is 5, so an arm1 (20) pays at
    4 ticks saved, an arm2/3/6 or wheel (30) at 6, a piston (40) at 8. Puzzles with output_scale above 1 make ticks
    dearer and extra arms cheaper.

### S: seed engines (coverage)

Two embedded engines, chosen so that no work is done twice:
- **`pipeline@2`** (construction: all chemistry, polymers, relays), not `@3`. `@3` is `@2` with its own Evolution
  inside, and foundry has one Evolution already.
- **One `Evo3` v6**, the same instance L uses. It already runs `planner@3` and `width@2` as its own seed engines: all
  of its time until it has a machine, 25 % after. So Planner and Width are not embedded a second time. `planner@4` is
  left out: it solved none of the 79 hard puzzles at 60 s.
- **Analysis.** `Evo3` does nothing on a puzzle its analysis marks unsupported: `iterate` skips the slice, and the
  generic analysis marks all 41 polymers unsupported. Foundry gives its `Base` and the embedded `Evo3` its own
  analysis, the way `Squeezed` does (`evo.base_mut().an = …`). That analysis is supported for every puzzle in scope,
  with R's recipe. The embedded Planner and Width keep the generic one and simply idle on polymers.
- **Grow (new):** compact hub clusters around the recipe's glyphs, built from a station library of hub arm1, arm2
  shuttle, arm6 spinner, piston push and two arms per input. Seat priors favour plain arms over pistons (pistons are 37 % of sampled arms but 0.3 % of record arms).
  Placements are mined from non-held-out records. Held out means the trainer's rules, ported to Rust: a leaderboard
  puzzle whose id's character codes sum to a multiple of 5 (`is_holdout_lb`), and every 50th rich puzzle. Placements:
  relative positions of arm, glyph and input per recipe step, as counts by canonical shape.
- **Records (optional, flag):** the leaderboard's own record machine as a seed, for runs that aim at the leaderboard
  itself. Off for honest held-out tests.

Until a puzzle has its first machine, seeds get all of its time. After that, the controller decides.

### T: transfers

A transfer is: held molecule (its bond-and-link component, shape relative to the gripper), pose before, pose after,
and the glyph events at its rests (bond here, calcify there), at the far end or at any half-tick on the way, since
glyphs fire on every rest. Precedence follows dataflow: the atom dropped at a
cell is the one grabbed there next.

- **From a machine (any seed or elite):** run it with events on, and cut every grab…drop of every gripper of every
  arm into transfers. This generalises Evolution's `trace` to multi-gripper arms, wheels and pistons on tracks. A
  carry whose molecule changes on the way is split at the event.
- **From a recipe (T-plan, foundry's own):** a planner that turns R's recipe into transfers between station ports.
  It decides which reagent fragment fills which product slot (`embed`), which conversion chain each atom takes
  (`reactions`), and at which glyph each bond forms. It reuses those two functions but **not** Pipeline's layout code
  (`lay_out`, `Plant`), which needs a track and a piston and a recipe Pipeline itself found. That matters: the 32
  puzzles with no machine today have no seed, so Grow, R and T-plan must reach them alone. That covers the 5 balance
  puzzles, the 2 forbidden-bonder puzzles, the no-track and no-piston puzzles, and the polymers Pipeline misses.
- **Persistent molecules:** a polymer chain, a molecule held across iterations, or a buffer stock become recurrence
  edges with iteration distance 1.
- **Polymer chains grow.** A growing chain's sweep differs every iteration, so its masks are not periodic. The chain is
  modelled as a reserved *lane*: the cells the finished chain and its pushes will ever cover, kept free for the whole
  run. Each push is one translation word, as omsim's steady-state check also requires.

**Transfers are stored abstractly**, as station port to station port ("input 0, slot 2" → "bonder 1, cell 0, turned
by 2"), not as absolute hexes. Concrete hexes come from the topology's current station positions. That is what lets
G slide stations, duplicate glyphs and relay carries without tracing the machine again.

### G: topology search

A topology: arm seats (type, base, length, track or none), each transfer's arm and gripper (or a relay of two arms
through a new hand-off cell), and station positions.

**Moves** cover every open item of `OPTIMIZATIONS.md`:
- add an arm on the busiest arm's longest transfer (split; Evolution's `split` generalised);
- relay a long carry through a hand-off cell;
- two arms per input (#4); duplicate a bottleneck glyph and alternate its users (#3);
- merge two lightly used arms (#16); swap a one-gripper arm for a multi-gripper arm and drop its walk back (#1, #6,
  #7);
- piston → plain arm, trim track, drop an idle arm (#15, #17);
- slide a station one hex towards its arms (compaction, #18); move a glyph to where a molecule already rests (#13);
- copy a whole chain beside itself to halve the period (#8); an output spinner that only clears the assembly point
  (#9);
- remove a hand-off by merging adjacent transfers (#11);
- swap the recipe for the next one in R's list, or the assembly plan for the next one: another order of adding
  atoms, another embedding of a reagent, another glyph for the same bond;
- reposition or turn an input or the output, change an arm's length or type, turn a glyph;
- extend, shorten or bend a track, put a second arm on an existing track (shared tracks are legal in `compile`), loop
  a track.

With these, every part of a `Solution` (arms, tracks, glyphs, inputs, outputs, positions, rotations) can be reached
by some sequence of moves, which the completeness argument below needs.

**Search:**
- Beam search with NRPA-style adaptive move weights per puzzle, ranked by B's Sum bound, deduplicated by a canonical
  hash under rotation and translation (mirrors change chirality and are not used).
- A move is applied only if its bound beats the current best Sum. The rate floor (#5, #27) stops arm additions once P
  meets the input limit.
- **LNS:** destroy one region (an arm and its transfers, or a station and its neighbours) of an elite, then let G and
  X rebuild it.
- **Exact sub-step:** with seats fixed, assigning transfers to arms is a small min-max-load problem (a few dozen
  transfers, 2–6 arms). It is solved exactly by branch and bound on the B bound, so the beam searches seats and
  stations, not assignments.
- **X explains its failures to G** (logic-based Benders decomposition, with G as master and X as subproblem). An
  infeasible or slow schedule returns its binding constraint: the busiest arm, a colliding pair of words, a glyph
  cell used too often, an input rate. That becomes
  - a *cut*, kept sound: the lowest period proven for a closed subsystem (the same arms, transfers and station cells).
    Every topology containing that subsystem unchanged inherits it as a lower bound, because extra parts only add
    constraints. A cut never claims more than that;
  - a *targeted move*: split that arm, move that station, duplicate that glyph, add an input copy.

  The search follows the solver's evidence instead of guessing.

### X: exact schedule

**Motion library**, per (arm type, length, gripper, held shape, start pose, end pose):
- Instruction words found by iterative deepening over the arm's own kinematics in its local frame: the shortest first,
  longer ones when the shorter cannot be scheduled, with no fixed limit. Alternatives
  include the other turn direction, pivot before or after, and track first.
- Each word carries, per half-tick, masks of the cells its atoms and moving base touch, and its rest cells at the
  end of each half-tick.
- The masks are recorded by a hook in `motion_phase` that reuses the simulator's own sampling (radii, sample points).
  The hook costs nothing when off.
- **Sampling step.** The simulator's step for a cycle depends on the farthest moving atom from its rotation centre
  over *all* motions in that cycle: 0.125, then halved at distance 3. A word recorded alone could therefore be
  sampled coarser than in the full machine. Words are recorded at the finest step their topology allows (from the
  largest radius any arm and molecule there can have), so their masks are a superset. The exact pairwise check uses
  the cycle's actual step.
- **Area** is recorded the same way, as every `mark` call the word makes: gripper and base cells every half-tick
  (`mark_arm_area`), `swing_area` of long arms (empty swings too), and cells near moving atoms. Area is the union of
  these marks, so it does not depend on order and comes out exact.
- Words are computed once per arm frame, rotated or translated by table, and cached across puzzles in a sharded
  global map.
- **Permissions.** Words use only the instructions the puzzle allows (the Permissions row above): no pivot words where
  bit 26 is off, and so on. Seats use only allowed arms. Since our simulator does not check permissions, V checks every
  part and instruction against the puzzle's bits before `Base::record`. That catches omsim's "disabled in the puzzle
  file" rejection before it can happen.

**Variables:** per arm, the cyclic order of its transfers, one word per transfer and per return, the blanks between
them, and a phase. Wheels: one rotation word per needed spin.

**Constraints**, as AND tests on ring masks of 2P bits (one per half-tick). The width is a runtime length, so no
period is too long; P ≤ 64 takes a fast two-word path:

| Constraint | Rule |
|---|---|
| Cells | At most one atom or base per cell per half-tick. Static parts, resting atoms, inputs (occupied except while their atom is carried off, refilled at the end of that half-cycle) and conversion outputs (from the tick they appear) count |
| Moving against moving | Two moving atoms at the same half-tick conflict if their touched cells intersect. That is conservative: it never accepts a collision. When it rejects, the exact pairwise check (the simulator's own sample points, stored with the word) decides, so no valid near-miss is lost |
| Glyph cells | Only the intended rest at the intended tick. Bonder and triplex cells are checked as pairs, since a bonder bonds any two atoms, including two atoms *of the same molecule* that were not meant to be bonded |
| Meets | A reaction with several inputs needs them all present at once: a bond, projection's quicksilver and metal, purification's two metals, animismus' two salts, unification's four atoms, duplication's pair. Each such event is a meet constraint: every input's presence interval on its glyph cell includes the event's half-tick, with the free-or-held rule of that glyph. After a bond the two molecules are one, and later transfers hold the merged shape |
| Grabs | Every gripper of the arm grabs whatever is under it (`grab_phase`), so the other grippers' cells must be empty |
| Holds | Two arms holding one molecule move identically or not at all |
| Hand-offs | Two kinds. Put down: drop before grab on the shared cell, the resting interval occupies it, and it fits before the next delivery. Direct, in the air: the receiving gripper grabs in the same tick the giver releases. `grab_phase` applies both before anything moves, in either arm order, so it costs no tick. Records use it constantly |
| Loop closure | Rotation modulo 6/g, piston length and track position return to start |

**Search:**
- DFS with arms ordered upstream first along dataflow, so each downstream window is narrow. Within an arm: phase,
  transfer order, words, then blanks.
- An occupancy conflict cuts a branch immediately, and failed partial assignments are hashed as nogoods.
- P walks up from the bound (feasibility is not monotone, so no binary search). The scheduler minimises cycles
  L + (6/m − 1)·P and stops walking when 5·(P − P_best) exceeds the latency still to gain.
- An explicit stack, so a solve pauses at the end of a slice and resumes.

### F: finite horizon

Sum counts cycles to the last product, so the machine need not keep looping. X has a second mode for this: **linear
masks over a finite horizon H** (the whole run) instead of ring masks over P. Every iteration may then differ, which
makes halting and non-periodic machines expressible too. The modulo schedule, unrolled into the six iterations, is
its starting point and its first incumbent, and the finite mode then searches these cuts exactly:

- **Prologue:** an arm's `start` is the first tick of its stage-0 work. Motions of earlier stages find no atoms and do
  nothing, as in the simulator.
- **Epilogue:** drop returns, waste trips and buffer refills after their last use. Arms with nothing left halt
  (`B`).
- **Waste:** in finite-recipe mode, waste stays where it is released, if the cell stays clear of later motion.
- **Pre-grab and "last reagent never rests"** (#10, #14): shift the first iteration's grabs earlier wherever the masks
  allow.

The result is checked against the plain modulo machine, and the lower true Sum wins.

### V: check from the empty board

- `evaluate` with stored options, as every runner does. A start-up failure adds one lead tick on the failing arm and
  retries a few times, then becomes a nogood for X.
- Faster than today: steady-state detection like omsim's `steady-state.c`. Snapshot at period boundaries; once the
  board repeats, the remaining cycles to the target are computed, not simulated.
  - The cut-off is off for polymer outputs, whose chains grow and never repeat.
  - It is used only inside foundry, to rank candidates. Every machine handed to `Base::record` goes through the
    unchanged `evaluate`, so no other runner's results change. That is the project's rule for speed-ups: outputs
    stay the same.

### L: local improvement

On each new elite:
- Evolution's eight operators: split, tighten, reroute, polish, regrip, copy, keep-hold, neutral. They are private
  methods of `Evo3` with their own state (archive, bandit, `seen`), so L embeds one `Evo3::new(p, seed, 6)` per puzzle
  and feeds it elites through its existing `seed()`, which v5+ already accepts. That needs no refactor of `evo3.rs`,
  the same way `pipeline@3` (`Squeezed`) already embeds Evolution.
- The `Polisher` (`evo.rs`, public).
- A cost peephole: drop idle arms, trim track, remove unused glyphs (`rl::minimise`).

Every improvement goes back to the archive.

### A: archive and fixpoint

- **MAP-Elites cells:** (arms, period / 4, cost bucket, recipe, lineage). Stepping stones survive while a machine with
  more arms is still worse on Sum.
- **Fixpoint:** every new elite is traced again by T, so a machine improved by L gets a new exact schedule and a new
  topology search around it.
- **Restored machines:** when the race restarts it hands a runner its saved best through `adopt()`. Foundry's
  `adopt()` puts that machine into the archive and into T, as `Evo3`'s `adopt` does, instead of only setting
  `Base.best`.

### P: portfolio controller

- **Within a puzzle:** a bandit over stages (S, G+X, F, L, LNS), rewarded by Sum gained per CPU second, with
  discounted counts as in Evolution v3.
- **Across puzzles:** in budget runs, successive halving (#20). More time goes to puzzles whose bound is far below
  their best Sum, and a puzzle stops when best Sum equals its bound.
- **Persistent store:** every best machine goes to `opus-lab-results.json` and `results/` (`tools/save_progress.py`),
  and every run starts from the best known machine of any runner (#21, #22).
- **No stage starves:** each keeps at least 5 % of a puzzle's time, so a stage that pays late (Grow, LNS) still runs.
- **Flat puzzles stop** (project rule: stop flat runs). In budget runs, a puzzle that gains nothing in its last
  20 % of evaluations gives its time to the others, unless its bound says a large gain is still possible.
- **Heartbeat:** progress reports evaluations, the stage running and the last gain, so a stuck stage is visible in
  the Race tab.
- **Deterministic where it is foundry's own:** its stages (R, B, T, G, X, F) count work in evaluations and DFS
  nodes, not wall time. The embedded Pipeline and `Evo3` keep their time-based slices, because changing them would
  change those runners' results too. Runs are therefore reproducible up to those two engines' timing (Width's deadlines
  made reruns differ by 10–20 %).

## Compute and performance

| Step | Cost per call *estimate* | Volume per puzzle |
|---|---|---|
| B bound | ~1 µs | 10^5–10^6 |
| Motion word with masks | 10–100 µs, cached for good | hundreds at first, then near zero |
| X schedule of one topology | 0.1–10 ms | 10^2–10^4 |
| V check (with steady-state cut-off) | 0.3–3 ms | one per schedule and per L move |
| R recipe | 1–100 ms once | 1 |

**Threads:**
- Parallel across puzzles and across topologies, never inside one DFS.
- One puzzle per worker in budget runs, `iterate(ms)` slices in the race.
- The only shared structure is the motion cache (sharded, read-mostly).

**Hot path:**
- No allocation in DFS or bounds: preallocated stacks, masks on the stack, `FxHash`.
- Masks rotate with a two-word funnel shift; when a transfer changes, only the arms it touches are re-checked.

**Avoid repeated work:**
- An evaluation cache keyed by a structural hash of the `Solution` (`FxHasher` over its fields, not its JSON:
  `Evo3`'s `seen` set serialises every machine to a string).
- Bounds before every simulation (#23).
- Steady-state cut-off in V.

**GPUs:** none in the core.
- The topology ranker (next section) is a few thousand parameters and runs faster on the CPU than a GPU round trip
  would take.
- The research found no case where moving this kind of branchy simulation or search to a GPU beats 24 optimised
  cores.
- The GPUs stay off, at €0.

## Learning, on the same machinery (parity rule)

- **The topology ranker:** a small model, trained online per run from every X call. Inputs are topology features
  (per-arm loads, bound, hand-offs, cost, area, recipe); the target is the exact cycles X reaches, or infeasible. It
  reorders G's beam once it ranks better than B's bound on recent calls. Labels are exact and decisions few: the
  opposite of what sank AlphaZero here.
- **The same parts exposed in `om-py`:** bounds, transfers, topology moves, scheduler. Any learner, the old trainer
  included, can use the scheduler as its action (P3's idea at the right level). That gives the ML side every feature
  the classical side has.

## Correctness, built in

- Every machine `foundry@1` reports has passed the simulator from an empty board, like every other runner's.
- **The simulator as oracle for the model.** Every schedule X calls feasible is simulated by V. Each disagreement is
  counted by reason (collision, glyph misfire, grab, start-up, hand-off) and shown in the runner's progress in the
  Race tab. A model bug therefore shows as a rising counter and wasted time, never as a wrong machine. That replaces
  a test campaign.
- Debug builds check the invariants: masks against a direct recomputation, loop closure, transfer precedence.
- New machine kinds (wheels in combination, halting machines, polymers from new topologies) still need omsim before
  they count as records, through the existing publish path (`oml.budget publish`). That is the project rule from the
  omsim rejections.

## What gets built, in one go

| Part | File | Lines *estimate* |
|---|---|---|
| Runner, registry entry, slice loop, controller P, store | `solvers/foundry/mod.rs` | 450 |
| R exact recipe (steady and finite, bonds from reagents) | `solvers/foundry/recipe.rs` | 500 |
| B bounds and Sum estimate | `solvers/foundry/bound.rs` | 300 |
| T transfers (multi-gripper, wheels, tracks, persistent molecules) | `solvers/foundry/transfer.rs` | 500 |
| Motion library and the `motion_phase` hook | `solvers/foundry/motion.rs`, `sim.rs` | 500 |
| G topology search, all moves, LNS, Grow and station mining | `solvers/foundry/topology.rs`, `stations.rs` | 1,100 |
| T-plan: transfers from R's recipe, independent of Pipeline's layout | `solvers/foundry/plan.rs` | 400 |
| X ring-mask scheduler | `solvers/foundry/schedule.rs` | 700 |
| F finite horizon | `solvers/foundry/finite.rs` | 350 |
| V steady-state cut-off | `sim.rs` | 150 |
| L and A (reusing `evo3.rs` operators, `Polisher`, `minimise`) | `solvers/foundry/improve.rs` | 300 |
| Topology ranker | `solvers/foundry/rank.rs` | 200 |
| `om-py` exposure | `om-py/src/lib.rs` | 150 |

About 5,900 lines of Rust with the refinements and T-plan. The runner appears in the Race tab next to Planner,
Evolution, Width and Pipeline.

**Small changes to existing files:** `reactions` and `embed` in `pipeline.rs` become `pub(crate)`. `RUNNERS` and
`make_solver` get the entry `("foundry@1", "Foundry: ...")`. The sampling hook in `motion_phase` is an `Option` that is
`None` for every other caller.
- **`write_solution` writes a shared track once.** Today it writes one `track` part per arm that has a track, so two
  arms on one track would export two overlapping tracks. No machine shares a track today, so nothing that exists
  changes.
- **No rule changes,** so the browser engine (`src/engine.js`) needs none. The project rule is that rule changes go
  into both simulators.

**Build order**, so every layer already pays when the one after it is weak:
1. B, T, motion library, X, F, V: *reschedule* every seed machine exactly on its own layout. That alone is a
   multi-arm tightening pass.
2. G with R, the Benders feedback and LNS: new topologies.
3. Grow and station mining: compact layouts from scratch.
4. L, A, P and the ranker: the loop around it all.

## Can it solve every puzzle?

**In principle, yes: it is complete in the limit.**
- **Representation.** Any machine is a set of grab…drop intervals, which are transfers, plus their timing. With the
  rules above, glyph events at every rest, exact near-miss checks, words of any length, masks of any width,
  multi-gripper arms, wheels, persistent molecules and halting, every legal Sum machine can be expressed as a
  topology and a schedule. Nothing in the model rules one out.
- **Search.** X is exact for a given topology, in both modes: periodic (ring masks over P) and finite (linear masks
  over the whole run, every iteration free). It finds a schedule if one exists, or proves none exists. G only enumerates countable choices (seats, assignments, stations, recipes). With beam restarts whose width
  grows, every bounded topology is reached eventually.
- **Chemistry.** R is exact, including waste piling and bonds from reagents.

**In practice: no promise.** Completeness in the limit says nothing about minutes. Every one of the 224 puzzles has a
known solution (its record), so a solution always exists, but the time to find one can be large. That is why the seed
engines come first. My expectation (*estimate*) for the 32 leaderboard puzzles with no machine today:
- Most should fall: the 5 balance puzzles (finite recipe), the 2 forbidden-bonder puzzles (bonds from reagents),
  no-track puzzles (hub layouts), and disjoint products.
- The 14 unsolved polymers are the least certain.

## Verified end to end (against the code, 8 Nov)

| Requirement | Evidence |
|---|---|
| Runs in the Race tab | The server lists `RUNNERS` (`om-server/src/main.rs:140`) and creates runners with `make_solver` (`pool.rs:169`); a new family shows up by itself (`family`, `default_lineup`) |
| Gets other runners' machines | The race calls `seed()` with every other runner's best on the same puzzle (`pool.rs:175`) |
| Runs in budget runs and from Python | `oml.budget` and `om-py`'s `solve(puzzle, runner, ms, seed, seeds)` go through `make_solver` |
| Results reach the store and git | `Base::record` → the server's results file → `tools/save_progress.py` → `results/` |
| omsim gate before anything counts | `oml.budget publish` checks every machine with omsim (`budget.py:70`) |
| Halting machines export | `files.rs` writes and reads `B` |
| Several copies of one input | `compile` places inputs without a uniqueness check; only outputs are unique |
| Shared tracks | `compile` accepts two arms on identical track hexes |
| Wheels as catalysts | `apply_glyphs` reads duplication cell 0 and proliferation cell 0 with `at`, which does not exclude wheel atoms |
| Disjoint products | omsim consumes one molecule per output, bonds and disjoint bonds included (`consume_single_output`) |
| Reuse without refactor | `Polisher`, `neighbourhood`, `minimise`, `analysis` are public; Evolution through an embedded `Evo3` and `seed()` |
| Learnings applied | The lessons table above, plus: stop flat runs (P), speed-ups keep outputs (V), omsim for new kinds (correctness), deterministic budgets (P), machines cross runners (S, P), structure before polish (the Evolution-on-Pipeline result) |

## Expected results, reasoned from today's machines

Measured on 8 Nov from `opus-lab-results.json` against the leaderboard records (`.cache/gap_rows.json`). The
projections that follow are reasoning, not measurement.

**Today:** 192 of 224 puzzles have a machine; the median Sum is 6.8 × the record. Two groups behave differently:

| Group | Puzzles | Sum vs record (median) | Cost | Cycles | Area | Our period | Our arms |
|---|---|---|---|---|---|---|---|
| Best machine from Evolution or Width | 72 | 2.0 × | 0.75 × | 3.8 × | 1.3 × | 74 | 1.5 |
| Best machine from Pipeline only | 120 | 13.8 × | 2.5 × | 33 × | 6.3 × | 1,414 | 3 |
| No machine | 32 | — | | | | | |

The search runners' share falls with product size: they hold 21 of 40 puzzles with 1–4 product atoms, but 14 of 75
with 9–14. Over all puzzles, 86 % of the gap is cycles, 9 % area, 5 % cost. In the records themselves cost is half
the Sum (median shares: cost 50 %, cycles 35 %, area 15 %), so arms cannot be bought freely.

**Group A (the 72):** cheaper than the records but with periods 3–4 times longer, because 1.5 arms do the work of
3–4.
- Moving to record-like shapes (3–4 arms, period near 20) is exactly what G and X do.
- Expected result: cycles 3.8 × → about 1.3 ×, and cost 0.75 × → about 1.1 × (the extra arms).
- Weighted by the record shares, that is about **1.2–1.5 ×** the record, against 2.0 × now.
- X proves the best period for each topology, so the remaining uncertainty is whether G finds the right seats.
  Several of these machines are small, so I expect it does.

**Group B (the 120):** Pipeline's machines are long single-track lines, about 1,400 ticks per loop.
- **Rescheduling and relaying on Pipeline's own layout (build steps 1–2):** cuts the period by roughly the number of
  arms on the line, but the carries stay long. Expected about **5–8 ×**, still a large gain over 13.8 ×.
- **With compact layouts (build step 3, Grow on the same transfer plan):** a product of 9–14 atoms needs about
  8–12 transfers per product, each 4–6 ticks with its return. That is about 60 ticks of work per product.
  - Over 3–4 arms that gives a period of 15–30, which is the records' range (median 21).
  - Cycles of about L + 5P ≈ 60 + 5 × 25 ≈ 185, against a record median of 119.
  - That works out to cycles about 1.5 ×, cost about 1.3 ×, area about 1.7 ×: about **1.5–2.5 ×** the record.

**The one number theory cannot give** is how often Grow finds a compact geometry for large products. A growing
molecule of 10–15 atoms has to be swung past stations without collisions, and records solve that by assembling in
place with several arms. G's Benders feedback attacks exactly this, but its hit rate is empirical. Scenarios, with my
probabilities as judgement:

| Scenario | Group B result | Median over all 224 | Chance |
|---|---|---|---|
| Grow works on most large products | ~2 × | ~1.6–2 × | 40 % |
| Grow works on about half | half ~2 ×, half ~6 × | ~2.5–3 × | 40 % |
| Grow rarely works | ~6 × | ~4–5 × | 20 % |

**Coverage:** of the 32 puzzles without a machine, I expect 20–30 to get one (the finite recipe, bonds from
reagents, hub layouts, disjoint products). The unsolved polymers are the uncertain part.

**Compute:**
- At about 60 s per puzzle per thread for a first full pass (*estimate*), all 224 puzzles take about 10 minutes on 24
  threads.
- A 300 s budget per puzzle is about 47 machine-minutes, under €0.50.
- The GPUs are not used.

**Records:** beating a record needs Group A machines at about 1.0 ×. Puzzles whose record sits above the bound X can
prove are the candidates. I expect a handful, not dozens, and only on small puzzles.

## Risks that remain

These are risks to how good it gets, not features it lacks.

1. **The topology search is a search, not a proof.** It may not find a record's shape. That is why seeds, Grow, LNS
   and the fixpoint all feed it.
2. **Record tricks finer than the model:** atoms passing within a hair of each other (the conservative rule costs a
   tick there), and wands. The tick is recovered by L's `tighten` on the final machine, because the simulator decides
   there, not the model.
3. **Simulator fidelity:** 6 of 20,923 replayed records still differ from omsim on cycles or cost. The omsim gate
   catches it.
4. **Honest expectation:** 2–4 × the record Sum where the core applies, against 11–15 × now (*estimate*). Records at
   proven bounds are not a promise.
