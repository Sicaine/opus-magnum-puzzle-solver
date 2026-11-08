# `foundry@1` checklist

The plan is `FOUNDRY.md`. This list is not from memory. Every item comes from a source of truth, and the source is
named in each section:

- the simulator (`sim.rs`) and omsim (`decode.c`, `sim.c`);
- the puzzle and solution formats (`chem.rs`, `sim.rs` structs);
- the code foundry plugs into;
- the project's lessons (memory, `HANDOVER.md`, `RESEARCH.md`);
- every numbered item of `OPTIMIZATIONS.md`.

"Plan" names the part of `FOUNDRY.md` that covers the item. The build ticks "Built". An item may be ticked only when
the code for it exists and the runner's built-in checks (the simulator on every machine, the disagreement counters,
the debug invariants) can see it working. When a new source of truth appears, its items are added here first.

**Status 9 Nov:** built and in use are the retimer (X for a fixed topology and order), the trace hook, the
embedded construction and Evolution with the retime hook, the fixpoint queue, the permission gate, `adopt`, `seed`,
the registry, `om-py` `retime`, and shared-track export. The "Built" boxes below are ticked for those. Everything
unticked is still open, see "Not built yet" in `FOUNDRY.md`.

## 1. Puzzle format (`Puzzle`, `Molecule` in `chem.rs`; omsim `parse.c`)

| Item | Plan | Built |
|---|---|---|
| Reagents: any atoms, bonds, triplex bonds, disjoint parts (links) | R, T (held molecule = bond-and-link component) | [ ] |
| Products: normal, with triplex bonds, disjoint (from one disjoint reagent) | R, feature table | [ ] |
| Products with `REPEAT` atoms: polymer height, width, skew | T (persistent chain, lane), X recurrence | [ ] |
| Several products, unequal counts per product | R, B (m per product), X | [ ] |
| `output_scale` > 1 (target 6 × scale) | B pricing T/m − 1 | [ ] |
| `parts_available`: every part bit (0–3, 8–21, 28, 29) | Permissions row; seats, glyph choice | [ ] |
| `parts_available`: every instruction bit (22–26, 2, 3) | Permissions row; motion words; V check | [x] |
| `production` puzzles | Out of scope (no Sum, not in the leaderboard set) | n/a |

## 2. Solution format (`Solution`, `ArmPart`, `GlyphPart`, `IoPart`, `Track` in `sim.rs`)

| Item | Plan | Built |
|---|---|---|
| `arms[]`: `type` (arm1, arm2, arm3, arm6, piston, baron, ravari) | Seats; wheels as arms | [ ] |
| `arms[].u, v, rot, len` (len 1–3; piston length varies 1–3) | Seats, motion words | [ ] |
| `arms[].start` (delays only the first loop) | F prologue | [ ] |
| `arms[].tape` with `a d q e w s g t f r O B` | X output, F (halt `B`) | [ ] |
| `arms[].track` (contiguous; looped when the ends touch; shared by arms with identical hexes) | G track moves, motion words | [ ] |
| `glyphs[]`: all 15 types plus equilibrium (`glyph-marker`, no-op, bit 1) | R, G, X glyph cells | [ ] |
| `inputs[]`: any number of copies of a reagent, any position and rotation | G (input copies, move or turn an input) | [ ] |
| `outputs[]`: exactly one per product, any position and rotation | G (move or turn an output) | [ ] |
| `spare_track` (costs and takes room; records only) | Cost in B; foundry never adds it | [ ] |
| Export: `files.rs` writes concrete instructions and `B`; no reset or repeat needed | V, store | [ ] |
| Export: a shared track written once, not once per arm (`write_solution` today writes one per arm) | Small changes | [x] |
| Export: polymer outputs as `out-rep`, others as `out-std` (already in `write_solution`) | V | [ ] |

## 3. Legality checks (`compile` in `sim.rs`; omsim `decode.c`)

