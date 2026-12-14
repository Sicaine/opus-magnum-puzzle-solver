# Optimization list

Everything we could build to lower Sum or solve more puzzles, with a verdict on each. Evidence and sources are in
`reports/Opus Magnum optimization strategy.md` and `research_notes/`. Sum = cost + cycles + area, and cycles are about
first output + 5 × interval, so one cycle off the interval is worth about 6 Sum.

Origin: **E** expert guides and records, **R** the strategy report, **O** our own idea, not from any source. Verdicts for
**O** items and all expected effects are judgment until the Status says measured.

## Rules that decide the order

- Coverage first came from construction, not from time: `pipeline@1` took the puzzles with a machine from 69 to 191 of
  224 in one night, where 1200 s of `evolution@5` and `width@2` had found 20 more. Those machines start far from the
  records (median Sum about 11× the record over all puzzles), so the gap has moved back to cycles.
- Evolution seeded with a looped pipeline machine improved 14 of 17 at 60 s, but only 6 % in total. It is a slow follow-up
  stage, not a shortcut. `evolution@6` against `evolution@5` on 31 puzzles: 9 wins, 4 losses, median gap 99 → 96, 0.7 %.

- More time is the cheapest gain so far: 60 s closed 29.4 % of the gap on the 31 solved puzzles, and 300 s solved 26 of
  the 105 unsolved ones, all with `evolution@3` and `width@1`. Polishing stored machines closed 0.3 %. `planner@3` and
  `nrpa@1` solved 0 of the remaining 79 at 300 s, though the race may have shared the machine during that run.
- A move must change the machine's shape to matter. Local descent cannot add an arm or a station.
- Buy parallelism until the next part stops paying. A 20 g arm pays at 4 cycles off the interval, a 10 g upgrade at 2.
- Frontier tricks (batching, surgery, input stealing) are worth nothing on Sum.

## Throughput: the interval between outputs

| # | Optimization | From | Verdict | Status |
|---:|---|---|---|---|
| 1 | **Reset to multi-gripper arm.** Shrink each empty walk modulo the gripper spacing | E | Build first | `evolution@4` (`regrip`). Against v3 at 60 s, 3 seeds, 31 puzzles: best machines with a multi-gripper arm 3 → 12, median gap 162 → 144 (11 %), total gap closed 3.1 %, 16 wins, 9 losses, held-out median 125 → 60 on 7 puzzles. Helps, below the 15 % bar |
| 2 | **Arm for the busiest arm.** Aim splits at the arm with the fewest blanks | E | v3 does this 80 % of the time | Done |
| 3 | **Duplicate a station** when one glyph is the bottleneck, then alternate uses | E, R | Build. 86 of 136 records duplicate a glyph | Open |
| 4 | **Two arms per input** when input grabs limit the rate | E | Build as a split target | Open |
| 5 | **Rate floor per puzzle.** Stop adding arms once the interval reaches the input limit | E | Cheap and saves search | Open |
| 6 | **Regrip after a split.** New arms from `split` are one-gripper too, so the same move applies | O | Free once 1 works | Automatic |
| 7 | **Turn-direction flip.** If a swing and its return are both long, go the other way round with a multi-gripper arm | O | Part of 1 through the shortest turn | Done in 1 |
| 8 | **Pipeline duplication.** Copy a whole working chain beside itself to halve the interval | O | Costly, strong on simple products | Open |
| 9 | **Rotating output wheel.** A hex arm that only moves products off the assembly point frees the builder | O | Try after 3 | Open |

## Latency: time to the first output

| # | Optimization | From | Verdict | Status |
|---:|---|---|---|---|
| 10 | **Last reagent never rests.** Remove blanks on its path | E | Worth it after throughput; latency is 16 % of the gap | Open |
| 11 | **Handoff removal.** Each handoff costs a cycle | E | Build as a merge of adjacent transfers | Open |
| 12 | **Startup order and stagger search** | E | `slide` and `phase` cover part of it | Partly |
| 13 | **Move a glyph onto the swing path** so a molecule bonds on the way | E, O | Good: saves stops, needs a part move plus re-plan | Open |
| 14 | **Pre-grab.** Grab before the atom's arrival is needed | E | Low value on Sum | Later |

## Cost and area

| # | Optimization | From | Verdict | Status |
|---:|---|---|---|---|
| 15 | **Cost-peephole pass for constructed machines.** Trim track, remove idle arms, share glyphs | E | Needed on the 105, where machines are 2.85 × record | Partly (`tidy`, `drop_idle`) |
| 16 | **Arm merge.** Two lightly used arms become one | O | Written and removed before, unbenchmarked. Retry on the new machines | Open |
| 17 | **Replace pistons by plain arms** | R, O | Pistons are 37 % of sampled arms, 0.3 % of record arms | Sampler fix |
| 18 | **Layout compaction.** Slide parts towards the arm while the simulator agrees | E | Area is 4.8 % of the gap: low | Later |

## Search and budget

