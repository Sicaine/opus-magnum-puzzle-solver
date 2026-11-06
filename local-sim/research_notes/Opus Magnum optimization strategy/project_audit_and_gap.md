# Project audit: what our solvers and RL model do, and where the Sum gap comes from

Date: 2026-11-06, code at commit 7000631. Sum = cost + cycles + area. Source links are paths relative to `local-sim/` with line numbers. "Measured" means computed for this note from local files. The scripts (`collect.py`, `an.py` to `an5.py`, `lay.py`) and outputs (`an.out`, `an2.out`, `an3.out`) are in `/media/sigi/f0b7e3d0-0eba-4d73-900e-cf7b47b09ca9/data/opus-magnum-puzzle-solver/local-sim/.cache/tmp/claude-1000/-media-sigi-f0b7e3d0-0eba-4d73-900e-cf7b47b09ca9-data-opus-magnum-puzzle-solver/d8d0e1dd-749c-495d-8aef-2c85b8316f06/scratchpad/`. No server, trainer, race or GPU job was touched, and no repo file was edited. Reproducibility note: another job sharing the scratchpad overwrote my `an.py` after these runs, so `an.py` there is no longer mine, and `an3.py` to `an5.py` import helpers from it and will not rerun as they stand. The outputs `an.out`, `an2.out` and `an3.out` and the pickles are intact; `an4.py` and `an5.py` printed to the session only and their numbers are copied here.

## What each classical runner does, and where rules or nudged runs can plug in

### Takeaway
Every runner ranks finished machines by Sum alone, but none has a move that adds arm capacity except Evolution v3's `split` (Evolution v1/v2 have a blind `addArm`). There is already a post-optimiser (`Polisher`) and a richer machine-level search (`tighten`, `reroute`, `split` in v3). A rule or a percentage of nudged runs can enter through a few existing points: the softmax prior `lpol`, the mix fractions in each `work()`, the operator tables, and `make_solver`.

### Cited Findings