| Item | Plan | Built |
|---|---|---|
| Parts may not overlap; an arm base sits only on its own track | G occupancy map of part cells | [ ] |
| Every product placed; each product placed once | G | [ ] |
| Track contiguous; arm on its track | G track moves | [ ] |
| Part or instruction disabled in the puzzle (omsim, not our simulator) | V permission check | [x] |
| Tape length (omsim: max − min index ≤ 99,999) | V; far above any machine | [ ] |
| Two instructions at the same tape index | Cannot happen: X writes one row per arm | [x] |

## 4. Simulator rules (`step`, `grab_phase`, `post_half`, `apply_glyphs`, `consume_outputs`, `motion_phase`, `spawn_inputs`, `mount_wheels`, `mark_arm_area`, `swing_area`)

| Item | Plan | Built |
|---|---|---|
| Cycle order: grab/drop, then area, spawn, glyphs, outputs; motion, then the same again | Rule table | [ ] |
| One instruction per arm per cycle; a carry of k motions is k + 2 cycles | Rule table, motion words | [ ] |
| `f` grabs with every gripper over an atom; `r` releases all | X grab constraint | [ ] |
| Direct hand-off: grab and release in one tick | X hand-offs | [ ] |
| Two grippers on one molecule move identically; a still holder of a moving atom fails | X holds | [ ] |
| Collisions: atom radius, base radius, produced atoms, moving bases; samples exclude the end point | Motion masks (superset at the finest step) + exact pairwise check | [ ] |
| Sampling step set by the farthest rotating atom of the whole cycle | Motion library, sampling-step note | [ ] |
| Overlap after motion fails | X cell constraint | [ ] |
| Inputs respawn when all their cells are empty, after either half | X inputs as permanent obstacles; B rate | [ ] |
| Outputs consumed when matching exactly with nothing held | Rule table; F (drop at output) | [ ] |
| Polymer output matching (`Polymer::matches`, count grows) | T lane, X recurrence | [ ] |
| Each glyph's half, held or free inputs, wheel atoms, produced atoms | Rule table; X glyph cells and produced-cell masks | [ ] |
| Reactions with several inputs need them present together (meets) | X meets | [ ] |
| A bonder bonds any two atoms on its cells, two of one molecule too | X glyph cells | [ ] |
| Wheels: permanent grip, no grab or drop, atoms collide | Rule table; motion words for wheels | [ ] |
| Unbonding breaks a molecule's links | T (never unbond a linked molecule before use) | [ ] |
| Area: parts, gripper and base cells every half, long-arm swings, moving atoms | Motion library (area by `mark`) | [ ] |
| Period: the longest non-halting tape; halting tapes play once | Rule table; X, F | [ ] |
| Cost: arms 20/30/40, wheels 30, track 5 per hex, glyphs per type, disposal 0 | B (exact cost) | [ ] |

## 5. The code foundry plugs into

| Item | Plan | Built |
|---|---|---|
| `RUNNERS` entry and `make_solver` arm | Build list | [x] |
| `Solver` trait: `iterate`, `base`, `base_mut`, `progress`, `adopt`, `seed` | mod.rs | [x] |
| `Base.an` replaced by foundry's analysis (supported for every puzzle in scope) | S analysis note | [x] |
| Embedded `pipeline@2`; embedded `Evo3` v6 with foundry's analysis, fed through `seed()` | S, L | [x] |
| `reactions`, `embed` made `pub(crate)` | Build list | [ ] |
| `Polisher`, `neighbourhood`, `minimise`, `analysis` reused as they are | L | [ ] |
| Sampling hook in `motion_phase` as an `Option`, `None` for every other caller | Motion library | [x] |
| Steady-state cut-off only inside foundry; off for polymers; `Base::record` uses plain `evaluate` | V | [ ] |
| Race: `pool.rs` lists, creates and seeds it; Race tab shows `progress` | Verified table | [x] |
| `adopt()` feeds restored machines into the archive and T | A | [x] |
| R's recipe also as the existing `Recipe` struct for `Evo3`'s `rate_floor` | R | [ ] |
| Browser engine untouched (no rule change) | Small changes | n/a |
| `oml.budget` and `om-py` `solve` run it | Verified table | [x] |
| Store: results file → `tools/save_progress.py` → `results/` | P | [ ] |
| omsim gate through `oml.budget publish` | Correctness | [ ] |
| `om-py` exposure: bounds, transfers, topology moves, scheduler | Learning section | [ ] |