| # | Optimization | From | Verdict | Status |
|---:|---|---|---|---|
| 19 | **Longer budgets** | R | Proven | Measured |
| 20 | **Successive halving over puzzles.** Give time to puzzles whose best attempt got furthest (`Width.top`) | O | Should beat equal 300 s runs | Open |
| 21 | **Machines cross runners.** Evolution starts from the best of any runner on that puzzle, not only its own | O | Cheap, likely strong: Width finds, Evolution improves | Open |
| 22 | **Keep working machines between runs.** Every run continues from the best known | O | The race does this; budget runs do not | Open |
| 23 | **Predict before simulating.** Skip a move if its gold cannot pay back at 6 Sum per interval cycle | O | Saves evaluations | Open |
| 24 | **Neutral walks.** Accept equal Sum in the polisher to drift off plateaus | R, O | Cheap test, `tighten` already drifts | Open |
| 25 | **Sampler weights.** Less piston, more hex, 3-4 arm shapes, any duplicate glyph | R | Report step 3 | Open |
| 26 | **Layouts learned from records.** Mine relative part placements per recipe from non-held-out records | O | Strong for coverage, must stay out of held-out tests | Open |
| 27 | **Sum-based stop.** Stop an arm once the simulated rate meets the floor | O | Same as 5 | Open |
| 28 | **Transfer between puzzles.** Reuse a sub-assembly from a solved puzzle with the same product piece | O | Large build | Later |

## The unsolved puzzles

| # | Optimization | From | Verdict | Status |
|---:|---|---|---|---|
| 29 | **`planner@4`: staged search.** Plan landmark by landmark, so programs can exceed 64 instructions | R, O | Built. Solves 12 of 12 easy generated puzzles, 0 of 79 at 60 s. Gets stuck on all 24 tested at 30 s, often far from the goal, at up to 259 k states per stage | Failed so far |
| 30 | **`nrpa@2`.** Longer playouts on landmark progress, with tracks | R, O | Built. 0 of 79 at 60 s; it depends on the 29 warm start | Failed so far |
| 31 | **OpusSolver as a program** | R | Rejected after reading it: its machines are built for coverage, wheel recipes cannot run in our simulator, and it adds .NET, C# and `lp_solve`. MIT, kept in `data/opussolver` as reference | Dropped |
| 37 | **`pipeline@1`: build by construction.** Our own solver from OpusSolver's idea: take reagents apart, convert, then add product atoms one at a time, with a short arm search in the real simulator between fixed stations | E, O | Solves what search could not, at a poor Sum: machines are about 15× the record, single atoms travelling take about 77 % of their cycles | Done. 162 of 176 at 8 s, and the only solver that makes polymers. 119 puzzles have a machine from it alone, with no omsim rejection in the last two runs. Keeps reagents whole where they fit a product. Loops on a clean board, which Evolution needs |
| 38 | **`pipeline@2`: relay.** A piston per stretch of track, atoms handed from arm to arm; cuts run back from the bonders | O | Stage 1 of the multi-arm plan: arms still take turns until Evolution's `tighten` and `phase` overlap them | Measured on 16 puzzles at 60 s of `evolution@6`: from `@2` seeds Sum falls 27 %, from `@1` seeds 18 %, and `@2` ends lower on 14 of 16, total 10 % lower. 164 of 176 at 8 s, 164 of 164 pass omsim, nearly all with 2 pistons. Still about 16× the record. Next: a third arm in the long last zone, then compact machines |
| 32 | **Missing parts: both wheels, rejection, division, proliferation, equilibrium** | R, O | Simulated and checked against records, with halt, disjoint bonds, partial triplex and polymers in the Rust simulator: of 20 923 records none fail and 99.0 % are exact. Solvers and the JS engine cannot use polymers yet | Done |

## The network

| # | Optimization | From | Verdict | Status |
|---:|---|---|---|---|
| 33 | **Polish network machines and feed them back** through `Replay.add_solution` | R | Small | Open |
| 34 | **New solver machines as training data** (held-out puzzles excluded) | O | Multi-arm examples the network has never seen; do before resuming run-7 | Open |
| 35 | **Multi-arm sampled layouts** for self-play, from 25 | R | Needed: 0 % sampled against 84 % of records | Open |
| 36 | **Network as repair tool** for the optimiser | R | Only if it beats `do_reroute` | Later |

## Dropped

End-game tricks, overlap (illegal in the standard categories), an optimiser action inside the search tree, reward
shaping, and a finer operator bandit. Reasons are in the report.

## Diagnosing large machines in Race

Expand **Production** under the replay. Click a delivery to pause immediately
after it, or click an arm's longest empty run to inspect its starting position.
The slider also reaches the final board. Delivery counts stop at the required
quantity for each output. A polymer can credit several units at once, so the
panel shows one button per distinct delivery cycle. Activity counts non-wait
instructions. Travel counts actual track steps, grouped by whether the arm held
an atom. An empty trip may be necessary.

### Gilding Wax (P279)

One Evolution 7 run (1,750 ms, seed 12345, time-dependent search) produced
a 385g, 7,055-cycle, 331-area machine. The bundled Sum record is 145g,
212 cycles and 70 area. Cycles account for 6,843 of the 7,344 point gap.
The first delivery took 1,130 cycles and the next five took 1,185 each.
Cutting startup alone cannot close this gap.

| Arm | Active instructions | Loaded track steps | Empty track steps | Longest empty run |
| --- | ---: | ---: | ---: | ---: |
| 1 | 365 | 24 | 79 | 5 |
| 2 | 6,947 | 2,723 | 2,979 | 44 |

At cycle 1,132 arm 2 starts its longest empty trip. A useful search experiment
would move a pickup close to the preceding drop or split the route at a handoff
to arm 1. Check reachability, track occupancy and full replay before accepting
a change. Even deleting all 2,979 empty steps in isolation would leave 4,076
cycles. The larger opportunity is to shorten loaded paths and overlap work.

The JS viewer indexes up to the native stored limit of 30,000 cycles. It saves
a state every 128 cycles and reconstructs one page of animation at a time.
Run `node web/production.test.cjs` from local-sim to test a two-output machine
with a late start, backward seeks and a blocked track command.