**Shared machinery**
- Runners are registered by key in `RUNNERS` and built by `make_solver(key, p, seed)`, so a new variant or a seed-based split goes here — [mod.rs:91](om-core/src/solvers/mod.rs#L91), [mod.rs:102](om-core/src/solvers/mod.rs#L102).
- All runners report through `Base::record`, which keeps a machine only if its Sum is strictly lower. This is the single choke point for "best so far" — [mod.rs:53](om-core/src/solvers/mod.rs#L53).
- `choose` draws a decision from softmax over `Policy` log-weights, and `adapt` is the NRPA update. A hand-written prior is just entries in that map — [mod.rs:121](om-core/src/solvers/mod.rs#L121), [mod.rs:135](om-core/src/solvers/mod.rs#L135).
- There is no standalone A\* runner. A\* is `plan_cycle` inside the planner, and Width also calls it once on near-best one-arm plans — [planner.rs:100](om-core/src/solvers/planner.rs#L100), [width.rs:413](om-core/src/solvers/width.rs#L413).

| Runner | Searches over | Fitness | Moves | Plug-in points |
|---|---|---|---|---|
| **Planner v1/v2/v3** (`planner@1-3`) | One arm only. Layout sampled, then weighted A\* (w 1.2/1.6/2.4) for the shortest tape that makes each product once and returns the board to start. v1 uniform hub, v2 learned hub, v3 adds tracks. Depth 44, v3 64 | Layout: Sum of the planned machine. A\*: g + w·h, shortest program, not Sum | 35 % perturb a pool layout (move, rotate a part, or new hub), 40 % learned sampler, rest uniform. Prunes unneeded glyphs | Prior: `lpol.insert` already nudges (`T:0` +2.0), [planner.rs:158](om-core/src/solvers/planner.rs#L158). Mix: [planner.rs:190](om-core/src/solvers/planner.rs#L190). Heuristic: [planner.rs:45](om-core/src/solvers/planner.rs#L45). Actions: [planner.rs:72](om-core/src/solvers/planner.rs#L72). Layout perturbation: [planner.rs:162](om-core/src/solvers/planner.rs#L162). Post-step: `consider`, [planner.rs:223](om-core/src/solvers/planner.rs#L223) |
| **Evolution v1/v2** (`evolution@1-2`) | Population of whole machines from scratch, 1-2 arms at start, at most 3 by mutation. v1 one population of 60; v2 four islands, 80 total | Solved: `1e6 − Sum`. Unsolved: 5000·out_frac + partial match + reaction progress (v2) | 17 weighted operators (tape point/insert/delete/swap/dup, part move, arm shift/rot/len/type, start, reset, macro, addArm 0.12, removeArm 0.15), crossover; v2 adds track toggle and route tapes | Weights: `MUT_OPS`, [evo.rs:101](om-core/src/solvers/evo.rs#L101). Initial machines: [evo.rs:129](om-core/src/solvers/evo.rs#L129). Fitness: [evo.rs:157](om-core/src/solvers/evo.rs#L157). Operators: [evo.rs:230](om-core/src/solvers/evo.rs#L230). Seeds: `EvoOpts.seeds` |
| **Evolution v3** (`evolution@3`) | MAP-Elites over working machines seeded by embedded Planner v3 and Width. Cell = (arms, track, period/4, lineage), 6 lineages | Sum of valid machines only | Bandit (UCB1, discounted) over 4 ops: Split, Tighten, Reroute, Polish | Add an op to `OPS`, [evo3.rs:400](om-core/src/solvers/evo3.rs#L400), and to `step`, [evo3.rs:588](om-core/src/solvers/evo3.rs#L588). Parent choice: [evo3.rs:448](om-core/src/solvers/evo3.rs#L448). Seeds: `slice`, [evo3.rs:604](om-core/src/solvers/evo3.rs#L604) |
| **Hybrid** (`hybrid@1`) | Planner v2 seeds, then descent on best plus a GA of size 40 on the pool, all time-shared | Sum | Polisher (40 % of slice), planner, Evolution v1 machinery | Time split and seeds: [hybrid.rs:26](om-core/src/solvers/hybrid.rs#L26) |
| **NRPA** (`nrpa@1`) | Level 3, N=24 nested playouts. A playout samples a one-arm hub layout (no tracks) then at most 36 instructions | `−Sum` if solved, else `−5000 + 400·products − 40·h` | Softmax policy adaptation; planner warm start when nothing found | Playout and depth: [nrpa.rs:27](om-core/src/solvers/nrpa.rs#L27), [nrpa.rs:25](om-core/src/solvers/nrpa.rs#L25). Warm-start policy: [nrpa.rs:77](om-core/src/solvers/nrpa.rs#L77) |
| **Width** (`width@1`) | BFWS(⟨w, #g⟩) with pruning above novelty 2, over spine layouts: 1-3 arms, hub or straight track. Arms move one at a time, later overlapped | Search: novelty then landmark count. Layout: Sum | Layout shape from learned `shapes`; 50 % destroy-and-repair of pool layouts; `shorten` (plan neighbourhood search), `compress`, then Polisher | Shapes: [width.rs:305](om-core/src/solvers/width.rs#L305). Spine placement: [width.rs:350](om-core/src/solvers/width.rs#L350). Repair: [width.rs:377](om-core/src/solvers/width.rs#L377). Landmarks: [width.rs:77](om-core/src/solvers/width.rs#L77). Dead ends: [width.rs:99](om-core/src/solvers/width.rs#L99). Mix: [width.rs:413](om-core/src/solvers/width.rs#L413) |

Details behind the table:
- Width's `make_arms` picks Arm1 if allowed, else another single-kind arm, and all arms of a machine are the same kind. Multi-gripper arms are used only if Arm1 is forbidden — [width.rs:320](om-core/src/solvers/width.rs#L320).
- Evolution v3 reasons about one-gripper transfers (`trace`), and RESEARCH.md states multi-gripper arms are neither split nor created — [evo3.rs:136](om-core/src/solvers/evo3.rs#L136), [RESEARCH.md](../RESEARCH.md).
- A `merge` operator was written and removed, unbenchmarked, so machines cannot lose a spare arm that way — [RESEARCH.md](../RESEARCH.md).
- Part-sampling helpers shared by several runners: `arm_weight` and `pick_arm_type` ([layout.rs:10](om-core/src/solvers/layout.rs#L10)), `glyph_list` with one optional extra bonder and nothing else duplicated ([layout.rs:100](om-core/src/solvers/layout.rs#L100)), `hub_layout` ([layout.rs:136](om-core/src/solvers/layout.rs#L136)), `sample_hub_layout` ([layout.rs:146](om-core/src/solvers/layout.rs#L146)). Tracks there are straight only.

**Post-optimisers that exist**
- `neighbourhood` + `Polisher`: first-improvement descent over tape delete, swap, cancel-pair removal, reset toggle, arm type, arm length, arm removal, part shift and rotate, and glyph removal. It accepts only strictly lower Sum — [evo.rs:11](om-core/src/solvers/evo.rs#L11), [evo.rs:43](om-core/src/solvers/evo.rs#L43).
- `Polisher` is called by Hybrid ([hybrid.rs:26](om-core/src/solvers/hybrid.rs#L26)), Evolution v2 ([evo.rs:375](om-core/src/solvers/evo.rs#L375)), Width ([width.rs:413](om-core/src/solvers/width.rs#L413)) and Evolution v3 ([evo3.rs:578](om-core/src/solvers/evo3.rs#L578)).
- Machine-level moves in Evolution v3: `tighten` removes a blank from every arm at once, `do_reroute` replaces a tape stretch by the shortest path, `do_split` hands transfers to a new arm — [evo3.rs:461](om-core/src/solvers/evo3.rs#L461), [evo3.rs:550](om-core/src/solvers/evo3.rs#L550), [evo3.rs:515](om-core/src/solvers/evo3.rs#L515).
- Width's `compress` slides arms' work earlier where the simulator accepts it, and `shorten` is plan neighbourhood graph search — [width.rs:255](om-core/src/solvers/width.rs#L255), [width.rs:183](om-core/src/solvers/width.rs#L183).
- `rl::minimise` drops instructions, glyphs and idle arms, but it is called only on hindsight machines — [data.rs:184](om-core/src/rl/data.rs#L184), [data.rs:177](om-core/src/rl/data.rs#L177).
- A grep finds no `Polisher` in `om-core/src/rl`, `om-py`, `om-server` or `trainer/oml`, so neural machines get no post-optimisation (measured by grep).

### Inferences
- `Polisher` deletes from one arm's tape at a time, which shifts that arm against the others. On pipelines that mostly breaks timing, which is why `tighten` works across all arms. The neighbourhood has no add-arm, duplicate-glyph, swap-to-multi-arm-with-rewrite or track-edit move, so it can polish but cannot change architecture.
- The cheapest "percentage of nudged runs" hook is a seed-based branch at `make_solver`, or a prior written into `lpol` and Width's `pol`. Both exist as mechanisms and need no new search code.

### Gaps
- Planner v1/v2 and Evolution v1 have no results in the local files, so nothing below measures them.
- I read the Rust solvers. `src/solvers.js` is the older browser port and was not audited.

## What the RL environment can express, and what it optimises

### Takeaway
The network writes only the program, one instruction per arm per cycle, for a layout it is given. Arm types, multi-arms, tracks and glyphs are all fixed by the task, and sampled layouts never have more than 2 arms. The ranked reward optimises Sum relative to the puzzle's own recent history, not against the leaderboard, and there is a hook (`add_solution`) to feed a solution into replay that the trainer never calls.

### Cited Findings
- An episode writes the program for a fixed layout; the 12 actions are no-op, rotate ±, pivot ±, extend/retract, track ±, grab, drop and END — [env.rs:1](om-core/src/rl/env.rs#L1), [env.rs:18](om-core/src/rl/env.rs#L18).
- `Task::new` clears tapes and compiles the given layout, so all parts are inputs to the episode — [env.rs:46](om-core/src/rl/env.rs#L46).
- Layout sources: `lbdemo:` (records), `solver:` / `result:` (solver machines) and `layout:` (sampled) — [train.py:214](trainer/oml/train.py#L214).
- `sample_layouts`: 60 % `sample_hub_layout` (one arm, tracks allowed), 40 % `Evo::random_solution` (1-2 arms, track on the first arm only), kept if `reachable_parts` passes — [lib.rs:27](om-py/src/lib.rs#L27), [evo.rs:129](om-core/src/solvers/evo.rs#L129).
- Measured sampled-layout mix on all 136 supported leaderboard puzzles (32 per puzzle, seed 123, 4 307 layouts): 1 arm 74.5 %, 2 arms 25.5 %, 3+ arms 0. Any track 84.1 %, any multi-gripper arm 42.2 %, a duplicated glyph type 33.2 %. Of 5 405 arms: piston 1 985, arm1 1 402, arm2 812, arm3 609, arm6 597 (`lay.py`).
- The arm enum is Arm1, Arm2, Arm3, Arm6, Piston, and the glyph list has 12 types. Multi-gripper arms work in the simulator, so the network can drive them when the layout has them — [chem.rs:78](om-core/src/chem.rs#L78), [chem.rs:34](om-core/src/chem.rs#L34), [env.rs:103](om-core/src/rl/env.rs#L103).
- Conduits, Van Berlo's wheel ("baron"), Ravari's wheel and the equilibrium glyph (`glyph-marker`) are not simulated: `to_solution` rejects any such part, and HANDOVER lists polymers, production, equilibrium and baron parts as gaps — [files.rs:276](om-core/src/files.rs#L276), [HANDOVER.md](../HANDOVER.md).
- Lengths: self-play programs at most 48 cycles (`--selfplay-max-len`), demonstrations at most 96 (`--max-len`) — [train.py:1303](trainer/oml/train.py#L1303).
- END makes the written grid the repeating tape, and the period is the cycles written — [env.rs:8](om-core/src/rl/env.rs#L8). Evaluation does not require a closed loop: `finish` simulates the tape and takes the score — [env.rs:171](om-core/src/rl/env.rs#L171).

**What the network cannot express**
- It cannot choose or change anything in the layout. A layout head is design-only (milestone M3) — [RL_DESIGN.md:283](docs/RL_DESIGN.md#L283).
- The learned layout scorer only ranks sampled layouts, so it cannot pick a shape the sampler does not produce — [train.py:449](trainer/oml/train.py#L449), [RL_REVIEW.md](docs/RL_REVIEW.md).

**Feeding solutions back**
- Solutions enter replay only at startup: leaderboard, `opus-lab-results.json`, `solver-demos.jsonl` — [train.py:214](trainer/oml/train.py#L214).
- `Replay.add_solution(puzzle_id, solution_json, value, source, max_len)` exists but has no caller in `trainer/oml` (grep) — [lib.rs:385](om-py/src/lib.rs#L385).
- `demo_from_solution` turns any valid machine into decisions if its period fits `max_len`, and it builds a task from that machine's layout — [data.rs:39](om-core/src/rl/data.rs#L39).
- Self-play's finished solutions are kept in `best` per puzzle in Rust but are not saved or polished — [search.rs:250](om-core/src/rl/search.rs#L250), [lib.rs:444](om-py/src/lib.rs#L444).

**Reward**
- `reward`: +1 beats the threshold, 0 ties, −0.5 valid but worse, failed = −1 + 0.3·progress — [env.rs:192](om-core/src/rl/env.rs#L192).
- Threshold: percentile of the last 64 valid objectives per puzzle key, with `reward_percentile` 0.75, which picks the value a quarter of the way up the sorted Sums, so beating it means landing in the best quarter — [search.rs:292](om-core/src/rl/search.rs#L292), [train.py:44](trainer/oml/train.py#L44).
- The objective is `w_cost·cost + w_cycles·cycles + w_area·area`, default 1/1/1, which is Sum — [env.rs:187](om-core/src/rl/env.rs#L187), [train.py:44](trainer/oml/train.py#L44).
- With no history the threshold is infinite, so any solution scores +1 — [search.rs:292](om-core/src/rl/search.rs#L292).
- Leaderboard demos get a value of +1 to −0.5 by Sum rank among the puzzle's records; solver runs get 0.5 — [data.rs:405](om-core/src/rl/data.rs#L405), [lib.rs:299](om-py/src/lib.rs#L299).

**State of the network** (stored evaluations, 64 look-aheads)
- Run-6 ckpt-0015 and run-7 ckpt-0006 each solve 3 of 24 evaluated leaderboard puzzles, against 7 of 24 for the best of four classical solvers at 5 s (`an4.py`, reading `opus-lab-training.json`).
- Run-6 Sums against record: P007 111 / 104, P011 166 / 108, P016 184 / 134. Median relative gap to record 0.3731 (run-6), 0.5149 (run-7), n=3.
- Solved attempts on those three came from solver layouts in run-6, and sampled layouts solved only P007 (Sum 221).

### Inferences
- Reward is about both, in a fixed order. A solved machine is never worse than −0.5, and a failed one is at best −0.7. Once a puzzle has history, the reward is pure Sum rank against the network's own past. It has no pull toward a leaderboard value.
- The sampled mix does not resemble records: 3+ arms occur in 0 % of sampled layouts against 84 % of best-Sum records on supported puzzles (next section), and pistons are 37 % of sampled arms against 0.3 % of record arms (2 of 575).
- 48 cycles is above the record tape period on 103 of 136 supported puzzles, so length is not the main limit for matching short-loop records, but 33 of 136 records have longer tapes (measured below).

### Gaps
- Network Sums are stored as a total only, so its gap cannot be split into cost, cycles and area without re-running a checkpoint, which I did not do (GPU job excluded).
- I did not trace whether a self-play `best` is ever read by the trainer beyond `best_json`.

## Where the Sum gap comes from

### Takeaway
On the 31 leaderboard puzzles we solve, the gap is cycles. Median ΔSum is +157 (Sum ratio 2.0), Δcycles +172, Δcost −30, Δarea +10, and cycles is the largest component on 31 of 31 puzzles. In aggregate cycles is 105.4 % of the gap, with cost at −10.3 % and area at +4.8 %. We beat the best-Sum record on 0 of 31 puzzles.

### Cited Findings

**Method (all measured, `collect.py`, `an.py`)**
- Our machines: every leaderboard solution in `opus-lab-results.json` (49), `runs/results-train.json` (31), `runs/solver-demos.jsonl` (54) and `runs/eval-solvers.jsonl` (19), so 153 solutions on 31 puzzles.
- All 153 were exported and rerun in omsim, and all match our simulator on cycles, cost and area. By solver: width 44, evolution@3 41, hybrid 25, planner@3 23, nrpa 13, evolution@2 7. RESEARCH.md still says v3 was not omsim-checked, and HANDOVER says 17 of 17, so this extends both.
- Records: 23 909 records for the 224 puzzles in `src/leaderboard.json`, of which 2 986 use overlap.
- Baseline is the best-Sum record with overlap excluded. It equals the `record.sum` in `src/leaderboard.json` on 224 of 224 puzzles. Overlap records have a lower Sum on 173 of 224 puzzles and are reported separately.
- Budgets differ. Demos and eval runs are 5 s per puzzle ([demos.py](trainer/oml/demos.py), [train.py:842](trainer/oml/train.py#L842)); race results ran 6-148 s elapsed.

**Overall: best of ours per puzzle vs best-Sum record, n=31**

| ΔComponent (ours − record) | Median | Mean | p10 | p25 | p75 | p90 | Min | Max | Aggregate share |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Sum | +157 | +239.0 | +20 | +74 | +335 | +535 | +6 | +877 | 7 408 total |
| Cost | −30 | −24.5 | −45 | −40 | −10 | 0 | −80 | +10 | −760 (−10.3 %) |
| Cycles | +172 | +251.9 | +34 | +95 | +355 | +573 | +12 | +859 | 7 809 (105.4 %) |
| Area | +10 | +11.6 | −2 | 0 | +16 | +27 | −4 | +58 | 359 (4.8 %) |

- Ratios, median (p10-p90): Sum 2.0 (1.1-3.3), cycles 3.8 (1.6-7.7), cost 0.7 (0.6-1.0), area 1.3 (0.8-2.1).
- Cycles gap positive on 31 of 31. Cost: we are cheaper on 26, dearer on 3, equal on 2. Area: worse on 22, better on 7, equal on 2.
- Component mix of our 31 machines: cost 15.1 %, cycles 76.6 %, area 8.3 %, median Sum 323 (cost 60, cycles 225, area 30). Their records: cost 47.7 %, cycles 39.5 %, area 12.8 %, median Sum 173 (90, 62, 21).
- Including overlap records, median ΔSum is +235, Δcycles +207, Δcost 0, Δarea +21; aggregate cycles 93.2 %, cost −0.6 %, area 7.4 %.

**Per solver (each solver's best per puzzle vs best-Sum record)**

| Solver | Puzzles | Median ΔSum | Δcost | Δcycles | Δarea | Cycle ratio | Cycles share of aggregate |
|---|---:|---:|---:|---:|---:|---:|---:|
| width@1 | 29 | +175 | −30 | +207 | +6 | 4.3 | 109.0 % |
| evolution@3 | 28 | +158.5 | −20 | +152.5 | +11 | 3.7 | 103.6 % |
| hybrid@1 | 11 | +60 | −20 | +77 | +6 | 2.4 | 124.4 % |
| planner@3 | 10 | +61 | −10 | +67.5 | +5.5 | 2.3 | 120.1 % |
| nrpa@1 | 8 | +69.5 | −20 | +88 | +2 | 2.6 | 129.7 % |
| evolution@2 | 5 | +18 | −10 | +28 | −2 | 1.7 | 175.8 % |

These cover different puzzles. On the 10 puzzles solved by all of width, evolution@3, planner@3 and hybrid:

| Solver | Median ΔSum | Δcost | Δcycles | Δarea |
|---|---:|---:|---:|---:|
| evolution@3 | +54 | −10 | +57 | +2 |
| hybrid@1 | +58.5 | −20 | +73.5 | +6 |
| planner@3 | +61 | −10 | +67.5 | +5.5 |
| width@1 | +75.5 | −20 | +91.5 | +3 |

**Period vs latency (`an4.py`; 24 puzzles with one output count N=6 and a steady-state record)**

Using cycles = latency + 5·rate, rate from omsim throughput and record JSON (they agree on the cases printed):

| | Ours median | Record median | Median ratio or Δ |
|---|---:|---:|---:|
| Rate, cycles per output | 36.5 | 10.1 | ratio 3.9 (p10 1.5, p90 7.0) |
| Latency | 35 | 11.5 | Δ +25.5 |

- Latency is about one rate in both: latency/rate median 1.0 (ours), 1.1 (records).
- 5·Δrate is 83.9 % of Δcycles in aggregate, Δlatency 16.1 %. Medians: Δcycles +168, 5·Δrate +142.5, Δlatency +25.5.
- 7 of 31 puzzles are excluded: 4 with N≠6, where rate per output does not fit the formula (P018, P031b, P069, P254), and 3 with N=6 whose record has no steady state (P012, P015, P021).

**Same-budget check (`an3.py`): best legal record with cost ≤ ours, n=31 (a record exists on all 31)**
- ΔSum median +86, mean +108.6; Δcycles median +72; Δarea median +3.
- The rest of the gap, best Sum at ≤ our cost minus the overall best record, is median +45, mean +130.3.
- So by mean, 108.6 of 239 (45 %) is available without spending more gold than we do, and 130.3 (55 %) needs more gold. By median the first part is the larger one.

**Records spend gold on purpose (n=31)**
- Best-Sum record vs the puzzle's lowest-cost record: median 40 more gold, 157 fewer cycles, 117 lower Sum.
- Distance from per-metric floor among legal records: our cost +20, record cost +40. Our cycles +198, record cycles +31. Our area +16, record area +9.
- We never undercut the cost floor (0 of 31).

**Selection bias**
- We solve 31 of 136 supported puzzles. Best-Sum record on those 31: median Sum 173, 2 arms. On the 105 supported but unsolved: median Sum 367. Their cycle medians are 62 and 119, cost 90 and 170.
- At 5 s each of the four solvers leaves 17-21 of 24 evaluated leaderboard puzzles unsolved per solver (width 17, evolution@3 18, planner 21, hybrid 21).

**Per puzzle, n=31** (best of ours vs best-Sum record, cost/cycles/area = Sum, rate in cycles per output, "none" = no steady state)

| Puzzle | Ours | Solver | Record | Rate ours / record | Tape ours / record |
|---|---|---|---|---:|---:|
| Stabilized Water | 50/54/7 = 111 | hybrid@1 | 60/35/9 = 104 | 9.0 / 6.0 | 9 / 6 |
| Airship Fuel | 60/148/30 = 238 | evolution@3 | 70/61/18 = 149 | 25.0 / 10.2 | 25 / 61 |
| Face Powder | 50/54/7 = 111 | nrpa@1 | 60/36/9 = 105 | 9.0 / 6.0 | 18 / 6 |
| Refined Gold | 50/124/7 = 181 | evolution@2 | 90/62/11 = 163 | 20.0 / 10.0 | 8 / 40 |
| Waterproof Sealant | 60/60/9 = 129 | evolution@2 | 50/48/10 = 108 | 10.0 / 8.0 | 10 / 8 |
| Precision Machine Oil | 80/167/17 = 264 | evolution@3 | 80/63/14 = 157 | 28.0 / none | 28 / 10 |
| Hangover Cure | 40/124/21 = 185 | planner@3 | 60/54/11 = 125 | 21.0 / 9.0 | 21 / 9 |
| Health Tonic | 40/108/26 = 174 | hybrid@1 | 50/49/18 = 117 | 18.0 / 8.0 | 18 / 8 |
| Stamina Potion | 65/519/59 = 643 | width@1 | 90/43/41 = 174 | 87.0 / none | 87 / 3 |
| Hair Product | 50/94/10 = 154 | planner@3 | 60/60/14 = 134 | 16.0 / 10.0 | 16 / 10 |
| Explosive Phial | 80/129/20 = 229 | evolution@3 | 110/34/21 = 165 | 20.0 / 5.0 | 20 / 5 |
| Mist of Incapacitation | 90/193/29 = 312 | evolution@3 | 80/62/13 = 155 | 32.0 / none | 32 / 61 |
| Rocket Propellant | 50/210/39 = 299 | hybrid@1 | 80/67/24 = 171 | 35.0 / 11.0 | 35 / 11 |
| Courage Potion | 70/159/19 = 248 | evolution@3 | 70/55/19 = 144 | 27.0 / none | 27 / 55 |
| Surrender Flare | 80/405/45 = 530 | width@1 | 110/38/34 = 182 | 68.0 / 6.0 | 68 / 6 |
| Water Purifier | 90/393/31 = 514 | evolution@3 | 80/93/19 = 192 | 66.0 / 15.5 | 66 / 31 |
| Seal Solvent | 95/327/29 = 451 | evolution@3 | 100/87/23 = 210 | 54.0 / 14.7 | 54 / 88 |
| Warming Tonic | 60/181/31 = 272 | evolution@3 | 100/74/24 = 198 | 30.0 / 12.0 | 30 / 12 |
| Litharge Separation | 50/298/30 = 378 | width@1 | 80/100/23 = 203 | 16.7 / 5.9 | 50 / 106 |
| Reactive Cinnabar | 50/346/23 = 419 | width@1 | 90/75/23 = 188 | 58.0 / 12.0 | 58 / 12 |
| Preservative Salt | 55/538/41 = 634 | evolution@3 | 100/86/26 = 212 | 90.0 / 14.0 | 90 / 14 |
| Resonant Crystal | 40/887/72 = 999 | width@1 | 120/129/54 = 303 | 148.0 / 21.0 | 148 / 42 |
| Proof of Completeness | 90/769/64 = 923 | evolution@3 | 130/82/31 = 243 | 129.0 / 13.2 | 129 / 79 |
| Explosive Victrite | 60/504/51 = 615 | width@1 | 100/117/25 = 242 | 84.0 / 19.3 | 84 / 116 |
| Sophick Mercury | 80/225/18 = 323 | evolution@3 | 90/61/20 = 171 | 38.0 / 10.0 | 38 / 10 |
| Cuprite | 50/472/54 = 576 | evolution@3 | 95/117/29 = 241 | 79.0 / 19.0 | 79 / 19 |
| Reclaimed Gold | 130/359/52 = 541 | evolution@3 | 150/79/21 = 250 | 30.0 / 6.1 | 30 / 73 |
| Unwinding | 50/273/59 = 382 | evolution@3 | 80/48/45 = 173 | 46.0 / 8.0 | 46 / 8 |
| Flake Salt | 55/1089/103 = 1247 | evolution@3 | 95/230/45 = 370 | 182.0 / 38.0 | 182 / 38 |
| Connect the Dots | 45/208/19 = 272 | width@1 | 80/36/16 = 132 | 35.0 / 6.0 | 35 / 6 |
| Eyedrops of Irritation | 65/658/74 = 797 | width@1 | 130/85/47 = 262 | 110.0 / 14.0 | 110 / 14 |

### Inferences
- With cycles ≈ 6·rate, one cycle off the rate is worth about 6 Sum. A 20-gold arm pays for itself if it cuts the rate by about 4 cycles (ignoring area), and our median rate is 26 above the record's.
- The largest single lever is throughput: period, not latency, not cost, and only slightly area. Reducing cost further cannot help, since we are already 30 below the records.
- The same-budget result says about half of the gap is not an arm-budget problem. Better programs and layouts at our own cost level matter as much as adding arms.
- Evolution@3 has the smallest gap on shared puzzles, consistent with architecture change being the working lever, but its cycle ratio is still 3.7 overall.
- The gap on the 105 unsolved supported puzzles is unbounded for now, so coverage is a separate problem from Sum. It also means these 31 puzzles are the easy end, and their component shares may not transfer.

### Gaps
- Machines on the 31 puzzles were made at different budgets, so per-solver numbers mix 5 s and longer runs. There is no long-run (minutes per puzzle) data for most puzzles, so I cannot say how much of the gap closes with time. In `opus-lab-results.json` the best machine arrived at a median of 3-11 s per solver, and first-to-best Sum improved by ratios 1.1-1.9 (n=5-9).
- Per-solver numbers are small on nrpa (8) and evolution@2 (5), and both are selected on easy puzzles.
- The rate/latency split excludes the no-steady-state records and multi-output-count puzzles because rate per output is not comparable there.
- Our leaderboard runs do not cover generated puzzles, which have no records.
- Area was not decomposed further (for example bounding shape vs swept area).

## Structural differences between our machines and best-Sum records

### Takeaway
Records use about twice as many arms as we do and multi-gripper arms twice as often, while our two strongest solvers produced no multi-gripper arm at all. Instruction counts are similar, so records split the same work across arms rather than doing less of it. About 10 % of supported best-Sum records never reach a steady state and 16 % run tapes nearly as long as the whole run, shapes that the closed-loop solvers do not produce.

### Cited Findings
All measured (`an2.py`, `an3.py`, `an5.py`) by parsing `.solution` files of best-Sum legal records.

| Structure | Ours best, 31 solved | Records, same 31 | Records, 136 supported | Records, all 224 |
|---|---:|---:|---:|---:|
| Arms, median (mean) | 1 (1.39) | 2 (2.65) | 4 (4.23) | 4 (4.34) |
| Arm count distribution | 1:20, 2:10, 3:1 | 2:16, 3:11, 4:3, 5:1 | 2:22, 3:31, 4:34, 5:17, 6:15, 7:10, 8:6, 9:1 | 2:27, 3:53, 4:52, 5:36, 6:32, 7:15, 8:7, 9:2 |
| Any multi-gripper arm | 7 (23 %) | 15 (48 %) | 79 (58 %) | 126 (56 %) |
| Arm totals | arm1 31, arm6 5, arm2 2, piston 5 | arm1 66, arm6 15, arm3 1 | arm1 467, arm6 99, arm2 4, arm3 3, piston 2 | arm1 797, arm6 155, arm3 11, arm2 6, piston 3 |
| Any track | 18 (58 %) | 7 (23 %) | 74 (54 %) | 144 (64 %) |
| Track hexes, median | 2 | 0 | 2 | 2 |
| Glyphs, median | 2 | 2 | 5 | 5 |
| Duplicated glyph type | 4 | 9 | 86 | 152 |
| Conduits | 0 | 0 | 0 | 0 |
| Van Berlo's wheel | 0 | 0 | 18 | 27 |
| Instructions, median | 43 | 44 | 86.5 | 93 |

- No record has one arm: the minimum across all 224 best-Sum records is 2. Our best machine has one arm on 20 of 31 puzzles.
- Per puzzle, records have more arms on 23 of 31, equal on 8, fewer on 0. Median difference +1.
- By solver (arms mean, multi-gripper machines of total):
  - planner@3 1.00, 6 of 10
  - hybrid 1.00, 4 of 11
  - nrpa 1.00, 4 of 8
  - evolution@2 1.20, 5 of 5
  - width 1.14, 0 of 29
  - evolution@3 1.64, 0 of 28
- Among our machines, the median rate on 1-arm machines is 46 and on 2-arm machines 30 (rough, confounded by puzzle).
- Tracks are not the difference on the shared set: we use them on 18 of 31, records on 7 of 31.

Record loop shape (best-Sum legal), tape = omsim `instruction tape period`:

| Shape | Solved 31 | Supported 136 | All 224 |
|---|---:|---:|---:|
| Steady, tape < 0.8·cycles (short loop) | 21 | 101 | 158 |
| Steady, tape ≥ 0.8·cycles (long program) | 6 | 22 | 35 |
| No steady state, short tape | 2 | 4 | 13 |
| No steady state, tape ≥ 0.8·cycles | 2 | 9 | 18 |

- Record tape period median 21 on supported puzzles; ≤ 48 on 103 of 136, ≤ 96 on 117 of 136.
- Our machines' tape period is ≤ 48 on 18 of 31 and ≤ 96 on 27 of 31. Records on the same set: ≤ 48 on 23 of 31.
- Best-Sum records on supported puzzles with no baron or `glyph-marker`: 108 of 136. Baron appears in 18 and `glyph-marker` in 12, so at least 28 of those record machines cannot be reproduced by our simulator. Also seen: `ravari`.

### Inferences
- Records and ours both hold about 40-45 instructions at the median on the 31 puzzles, while the record rate is 3.9 times better. So the same instruction count is spread over more arms in parallel, not shortened. This matches the "pipeline" description in RESEARCH.md.
- Multi-gripper arms are the clearest structural miss. Arm6 is 18 % of record arms on the shared 31 (15 of 82), and Width and v3, which carry the coverage, produce none. RESEARCH.md noted `arm1 + arm6` as the commonest record shape.
- Closed-loop solvers cannot reach non-looping records: Planner, NRPA and Width require a return to the start board, and v3's `trace` needs a closed tape. Evolution v1/v2 and the RL environment have no such requirement, so they can in principle.
- Duplicated glyphs are common in records (86 of 136) and only a second bonder is available in samplers, so parallel stations are under-represented in layouts.

### Gaps
- I did not count how often record arms are busy, or how work is split per arm.
- Multi-output puzzles were not analysed separately.
- "Pipeline" depth (hand-over chains, bank of parallel arms) was not extracted from record tapes. It is derivable from `.solution` files but takes more than a cheap script.
- I did not check whether records sharing `arm1 + arm6` follow one layout pattern.