## 6. Lessons (memory, `HANDOVER.md`, `RESEARCH.md`, this session)

| Lesson | Plan | Built |
|---|---|---|
| omsim must confirm new machine kinds (25 of 25 first polymers rejected) | Correctness | [ ] |
| Speed-ups must keep outputs unchanged | V (cut-off inside foundry only), hook off elsewhere | [x] |
| Stop flat runs | P flat stop | [ ] |
| A stuck process must be visible (watchers fail on stale logs) | P heartbeat in `progress` | [ ] |
| Machines cross runners and survive runs | S seeds, P store, race `seed()` | [x] |
| More time is the cheapest gain | P budgets, successive halving | [ ] |
| Coverage comes from construction | S `pipeline@2` first | [x] |
| Structure before polish (Evolution on Pipeline machines: 6 %) | G and X before L | [x] |
| Element-aware partial credit for projection puzzles | Covered by exact R; the embedded search runners keep it | [ ] |
| Long instruction horizons with end-only reward do not learn | Learning only on exact labels with few decisions | [ ] |
| Wall-clock deadlines make reruns differ 10–20 % | P determinism in foundry's own stages | [ ] |
| Pistons are over-sampled (37 % against 0.3 % in records) | S seat priors | [ ] |
| Record cost is half the Sum: do not buy arms freely | B Sum bound, arm pricing | [ ] |
| Held-out puzzles stay out of mined priors and record seeds in honest tests | S: trainer's rules ported (`is_holdout_lb`: id character sum % 5 == 0; every 50th rich puzzle) | [ ] |

## 7. `OPTIMIZATIONS.md`, every item

| # | Item | Plan | Built |
|---:|---|---|---|
| 1 | Reset to a multi-gripper arm | G swap move; X loop closure mod 6/g | [ ] |
| 2 | Aim at the busiest arm | G split; Benders feedback | [ ] |
| 3 | Duplicate a station | G move | [ ] |
| 4 | Two arms per input | G move; free input copies | [ ] |
| 5 | Rate floor | B; G stops adding arms | [ ] |
| 6 | Regrip after a split | Same as 1 on new arms | [ ] |
| 7 | Turn-direction flip | Motion library alternatives | [ ] |
| 8 | Pipeline duplication | G copy-chain move | [ ] |
| 9 | Rotating output wheel | G output-spinner move | [ ] |
| 10 | Last reagent never rests | F | [ ] |
| 11 | Hand-off removal | G merge move; direct hand-offs in X | [ ] |
| 12 | Start-up order and stagger | F prologue, finite mode of X | [ ] |
| 13 | Glyph onto the swing path | G move; glyph events at any rest | [ ] |
| 14 | Pre-grab | F | [ ] |
| 15 | Cost peephole | L (`minimise`), G trims | [ ] |
| 16 | Arm merge | G move | [ ] |
| 17 | Replace pistons by plain arms | G move; seat priors | [ ] |
| 18 | Layout compaction | G station slide; exact area | [ ] |
| 19 | Longer budgets | P | [ ] |
| 20 | Successive halving over puzzles | P | [ ] |
| 21 | Machines cross runners | S, race `seed()` | [ ] |
| 22 | Keep machines between runs | P store | [ ] |
| 23 | Predict before simulating | B before every V | [ ] |
| 24 | Neutral walks | L (`Evo3` Neutral) | [ ] |
| 25 | Sampler weights | S seat priors from records | [ ] |
| 26 | Layouts learned from records | S station mining (held-out excluded) | [ ] |
| 27 | Sum-based stop | P stops at the bound; B rate floor | [ ] |
| 28 | Transfer between puzzles | Motion cache across puzzles; station library also learns from foundry's own solved, non-held-out puzzles | [ ] |
| 29 | `planner@4` staged search (failed) | Left out on evidence (0 of 79) | n/a |
| 30 | `nrpa@2` (failed) | Its adaptive policy kept as G's move weights | [ ] |
| 31 | OpusSolver as a program (dropped) | Its ideas (recipe, construction) are in R and S | n/a |
| 32 | Missing parts (wheels, rejection, division, proliferation, equilibrium) | Feature table | [ ] |
| 33 | Polish network machines | No network machines any more (GPU approach stopped) | n/a |
| 34 | Solver machines as training data | Learning: the ranker trains on foundry's own exact labels | [ ] |
| 35 | Multi-arm sampled layouts for self-play | Superseded: topologies come from G | n/a |
| 36 | Network as repair tool | Superseded: X is the repair tool | n/a |
| 37 | `pipeline@1` construction | S (`pipeline@2` builds on it) | [ ] |
| 38 | `pipeline@2` relay | S | [ ] |
| — | Dropped there: frontier tricks, overlap, optimiser inside a search tree, reward shaping, finer bandit | Stay dropped, for the reasons in the strategy report | n/a |

