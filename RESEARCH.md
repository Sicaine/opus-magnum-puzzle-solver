# Opus Magnum solver: research notes

## Sources read
- **omsim** (github.com/ianh/omsim): the community reference simulator, also used by the leaderboard. I read
  `sim.c`, `collision.c`, `parse.c` and `decode.c` and took these rules from them:
  - A cycle has two half-cycles. Half-cycle 1 runs grab/drop. Half-cycle 2 runs every motion instruction.
    After **each** half-cycle the order is: mark arm area, spawn inputs (only if every input hex is free),
    apply glyphs, consume outputs.
  - Collisions are checked with continuous substeps during motion: atom radius 29, arm-base radius 20,
    hex spacing 82 (as fractions of a hex: 0.354 and 0.244). The substep size shrinks for long-arm swings.
  - Glyph semantics: bonder/unbonder act on hexes (0,0) and (1,0). Calcification turns a cardinal element
    into salt. Projection needs quicksilver that is unbonded and ungrabbed next to a non-gold metal.
    Disposal removes an atom that is unbonded and ungrabbed.
  - An output is consumed only when the whole molecule matches exactly (position, element, bonds) and no
    atom is held. The puzzle completes when **every** output reaches 6 × `output_scale`.
  - Tapes: each arm runs from its first to its last instruction. All arms share one period, equal to the
    longest tape. Leading blanks delay an arm only on the first loop.
  - Part costs: arm 20, bi/tri/hexa arm 30, piston 40, track 5 per hex, bonder/unbonder/calcification 10,
    projection/purification/duplication 20, disposal 0.
  - `.puzzle` and `.solution` binary formats. The tool imports the first and exports the second.
- **OpusSolver** (github.com/gtw123/OpusSolver), the strongest existing autosolver. It solves the whole campaign:
  1. **Recipe** via an integer linear program over the element balance, which fixes how many of each reagent,
     reaction and product one loop needs, and whether there is waste.
  2. Disassemble reagents into single atoms, convert elements, assemble products atom by atom.
  3. Low-cost mode: **one main arm on a track, with glyphs arranged in a ring around it**. Arm movement comes
     from **A\* over (track cell, arm rotation, molecule pose, holding?)**, and the search knows about
     collisions and unwanted bonds.
  4. A parameter sweep over the result (`--optimize`).
- deepwiki.com and biggieblog.com (community optimisation blog posts) were not reachable from this session.

## Why brute force fails
A solution is a layout (positions and rotations of every part, where inputs and outputs are freely placed)
plus one instruction tape per arm. The program space alone grows as about 8^(tape length × arms). Almost
every random point collides in the first few cycles, so the fitness signal is very sparse.

## Ways to shrink the search space (used in this tool)
1. **Decompose layout and program.** Sample or perturb the layout in an outer loop. Find the program for a
   fixed layout with an exact search in an inner loop (OpusSolver's structure).
2. **Reachability anchoring.** Parts are only placed so that at least one of their hexes lies on a hex an
   arm gripper can reach. Every other layout is dead before it is simulated.
3. **Hub topology.** One arm at the origin with all stations on its reach ring (OpusSolver's "ring of
   glyphs"). Rotation symmetry is removed by fixing the arm at (0,0) with rotation 0.
4. **Cyclic-program formulation.** Instead of searching for a 6-product program, search for the shortest
   program **P that returns the board to its initial state after producing ≥1 of each product**. Repeating P
   is then a valid steady-state solution, so the search depth drops about 6×.
5. **State dedup (transposition table) and action pruning.** Only grab when a gripper is over an atom,
   only drop when holding, only pivot a multi-atom molecule, and never repeat a state already reached at
   lower cost.
6. **Weighted A\*.** The heuristic is the best partial match of any on-board molecule to the missing
   product (element- and shape-aware), plus the distance back home.
7. **Recipe analysis.** A brute-force element balance (a small stand-in for OpusSolver's ILP) decides
   which glyphs are needed at all, so unnecessary glyph types are never placed.
8. **Shaped fitness for evolution.** Partial credit for outputs made, atoms delivered on output hexes,
   and the best molecule assembled anywhere. Evaluation stops early when nothing has been delivered.

## Approaches implemented (current versions)
| Solver | Versions | Idea |
|---|---|---|
| **Planner** | v1 uniform hub layouts, v2 learned layouts, **v3** + track | One arm at the centre, parts only on reachable hexes, weighted A\* for the shortest cyclic program. v2 samples layouts from a softmax policy that is pulled toward its best layouts (NRPA-style update). v3 lets the arm ride a straight track of 2–4 hexes (fixed direction, a free 6× symmetry cut) and adds track moves to A\*. |
| **Evolution** | v1, **v2** | v1: steady-state GA from scratch, reach-anchored layouts, macro tapes, 17 mutations. v2: 4 islands with migration and adaptive mutation, station-aware route tapes (turn counts computed from where parts sit), tracks, reaction-progress fitness, memetic neighbourhood descent. |
| **Hybrid** | v1 | Planner seeds, then neighbourhood descent and the GA to push Sum down. |
| **Monte Carlo** | v1 | Nested Rollout Policy Adaptation (Rosin 2011): a playout builds a whole machine decision by decision (colliding moves rejected); level 3, N = 24. Warm-starts from a planner seed when playouts find nothing; later runs restart around the best sequence. |

## Findings so far
- Element-aware partial credit ("tin can still become copper") was needed for every search on projection puzzles: without it no solver gets a signal before the last projection.
- A single hub arm reaches only 6 stations; puzzles needing more (e.g. generated #23, "Project + bond") need tracks or several arms, and then programs of 30+ steps. One A\* over the whole loop does not reach them in 90 s; the next step is sub-goal planning (OpusSolver's approach: one short A\* per "move atom X to station Y").
- NRPA beats the planner by 15–35 % on mid-size bond/mix puzzles it can solve, but needs a warm start on long ones.
- Recipe search: identical reagents are grouped, totals searched in increasing atom count, unequal product counts allowed, and recipes pay for each glyph type weighted by its size (otherwise purification ties with projection and makes plans much harder).
