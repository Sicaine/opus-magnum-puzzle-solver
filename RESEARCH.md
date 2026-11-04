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

## Non-ML approaches, reviewed 2026-11
The classical solvers stop at about half the held-out puzzles, and the same A\* stops at 8 of the first 40 leaderboard puzzles. What was left to try, and why **width-based planning** won:

| Approach | What I read | Fit here |
|---|---|---|
| **Width-based planning** (IW, SIW, BFWS) | Lipovetzky & Geffner, [ECAI 2012](https://gwern.net/doc/reinforcement-learning/model/2012-lipovetzky.pdf); [AAAI 2017](https://ojs.aaai.org/index.php/AAAI/article/view/11027) (via a [summary](https://liner.com/review/bestfirst-width-search-exploration-and-exploitation-in-classical-planning), the PDF was blocked); Lipovetzky et al., [IJCAI 2015](https://www-i6.informatik.rwth-aachen.de/~hector.geffner/www.dtic.upf.edu/~hgeffner/nir-ijcai-2015.pdf); Francès et al., [IJCAI 2017](https://ijcai.org/proceedings/2017/600) | **Chosen.** It needs only a simulator that returns successor states (we have one), its effort does not grow with plan length, and it ignores a heuristic that gets worse first, which is exactly what an unbonder does. SIW's weakness, committing to dead ends, is what the landmark level in BFWS avoids. |
| LaCAM, PIBT, LaCAM\* | [Okumura, AAAI 2023](https://ar5iv.labs.arxiv.org/html/2211.13432), [IJCAI 2023](https://ijcai.org/proceedings/2023/28) | Rejected. Built for many agents with given goal vertices on a graph. Our agents are few, they swing arcs, and the hard part is which atom goes where, not traffic. |
| Periodic MAPF | Tang et al., [Streaming MAPF, IJCAI 2025](https://arxiv.org/abs/2505.09472v1); Kasaura et al., [Periodic MAPP, AAAI 2023](https://arxiv.org/html/2301.10910v2) | Right shape (cyclic constraints), wrong input: both need the task assignment and routes first. The idea of one stream repeated at a period is what the scheduling pass below does. |
| MAPF-LNS | [Li et al., IJCAI 2021](https://ijcai.org/proceedings/2021/568) | Taken as the improvement loop: destroy one or two parts of a good layout and replan. It needs an initial solution, so on its own it does not raise coverage. |
| SAT planning | [Rintanen, Madagascar](https://users.aalto.fi/~rintanj1/satplan.html) | Rejected for now. Needs a compact encoding per horizon; continuous arm sweeps and 100-step horizons make that large, and every layout would need its own solve. |
| Cyclic hoist scheduling (CP, MIP) | [Horváth 2026](https://arxiv.org/abs/2603.24316) | Solves timing for a fixed sequence of moves. Promising later for tightening a plan's schedule, not for finding one. |
| Stochastic superoptimisation | [STOKE, Schkufza et al.](https://arxiv.org/abs/1211.0557) | Close to what `Polisher` and Evolution already do, and it needs a program to start from. |
| Newer NRPA | [Stabilized NRPA](https://arxiv.org/pdf/2101.03563) | Would improve an existing solver at the margin. NRPA's playouts already reach only what the planner does. |
| Plan post-optimisation | [Nakhost & Müller, ICAPS 2010, extended report](https://ualberta.scholaris.ca/handle/123456789/31212) | Taken: BFWS plans are long, and Plan Neighbourhood Graph Search shortens them. |
| Opus Magnum itself | [OpusSolver](https://github.com/gtw123/OpusSolver): its low-cost solver (one arm on a track with glyphs around it) solves about 75 % of 24-hour puzzles, 95 % with `--optimize`. Player blog [biggieblog: Optimizing Cost](https://biggieblog.com/?p=1272): start from the minimum parts, one arm is the base of nearly all low-cost solutions. | I found no paper on Opus Magnum. The layout idea (stations along a track) comes from here. |

**Width solver (`width@1`, `om-core/src/solvers/width.rs`).**
- *Search*: BFWS(⟨w, #g⟩) on the simulator. Novelty 1 is a new atom fact (hex, element, bonds, held) or arm pose; novelty 2 a new (arm, atom) pair; both are counted per landmark level, and anything above 2 is pruned. A level counts deliveries, reactions the recipe asks for, and atoms matching the best partial product.
- *Dead ends*: pruned when reactions or spawned atoms exceed the recipe, when a released molecule is out of reach, or when a bonder made something no product contains.
- *Layouts*: spines, meaning arms on straight tracks (or hubs) with every working cell of a glyph reachable. Atoms travel along the track instead of past other stations, which is what a hub arm cannot do. The shape is drawn from a policy that learns from solved layouts.
- *Loops*: arms move one at a time and the plan returns the board to its start, so the loop is periodic and collision-free by construction. A scheduling pass then slides each arm's work earlier wherever `evaluate` accepts it, and trailing and leading blanks give the shared period, so a hand-over chain overlaps its loops.
- *Improvement*: Plan Neighbourhood Graph Search, LNS over the layouts, then the existing `Polisher`.

**Result** (`opus-lab bench`, 6 threads, solver seed fixed; Sum medians over solved puzzles differ in which puzzles they include, so "shared" is the fair one):

| Set | planner@3 | hybrid@1 | width@1 |
|---|---|---|---|
| Generated, 24 puzzles, 5 s: solved | 21 | 23 | **24** |
| median Sum of all solved | 116 | 122 | 132 |
| median Sum on the 21 all three solve | **116** | 122 | 118 |
| Leaderboard, first 40, 5 s: solved | 8 | 8 | **18** |
| median Sum of all solved | 183 | 189.5 | 297 |
| median Sum on the 8 all three solve | **183** | 189.5 | 198.5 |
| Leaderboard, first 40, 30 s: solved | 9 | not run | **23** |

- Coverage is the gain: width@1 more than doubles the leaderboard puzzles solved, including products of 19 atoms (Resonant Crystal, Flake Salt) and triplex bonds (Explosive Victrite). It does not beat the planner on Sum where both succeed; its all-solved median is higher because it finishes harder puzzles.
- Multi-arm results are uneven. Most best solutions use one arm. When two arms do come through the gain is large (Waterproof Sealant 119 against the planner's 159), but which seeds find them varies. Forcing more two-arm layouts after a first solution made generated Sum worse (shared median 134 against 120), so that was dropped.
- Timing noise is real: the search uses wall-clock deadlines, so reruns with one seed differ by 10–20 % on single puzzles.
- All 24 solutions exported in a spot check (18 one-arm, 6 two-arm with overlapping loops) match real omsim on cost, cycles and area.
- Unsolved at 30 s: a mix of large products and recipes with many glyph types. My guess, not tested, is that spines give the five-cell unification and dispersion glyphs poor access.