## 8. Performance

| Item | Plan | Built |
|---|---|---|
| B in about 1 µs, before every simulation | B | [ ] |
| Motion words cached across puzzles (sharded, read-mostly) | Motion library | [ ] |
| No allocation in DFS or bounds; masks on the stack; fast path for P ≤ 64 | Compute section | [ ] |
| Only arms a change touches are re-checked | Compute section | [ ] |
| Evaluation cache with a structural hash, not JSON | Compute section | [ ] |
| Steady-state cut-off in V | V | [ ] |
| Parallel across puzzles and topologies, never inside one DFS | Compute section | [x] |
| Explicit-stack search that pauses at slice ends | X | [ ] |
| Node and evaluation budgets per call | P, X | [ ] |
| GPUs unused (no gain at this size) | Compute section | n/a |

## 9. Completeness in the limit

| Item | Plan | Built |
|---|---|---|
| Glyph events at any rest, mid-word included | T | [ ] |
| Exact near-miss check when the conservative rule rejects | X constraints | [ ] |
| Motion words by iterative deepening, no length cap | Motion library | [ ] |
| Mask width grows with the period | X constraints | [ ] |
| Finite-horizon exact mode (halting, non-periodic machines) | F, X | [ ] |
| Move set reaches every `Solution` field | G | [ ] |
| Beam restarts with growing width | G | [ ] |
| R exact, without a search budget | R | [ ] |

## 10. Internal dependencies (every stage's input has a provider for every puzzle in scope)

| Stage | Needs | Provided by, also when no seed exists |
|---|---|---|
| R | Puzzle, permissions | The puzzle |
| B | Recipe, transfers, motion words | R, T, motion library |
| T | A machine **or** a recipe | Seeds and elites, **or** T-plan from R (no Pipeline needed) |
| G | Transfers, recipe, bounds, station priors | T, R, B, mining (held-out excluded) |
| X | A topology with stations, transfers and words | G, motion library |
| F | A modulo schedule (or none: finite mode from scratch) | X |
| V | A `Solution` | X, F, L |
| L | Elites, foundry's analysis | A; `Base.an` replaced |
| A | Machines | V, seeds, `adopt()` |
| P | Gains per stage, bounds | All stages' counters, B |

The 32 puzzles without a machine today depend on the right-hand column's second half: R → T-plan → G (Grow) → X.

## 11. Build order (each step pays before the next)

| Step | Contents | Built |
|---:|---|---|
| 1 | B, T, motion library with hook and permissions, X (both modes), F, V; reschedule every seed machine | [ ] |
| 2 | R, T-plan, G with all moves, Benders feedback, exact assignment, LNS | [ ] |
| 3 | Grow, station mining, records flag | [ ] |
| 4 | L with embedded `Evo3`, A, P with flat stop and heartbeat, ranker, `om-py` exposure | [ ] |
| 5 | Registry entry; appears in the Race tab; one commit per step | [ ] |
