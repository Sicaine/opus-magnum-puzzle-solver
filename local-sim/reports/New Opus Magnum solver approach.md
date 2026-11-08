# Fix the period first, then solve exactly

No public automated system, classical or learned, comes close to Opus Magnum records. The best published result is frontier LLM agents with a simulator REPL, and they beat no world record. In construction games, automated methods have beaten human records only when an exact solver was given a small, well-specified sub-problem. Factorio-SAT is the clearest example: it produced belt balancers shorter than the best human designs. The nearest scientific match to the part we fail at is compiler modulo scheduling and cyclic robot-cell (hoist) scheduling. Both fix a candidate period, solve one exact feasibility problem with CP-SAT, SAT or MIP, and raise the period until the problem becomes feasible. Their benchmarks are larger than an Opus Magnum record machine and are solved to proven optimality in seconds to minutes. I therefore recommend a new runner, **`modulo@1`**. It works in five levels: a bound, an assembly plan, a choice of topology (arms, glyphs, who carries what), an exact cyclic schedule of every arm's tape, and a finish step. The exact schedule is a CP-SAT/SAT model over one period, checked by our Rust simulator in a counterexample loop. It runs entirely on the 24 CPU cores. The GPUs stay idle until a small topology-proposer network has earned its place on labels the exact solver produces. The idea is new to this project. Every runner so far searches tapes or builds atom by atom and then tries to compress time, so multi-arm parallelism has to be discovered by accident. `modulo@1` commits to the arm count and period first, so short multi-arm tapes come out by construction. That matches how records differ from our machines: about twice the arms, the same instruction count. The weak half is the topology search, for which no exact method exists. The first test that settles whether to build it costs a few days of code and minutes of machine time: erase the tapes of 30 record machines and check that the exact scheduler recovers the record period.

## No automated solver reaches records; exact methods win only on small parts

These are the public Opus Magnum tools:

| Tool | What it is | Quality |
|---|---|---|
| omsim, omclone | Verifiers and simulators | Not solvers |
| OpusSolver | Constructive autosolver: disassemble, convert, reassemble one atom at a time | Its author says the `standard` mode "doesn't produce very optimal solutions" ([OpusSolver](https://github.com/gtw123/OpusSolver)) |
| Fandalah generator | Built "intentionally narrow": two singleton reagents and a two-atom product | No score optimisation ([Fandalah README](https://raw.githubusercontent.com/Fandalah-tech/opus-magnum-pattern-library/main/README.md)) |
| Leaderboard bot | Validates and scores submissions | Generates nothing ([biggieblog](https://biggieblog.com/tracking-the-global-opus-magnum-records/)) |
| Opus Magnum Bench (June 2026) | Frontier agents solving the 36 campaign puzzles through a Python REPL | See below |

On Opus Magnum Bench, Claude Fable 5 solved **28 of 36 at an average efficiency of 0.773** on solved puzzles, and GPT 5.5 solved 31 at 0.626 ([BenchmarkList](https://benchmarklist.com/benchmarks/opus_magnum_bench/)). **No model beat a world record**, and small models solved 3 to 6 puzzles. The reward formula was not visible. If efficiency means record Sum divided by agent Sum, the best agents sit at about 1.3 to 1.6 times the record on easy campaign puzzles. That is far closer than our Pipeline machines at 11 to 15 times the record over the leaderboard ([OPTIMIZATIONS.md](../docs/OPTIMIZATIONS.md)), but on a much easier set, and the formula is unconfirmed.

Other Zachtronics games tell the same story:

- The one documented automated record is **MAKESPEARE**, a delayed-acceptance hill climber that set a record on one TIS-100 puzzle ([arXiv 1811.10665](https://arxiv.org/abs/1811.10665)).
- **Factorio-SAT** encodes a fixed bounding box as SAT and deepens the size until the formula is satisfiable. It replaced 8 balancers in the community balancer book, one of them 2 tiles shorter than the previous best ([Factorio-SAT](https://github.com/R-O-C-K-E-T/Factorio-SAT), [balancer book thread](https://redlib.ssps.io/r/factorio/comments/u7zv6d/balancer_book_update_spring_2022/i5nbajz/?context=3)).
- Factorio-SAT users report that it stops scaling once the *layout* becomes large ([issue 8](https://www.github.com/R-O-C-K-E-T/Factorio-SAT/issues/8)).
- SpaceChem, Infinifactory, Shenzhen I/O and Exapunks have no published optimisers.

So the field's state of the art is a pattern rather than a system: search the structure outside, solve a short-horizon kernel exactly inside, and verify in an exact simulator.

Human record setters work the same way. They derive a theoretical minimum first: the input rate is one grab per input every 2 cycles, which gives bounds such as 2N + 1 + L. They then hand-build a fixed-period pipeline that meets it ([biggieblog, Conquering the Final Cycle](https://biggieblog.com/conquering-the-final-cycle/)). Every main-campaign cycle record now sits at its theoretical bound. Universal Solvent's 38 took about seven years of hand design ([biggieblog, Universal Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)). The written workflow is rate-first: pick the period from the input and output limits, give every station at most that many instructions, and put two arms on each input ([biggieblog, Combining Rate and Instructions](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/); [Steam guide](https://steamcommunity.com/sharedfiles/filedetails/?id=1246619642)). That workflow is a modulo-scheduling problem done by hand, and nobody has automated it.

## Records are period-first machines, and every runner we tried searches tapes first

Our own measurements show what is missing.

- **The gap is throughput.** Cycles are the largest component of the gap on 31 of 31 solved puzzles. **83.9 % of Δcycles is rate, not latency** ([strategy report](<Opus Magnum optimization strategy.md>)).
- **Records spread the same work over more arms.** They average **2.65 arms against our 1.39**, at the same median of about 44 instructions ([audit notes](<../research_notes/Opus Magnum optimization strategy/project_audit_and_gap.md>)).
- **No record uses one arm.** Across all 224 best-Sum records the minimum is 2, the median is 4, and multi-gripper arms appear in 56 % (same audit).
- **One cycle off the period is worth about 6 Sum**, because cycles ≈ first output + 5 × period ([OPTIMIZATIONS.md](../docs/OPTIMIZATIONS.md)).

Every runner tried so far reaches parallelism only indirectly:

- **Planner** (A\*), **NRPA** and **Width** (BFWS) plan one sequential, mostly one-arm loop and then slide arms earlier ([RESEARCH.md](../../RESEARCH.md)).
- **Evolution** v3 to v6 (MAP-Elites with split, regrip and tighten operators) must discover an extra arm by mutation, and its gains have flattened. Evolution@6 against evolution@5 moved the median gap by 0.7 % ([OPTIMIZATIONS.md](../docs/OPTIMIZATIONS.md)).
- **Pipeline** builds by construction and covers 192 of 224 puzzles. Single atoms travelling take about 77 % of its cycles (same file).
- **The Gumbel AlphaZero network** was stopped on 2026-11-08 by the user. It writes one instruction at a time, and on the rich held-out test it solved 1 of 48 attempts against Pipeline's 45 ([P3.md](../docs/P3.md)).

None of these runners chooses the period and arm count before any tape exists. That is the one structural decision humans make first.

Two ideas in this report sit near verdicts already on file, and they need separating.

**SAT planning** was rejected for encoding a horizon of about 100 steps per layout ([RESEARCH.md](../../RESEARCH.md)). A periodic model has a horizon of one period, and every arm's tape wraps modulo P, so the old reason does not apply.

**Cyclic hoist scheduling** was noted as "promising later for tightening a plan's schedule". It was never built, and it was framed only as a polish for plans that already exist. Here it becomes the core engine and runs before any tape exists.

One correction to the research notes matters for sizing. The scheduling note assumes record periods of 4 to 10. Our parsed best-Sum records have a **median tape period of 21 on supported puzzles, with 103 of 136 at 48 or less** ([audit notes](<../research_notes/Opus Magnum optimization strategy/project_audit_and_gap.md>)). Models will be 2 to 5 times larger than the notes estimate. They are still small by solver standards.

## Exact cyclic schedulers prove optimal periods on larger problems in minutes

Three fields have mature exact methods for this kind of problem.

**Compiler modulo scheduling** fixes an initiation interval (II, the period) at the lower bound MII = max(ResMII, RecMII) and solves one exact problem per candidate, raising II on failure ([Cornell lecture](https://www.csl.cornell.edu/courses/ece6775/pdf/lecture13.pdf)).

- The ILP scheduler Moovac proved optimal IIs for **179 of 188 loops in under 16 minutes in total**. Its loops had a median of 54 operations and a maximum of 2,654 ([Oppermann et al. 2019](https://www.esa.informatik.tu-darmstadt.de/assets/publications/materials/2019/2019_TRETS_JO.pdf)).
- Its authors found that trying II = bound, bound + 1, … in turn worked best, because most optimal IIs sit at or near the bound.
- SAT-based scheduling reportedly beats ILP: BLOOP proved 99 % of the same benchmarks throughput-optimal ([Uni Kassel](https://www.uni-kassel.de/eecs/digitech/news-digitaltechnik); news item, paper not read).
- SAT-MapIt places and schedules operations on a 2-D grid of processing elements together. That is the closest published analogue to arms on a hex grid ([arXiv 2512.02875](https://arxiv.org/abs/2512.02875v1)).

**Robot-cell (hoist) scheduling** is the industrial version of the same problem.

- OR-Tools CP-SAT **solves every benchmark and random single-hoist instance with up to 24 tanks to optimality** within a 10-minute limit ([Horváth 2026](https://arxiv.org/html/2603.24316v1)).
- Helmberg et al. use exactly the decomposition proposed here: fix each robot's operation sequence and paths, then binary-search the common cycle time with periodic-event feasibility checks so robots never collide ([INFORMS JoC 2022](https://ideas.repec.org/a/inm/orijoc/v34y2022i2p1291-1304.html)).
- Wessén et al. co-design a dual-arm layout and its schedule in one CP model ([Constraints 2023](https://doi.org/10.1007/s10601-023-09345-4)). Their key lesson concerns collisions: pairwise "blocking" constraints made earlier CP models slow. Treat workspace zones as unit-capacity resources instead.

**Multi-agent path finding** compiles to SAT the same way: raise the makespan until the formula is satisfiable ([Surynek et al., JAIR 2022](https://jair.org/index.php/jair/article/download/13318/26769/29662)). Lazy schemes such as SMT-CBS add a collision constraint only when one is found ([ar5iv 1812.10851](https://ar5iv.labs.arxiv.org/html/1812.10851)). That is the counterexample loop this design needs.

### How the problem maps onto Opus Magnum

| Modulo-scheduling term | Opus Magnum meaning |
|---|---|
| Resource row of the reservation table | One arm. Its tape is literally a row of length P |
| Operation | One transfer: grab, a fixed motion, drop |
| Iteration | One product |
| Backedge | State carried into the next period: the arm returns to its start pose, and atoms wait on a hand-off cell |

The objective is lexicographic: P first, then the latency to the first output. That is the right order for Sum.

My size estimate is unmeasured. At 6 arms and P = 8 the model has about 10^4 Booleans and 10^4 to 10^5 clauses. At the record median of P = 21 it is roughly 3 times that. Both are small for CDCL and CP-SAT solvers.

**PESPlib**, the railway timetabling benchmark set, remains unsolved. That is not a warning sign here: its instances have thousands of events, while an Opus Magnum period has tens ([PESPlib](https://timpasslib.aalto.fi/pesplib.html)).

**No SAT, CP or MIP work on Opus Magnum or any Zachtronics game turned up.** We would write the encoding from scratch.

## The recommended runner is `modulo@1`, a five-level period-first solver

`modulo@1` registers in `make_solver` (`om-core/src/solvers/mod.rs`) next to `planner`, `evolution`, `width` and `pipeline`, and returns machines through the usual `Solver` interface.

| Level | Job | Method and source | Runs on | Reuses |
|---|---|---|---|---|
| **M0 Bound** | Lower bounds on period and latency, in microseconds | ResMII analogues: 2 cycles per grab per input source, glyph occupancy, ⌈handling instructions / k⌉ per arm. RecMII through hand-off loops and input respawn. Latency 2N + 1 + L | CPU, any thread | `rate_floor` in `evo3.rs`, recipe from `pipeline::analysis` |
| **M1 Plan** | Choose a decomposition that minimises bottleneck load, not total work | Recipe ILP (OpusSolver-style) plus an AND/OR graph of product sub-molecules ([Homem de Mello & Sanderson](https://www.ri.cmu.edu/?p=15273)), kept bricks included. Output: a precedence graph of transfers | CPU | `pipeline.rs` recipe, `reactions`, `embed` |
| **M2 Topology** | Pick k arms and their types (arm1, arm2, arm3, arm6, track), seat arms and glyphs, and assign transfers to arms | Robotic line balancing RALBP-2, solved by beam search ([Borba et al. 2018](https://riunet.upv.es/bitstream/10251/120233/9/borba2018_Autor.pdf)). Seats come from station patterns mined from non-held-out records, canonicalised by rotation and translation. Candidates are ranked and pruned by the M0 bound | CPU, 2 to 4 threads | `layout.rs` reach anchoring, `files.rs` record parser, Pipeline's layouts |
| **M3 Schedule** | Exact tapes for one topology at P = P_lb, P_lb + 1, … | Level A: hoist/PESP timing with fixed transfer sequences and integer start times mod P. Level B: time-indexed pose Booleans per (arm, tick mod P). Collisions use precomputed sweep-occupancy tables in "at most one occupant per (cell, tick, sub-step)" form ([Wessén 2023](https://doi.org/10.1007/s10601-023-09345-4)). A counterexample loop decodes tapes, runs the Rust simulator and adds a nogood for the first violation | CPU, about 20 threads, one single-threaded solve per topology | `sim::compile` and `evaluate` as verifier and sweep-table source; Pipeline's `place(pose)` BFS gives transfer durations for Level A |
| **M4 Finish** | Start-up transient, latency, cost, gate | Phase offsets become leading blanks (they delay only the first loop). The transient is verified from the empty board in the Rust simulator | CPU | Evolution's `tighten`, `phase`, `regrip` and `Polisher`; omsim gate; best machine handed to `evolution@6` as a seed |

**M3 is new; the rest assembles parts we already have.** It needs one new dependency: OR-Tools CP-SAT, or an incremental SAT solver such as CaDiCaL or Kissat, since models this small may rebuild faster than CP-SAT's hint-based warm starts. Prototype in Python through the existing `om-py` bindings, as Horváth used Python with OR-Tools 9.14. Move to a Rust binding only after test 3 passes.

**Sizing must use our simulator's collision rule exactly.** RESEARCH.md documents continuous sub-steps with an atom radius of 29 and an arm-base radius of 20 at hex spacing 82, with smaller steps for long swings. The occupancy tables must come from that same code. Our simulator reproduces 99.0 % of 20,923 records exactly ([OPTIMIZATIONS.md](../docs/OPTIMIZATIONS.md)), but any new machine kind still needs omsim. omsim once rejected 25 of 25 first polymer machines that our simulator accepted.

**Repeating patterns** come from multi-degree cycles: P' = m·P with m products required. That covers the "period 4 that is really period 20" track-loop designs, but it is an extension, not the first target.

**Throughput.** I expect M3 to cost milliseconds to seconds per topology, so 20 threads would screen thousands of topologies per puzzle per hour. This is an estimate until test 2 measures it. It is slower per call than one simulation, but each call replaces an entire tape search.

### What the ML side gets

The ML side gets a shorter, better-posed job: **propose topologies, not instructions**. A topology is a few dozen decisions, against tens of thousands of instruction decisions per rich puzzle under AlphaZero ([P3.md](../docs/P3.md)). Every solve labels its topology with an exact optimal P or "infeasible at P".

That gives clean supervised targets with no long-horizon credit assignment. It is the neural-LNS and DeepCubeA pattern of batched learned scoring around a conventional search ([Song et al. 2020](https://arxiv.org/abs/2004.00422v2); [BWAS slides](https://cse.sc.edu/%7Eforesta/assets/files/GPUAStar_slides.pdf)).

The existing token transformer and P3 pointer head can point at candidate seats. A smaller model of 0.1 to 1M parameters would serve batch scoring on one 4090.

Parity holds by construction: both sides call the same M0 bounds and the same M3 scheduler, and the network only reorders M2's candidates. Training waits until test 5 passes.

## Six tests, cheapest first, each with a stop rule

At about 0.50 per machine-hour, tests 1 to 4 cost under 5 machine-hours together. Each one gates the next.

| # | Test | Cost | Pass | Fail means |
|---:|---|---|---|---|
| 1 | **Corpus census.** Parse non-held-out best-Sum looping records. Measure k, tape period P, products per period and per-arm busy fraction, and compare P with the M0 bound | Half a day of code, about 1 machine-hour | The bound is within 25 % of the record P on at least half the supported records, **and** the estimated Level B size stays under 10^5 Booleans on at least 70 % | Weak bound: keep M3, drop M0 pruning. Large models: limit `modulo@1` to the subset that fits |
| 2 | **One puzzle by hand.** Face Powder, whose record uses two arm1 at period 6 ([RESEARCH.md](../../RESEARCH.md)). Give it the record layout and solve Level B | 1 to 2 days, minutes of machine time | Finds a period of 6 or better in under 1 s, and Rust simulator and omsim agree on cost, cycles and area | The model disagrees with the simulator after 20 counterexample rounds, or exceeds 10^6 clauses: stop the approach |
| 3 | **Record reproduction.** 30 records our simulator reproduces, k from 2 to 6. Keep the layout, erase the tapes; run Level A with the record's transfer split, then Level B with the layout only | 2 to 3 days, under 1 machine-hour | Level B recovers a period ≤ the record's on **at least 20 of 30**, omsim-confirmed, at a median of 10 s single-threaded or less | Under 10 of 30: record tricks such as wands and multigrab fall outside the model. Go to the runner-up |
| 4 | **Reschedule our own machines.** M3 and M4 alone on the stored best machines (Pipeline, Evolution, Width), same layouts | 1 day, about 2 machine-hours | Median Sum falls at least 10 % against the current best at equal wall time, with no omsim rejection | The topology, not timing, carries our gap. Test 5 decides alone |
| 5 | **Full `modulo@1`.** M2 topology search at 300 s on held-out leaderboard puzzles plus the 48 rich held-out puzzles, against the best existing runner chain | 1 to 2 weeks of code, about 3 to 6 machine-hours | Wins at least 60 % head to head **and** median Sum at most 5 × record on puzzles it solves (now 11 to 15 ×) | Under the project's 15 % bar: stop, keep M3 as a tightening pass |
| 6 | **ML proposer.** Train on test 5 logs (topology to exact P or infeasible); check offline before wiring in | Days plus GPU hours | Top-10 recall of the best topology at least 80 %, and the same Sum in a third of the time | Keep the classical M2 ranking |

Test 4 has value even if test 5 fails: it delivers the tightening pass the hoist verdict asked for.

## Costs, risks and the runner-up options

**Cost.** Building through test 5 is about three weeks of engineering. Machine time is roughly 10 to 15 machine-hours, or 5 to 8 at 0.50 per hour. The GPUs are unused until test 6, so nothing is spent on them unless the classical runner succeeds.

**Risks, roughly in order of severity:**

1. **The topology half has no exact method.** If M2 cannot find record-like topologies, M3 only polishes. Test 3 separates this risk from M3's own, and test 5 measures it directly.
2. **Coupled hand-offs and record tricks.** Records share cells and glyphs tightly, and use wands, multigrab across a debond and track rivers ([biggieblog](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/)). These can break the "one transfer, one arm" abstraction of Level A. Level B covers some of them, because it schedules raw instructions.
3. **Collision fidelity.** Sweep tables must match the simulator to the sub-step, and the start-up transient from an empty board can fail where the steady state works. Glyphs fire on partial molecules during start-up. Both are caught by the counterexample loop and the omsim gate, at some cost in solver rounds.
4. **Feasibility may not be monotone in P.** Inputs respawn as soon as their cell clears, and a waiting arm can block a sweep. Use a linear ascent from P_lb, not binary search.
5. **Coverage limits.** About 10 % of best-Sum records never reach a steady state, and at least 28 of 136 use the wheel or `glyph-marker`, which our simulator cannot run. Those stay with Pipeline and Evolution.
6. **Area is invisible to balancing.** M4 must still compact the layout, though area is only 4.8 % of the gap.

**What the evidence does not show.** No published source shows a hierarchy like this reaching record-level Sum in any Zachtronics game. The encoding sizes and solve times above are estimates. The support is analogy, but close analogy: modulo scheduling, robot cells and Factorio-SAT all show exact solvers handling problems of this shape.

| Option | Why it ranks here | Cheapest test |
|---|---|---|
| **Runner-up 1: LLM-guided program evolution** (AlphaEvolve, FunSearch). An LLM edits a `make_machine(puzzle)` generator, or an X-evolve-style template whose integers the existing search fills, scored by the Rust simulator in a cascade ending at omsim | Genuinely new here, with the strongest direct Opus Magnum evidence: frontier agents reach about 0.63 to 0.77 efficiency on campaign puzzles ([BenchmarkList](https://benchmarklist.com/benchmarks/opus_magnum_bench/)). Against it: small models solve 3 to 6 of 36; a plain (1+1) hill climber matches FunSearch, EoH and ReEvo on most problems ([arXiv 2407.10873](https://arxiv.org/html/2407.10873)); evolved heuristics often fail to generalise ([arXiv 2501.11411](https://arxiv.org/abs/2501.11411)); reward hacking is documented ([arXiv 2608.14555](https://arxiv.org/pdf/2608.14555)); and it spends API money or both GPUs (a 32B model gives about 25k samples a day on 2 × 4090, by unverified vendor figures) | A frontier agent on 10 of our puzzles through a REPL over the Rust simulator, Sum against records. It also fits as M2's proposer later |
| **Runner-up 2: library-first hierarchy** without exact scheduling. Mine station patterns with Stitch ([POPL 2023](https://ar5iv.labs.arxiv.org/html/2211.16605)), balance, then fill each station by sketching ([Solar-Lezama](https://www2.eecs.berkeley.edu/Pubs/TechRpts/2008/EECS-2008-177.pdf)) | DreamCoder's library plus search went from at most 60 % to nearly 100 % of held-out tasks in structure-building domains ([Ellis et al.](https://people.csail.mit.edu/asolar/papers/EllisWNSMHCST21.pdf)). Its balancing and mining parts are already inside M1 and M2, and without M3 the stations' timing is left to search again | Corpus test 1, plus counting how often canonical stations repeat |
| **Add-ons, not new runners:** neural LNS with a learned destroy step, CPU parallel tempering, MAKESPEARE-style delayed acceptance | The LNS loop is already in Width and Evolution, and the learned selector is incremental ([Wu et al. 2021](https://arxiv.org/pdf/2111.03466.pdf)). Parallel tempering and delayed acceptance are cheap Evolution variants | One machine-hour each against `evolution@6` |
| **Rejected:** JAX or CUDA simulator port, GPU metaheuristics, GFlowNets, Bayesian optimisation | GPU simulator speedups are measured against Python; the slowest Pgx game manages about 10^5 steps/s per A100, roughly what 24 Rust cores already do ([Pgx](https://arxiv.org/html/2303.17503v4)). GPU evolutionary algorithms gain little on irregular, branchy fitness ([arXiv 2601.18446](https://arxiv.org/html/2601.18446v2)). Classical GAs often beat GFlowNets on sample efficiency ([arXiv 2402.05961](https://arxiv.org/pdf/2402.05961v2.pdf)) | None |

## Conclusion

The research changes where the effort belongs. The project has spent its search budget on the large half of the problem, layouts times tapes, with a sparse signal, and handed the small, exactly solvable half (the timing) to mutation and sliding. Records show that the arm count and period are decided before any tape exists. Operations research has proven, mature solvers for the timing half once that decision is fixed. `modulo@1` swaps the roles: search only proposes a topology, and the solver proves the best period for it, or proves that none exists below a bound. That is also the most useful thing to hand the ML side: a short decision with an exact label, instead of a ten-thousand-step episode.

The decision is cheap to make. If test 3 cannot recover record periods from record layouts, the approach is dead within a week, at almost no machine cost, and LLM-guided evolution is next. If it can, the remaining question is whether topology search finds those layouts on its own. That is a narrower and better-posed question than any runner so far has had to answer.
