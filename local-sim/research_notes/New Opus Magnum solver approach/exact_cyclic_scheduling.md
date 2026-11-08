# Exact cyclic scheduling (CP-SAT / MIP / SAT / modulo scheduling) as a new Opus Magnum solver

Research date: 2026-11-08. Scope: is the plan "pick a machine topology (stations + arms + which arm does which transfer), then solve the periodic schedule exactly with collisions as constraints, minimizing the period" state of the art, can it be done, and how would we encode it?

Summary verdict, labelled as inference: the decomposition is state of the art in industrial robot-cell scheduling. It solves Opus Magnum's scheduling half, which is small. The other half, choosing the topology, has no exact method and has to come from an outer search or the ML model. Every published benchmark below is much larger than an Opus Magnum record machine (3-6 arms, period 4-10). No existing SAT/CP work on Opus Magnum or other Zachtronics games turned up.

## Q1. Modulo scheduling (Rau's IMS, Lam, ILP/SAT formulations): how is the initiation interval minimized, and how does it map to arms and transfers?

### Takeaway
Exact modulo schedulers fix one candidate II at a time and try II = lower bound, lower bound + 1, and so on, solving one exact feasibility problem per II. Only after that do they minimize schedule length. Opus Magnum has the same two goals: the period P plays the role of II and the latency to the first output plays the role of schedule length. Its arms map onto resources that hold one operation per modulo slot.

### Cited Findings
- Lam and Rau laid most of the groundwork for modulo scheduling heuristics — [Oppermann et al. 2019, TRETS 12(2)](https://www.esa.informatik.tu-darmstadt.de/assets/publications/materials/2019/2019_TRETS_JO.pdf). Rau's paper is "Iterative Modulo Scheduling: An Algorithm for Software Pipelining Loops", MICRO-27, 1994, pp. 63-74, DOI 10.1109/MICRO.1994.717412 — [IEEE record](https://search.isc.ac/inventory/49/3375214.htm); [abstract](https://american.cs.ucdavis.edu/Micro27/html/abst7.html).
- The problem has two criteria: minimize the II (the number of time steps between starts of successive iterations), then minimize schedule length — [Oppermann 2019](https://www.esa.informatik.tu-darmstadt.de/assets/publications/materials/2019/2019_TRETS_JO.pdf).
- Lower bounds:
  - RecMII is the optimum of a small ILP, min λ s.t. t_i + δ_ij ≤ t_j + β_ij·λ for every edge, where β_ij is the iteration distance of a backedge. Without resources it is a cyclic scheduling problem that can be solved in polynomial time.
  - ResMII = max over resource types k of ⌈|L_k| / a_k⌉, by the pigeonhole principle: λ slots × a_k instances must hold every operation that uses k.
  - Source: [Oppermann 2019](https://www.esa.informatik.tu-darmstadt.de/assets/publications/materials/2019/2019_TRETS_JO.pdf).
- The modulo reservation table (MRT) has one row per resource instance and one column per congruence class mod II, and each cell holds at most one operation.
  - Moovac writes t_i = y_i·λ + m_i, with m_i ∈ [0, λ−1] and an instance index r_i ∈ [0, a_k−1].
  - It forbids MRT clashes with r_i ≠ r_j ∨ m_i ≠ m_j, linearized with pairwise "overlap" binaries ε_ij and μ_ij: ε_ij + ε_ji + μ_ij + μ_ji ≥ 1. The candidate II serves as big-M.
  - Source: [Oppermann 2019](https://www.esa.informatik.tu-darmstadt.de/assets/publications/materials/2019/2019_TRETS_JO.pdf).
- Moovac can put II minimization inside one ILP. The authors still found that trying λ⊥, λ⊥+1, … in ascending order (up to 23 candidates) was "the most viable approach" on their test set, where most best-known IIs lie at or near the lower bound — [Oppermann 2019](https://www.esa.informatik.tu-darmstadt.de/assets/publications/materials/2019/2019_TRETS_JO.pdf).
- Moovac instance sizes and results (Oppermann 2019):
  - 188 distinct loops from the CHStone and MachSuite suites.
  - Operations per loop: min 19, median 54, mean 125, max 2654.
  - Resource-limited operations: median 4, max 221. Forward edges: median 81, max 6752. Backedges: median 4, max 1222.
  - Run with Gurobi 8.0 on up to 8 threads per scheduler, on 2×12-core Xeon E5-2680 v3 machines.
  - Fastest configuration: under 16 minutes accumulated runtime for all 188 loops, with proven optimal IIs for 179 of them.
  - Time limits per candidate II of 1, 5, 15 and 60 minutes were studied.
  - Source: [Oppermann 2019](https://www.esa.informatik.tu-darmstadt.de/assets/publications/materials/2019/2019_TRETS_JO.pdf).
- Before Moovac, the time-indexed formulation of Eichenberger and Davidson was the common exact reference. It counts operations per congruence class with time-indexed binaries — [Oppermann 2019](https://www.esa.informatik.tu-darmstadt.de/assets/publications/materials/2019/2019_TRETS_JO.pdf).
- SAT beats ILP for modulo scheduling. Fiege and Zipf (ACM TRETS 2023, "BLOOP") report out-performing state-of-the-art ILP schedulers for latency-optimal modulo scheduling with both integer and rational IIs. They report 99% of CHStone/MachSuite solutions proven throughput-optimal with a 10-minute timeout per candidate II. This comes from a university news page; I did not read the paper — [Uni Kassel Digitaltechnik news](https://www.uni-kassel.de/eecs/digitech/news-digitaltechnik).
- Rational-II modulo scheduling (an ILP for a fixed rational II, i.e. M iterations every N steps) is in [Sittel, Fiege, Wickerson, Zipf, TCAD 2021](https://www.cl.cam.ac.uk/~jpw48/papers/rationalII_TCAD21.pdf). Search snippets say it is slower than integer II, so heuristics are needed.
- Spatial and temporal modulo scheduling on a grid. SAT-MapIt (Tirelli, Ferretti, Pozzi; DATE 2023, arXiv 2025) uses SAT to place and modulo-schedule a loop's operations on a 2D grid of processing elements in a CGRA. It reports better results than state-of-the-art mappers in 47.72% of benchmarks — [arXiv 2512.02875](https://arxiv.org/abs/2512.02875v1); [DATE 2023 PDF](https://past.date-conference.com/proceedings-archive/2023/DATA/165.pdf).

### Inferences
- Mapping to Opus Magnum:
  - Operation = one transfer (grab at cell X, a fixed rotate/extend/track sequence, drop at Y), or a single instruction.
  - Resource instance = one arm. An arm executes exactly one instruction per tick, so its tape is literally an MRT row of length P.
  - Iteration = one product, counting the inputs consumed per period.
  - Backedges = state that carries over to the next period: the arm must return to its start pose, and atoms left on a glyph or hand-off cell are picked up next period (distance β = 1).
  - The bi-criteria objective matches the score: Sum ≈ cost + area + latency + 5·P. P is the dominant term once the topology is fixed, so the order "P first, then latency" is right.
- The ResMII analog gives a cheap pruning bound for a proposed topology before any solving: P ≥ max over arms of (sum of minimal tick costs of that arm's transfers, including the return to start).
  - The RecMII analog is the cycle through hand-off cells: if arm A drops at H and arm B must clear H before A drops again, P ≥ the latency around that loop.
  - Input respawn (the input refills only once its cell is clear) is another recurrence.
  - These bounds let an outer search or ML proposer reject topologies in microseconds.
- Opus Magnum periods (4-10) and transfer counts (on the order of 5-30 per period) sit at or below the *minimum* of the Moovac benchmark (19 operations). An exact solve per candidate topology should therefore take milliseconds to seconds, not minutes.
- The CGRA mapping problem (SAT-MapIt) is the closest structural analog in the literature to "place and schedule on a grid with modulo time". Its encoding — Booleans for "operation o on PE p at slot t mod II" plus routing constraints between neighbours — carries over to "arm a in pose s at tick t mod P".

### Gaps
- Swing modulo scheduling (Llosa et al., 1996) was not retrieved, and I have no cited details on its ordering heuristic or results.
- I did not get Rau's budget-ratio parameter or the quantitative results of IMS.
- I found no published use of OR-Tools CP-SAT for modulo scheduling, and no CP-SAT vs ILP vs SAT comparison on modulo-scheduling benchmarks.

## Q2. Cyclic hoist and robotic cell scheduling: formulations, solvers, instance sizes solved optimally, results from 2015 to 2026, and CP-SAT performance

### Takeaway
Single-hoist cyclic scheduling is solved to optimality quickly by OR-Tools CP-SAT: all benchmark instances, and random instances with up to 24 tanks, under a 10-minute limit (Horváth, arXiv, March 2026). Multi-robot cyclic cells with collision avoidance are handled by MIP or CP. The closest published match to our plan is Helmberg et al. 2022 (fixed robot sequences, minimize common cycle time under collision constraints, via binary search over the period with PESP feasibility checks). The literature also warns that naive pairwise collision ("blocking") constraints make CP models perform badly.

### Cited Findings
- **Horváth 2026 (arXiv 2603.24316, submitted 25 March 2026), "A unified modeling framework and improved formulations for single-hoist cyclic scheduling":**
  - Problem: tanks 0..N+1, with load at 0 and unload at N+1. Soak windows [L_i, U_i], no-wait, fixed move durations d_i, and symmetric empty travel times that satisfy the triangle inequality.
  - Variables: move start times t_i, cycle time C, ordering binaries y_ij, and z_i for the latest move.
  - Cycle constraint: C ≥ t_i + d_i + e_{i+1,0}. Travel and soak constraints are big-M linearizations on y_ij.
  - Extensions: multifunction tanks, multi-capacity tanks, multi-degree cycles, multiple part types.
  - Source: [arXiv HTML](https://arxiv.org/html/2603.24316v1).
- Same paper, experiments:
  - Implemented in Python 3.13 with OR-Tools 9.14. CP models solved with CP-SAT, MIP models with Gurobi 12.0.3.
  - Hardware: 16 single-threaded 2.1 GHz Xeon Cascade Lake cores. Time limit 10 minutes.
  - Random instances: n ∈ {14, 19, 24} tanks, 10 instances per (n, μ) pair, 90 in total.
  - The CP formulation "solves all considered instances to optimality within short running times".
  - Single-thread MIP geometric-mean runtimes: 3.5 to 8.8 seconds depending on formulation. The best MIP (Imp2) has a 0.07% mean gap.
  - Source: [arXiv HTML](https://arxiv.org/html/2603.24316v1).
- Same paper, corrected optima: published optimal cycle times disagree across papers. Corrected values include PU 521 (not the 580 of Phillips and Unger 1976), BO1 281.9/333.2 (dissociated/associated loading), Ligne 2 712 (vs 722 reported by Liu et al. 2025), and Zn 1743.4. Code and instances are at [github.com/hmarko89/CyclicHoistScheduling](https://github.com/hmarko89/CyclicHoistScheduling) — [arXiv HTML](https://arxiv.org/html/2603.24316v1).
- **Wallace and Yorke-Smith, "A new constraint programming model and solving for the cyclic hoist scheduling problem", Constraints 25(3-4):319-337, 2020:**
  - A simpler, generic CP model in MiniZinc "outperforms the state of the art".
  - Combining integer programming with lazy clause generation on multiple cores could beat either approach alone.
  - Model and benchmarks are at DOI 10.4121/12912413.
  - Source: [TU Delft portal](https://research.tudelft.nl/en/publications/a-new-constraint-programming-model-and-solving-for-the-cyclic-hoi).
- **Multi-hoist history:**
  - Phillips and Unger (1976) gave the first single-hoist MIP.
  - Leung et al. (Operations Research, 2004) gave the first MIP for minimum-time cycles with multiple hoists, with valid inequalities — [INFORMS](https://pubsonline.informs.org/doi/fpi/10.1287/opre.1040.0144).
  - Che et al. (IEEE TASE 2014) improved the multi-hoist MIP by letting loaded moves cross the cycle boundary, so the result is globally optimal.
  - Leung and Levner (ORL 2006) compute the minimum number of hoists for every cycle time.
  - Laajili et al. built a collision-free MIP for cyclic multi-hoist problems.
  - Sources: [ELTE report](https://math-projects.elte.hu/media/works/541/report/Hoist_Scheduling_Problem_report_2.pdf); [NWPU record](https://pure.nwpu.edu.cn/en/publications/an-improved-mixed-integer-programming-approach-for-multi-hoist-cy/); [BIU record](https://cris.biu.ac.il/en/publications/an-efficient-algorithm-for-multi-hoist-cyclic-scheduling-with-fix/); [i-cirena](https://i-cirena.ubfc.fr/node/7612).
- A student report notes that restricting evasion manoeuvres does not raise the optimal cycle time on most literature instances. It mentions a "black oxide 1" benchmark with 4 hoists — [ELTE report](https://math-projects.elte.hu/media/works/541/report/Hoist_Scheduling_Problem_report_2.pdf).
- **Helmberg, Hofmann, Wenzel, "Periodic Event Scheduling for Automated Production Systems", INFORMS J. Computing 34(2):1291-1304, 2022:**
  - Input: each robot's operation sequence and movement paths are fixed, along with some precedences between robots.
  - Task: choose start times inside one common cycle so that robots sharing workspace never collide, minimizing the cycle time.
  - Method: binary search on the cycle time. Each feasibility check is an iso-periodic event scheduling problem (IPESP), solved as an IP with bounded periodic tension variables.
  - The binary search is valid because robots may wait arbitrarily long at waiting points. This also avoids bilinear MIP terms.
  - IPESP is NP-complete in general, but real plant designs are answered "in reasonable time". Instance sizes are not given in the abstract.
  - Source: [IDEAS/RePEc](https://ideas.repec.org/a/inm/orijoc/v34y2022i2p1291-1304.html).
- **Wessén, Carlsson, Schulte, Flener, Pecora, Matskin, "A constraint programming model for the scheduling and workspace layout design of a dual-arm multi-tool assembly robot", Constraints 28(2):71-104, 2023:**
  - MiniZinc CP model combining scheduling and routing with *variable task locations*, i.e. layout is co-designed.
  - Target: the ABB YuMi dual-arm robot. The paper evaluates redundant constraints and several ways to prevent arm-arm collisions.
  - According to search snippets of the article, earlier CP work did badly because of the many collision ("blocking") constraints. This paper instead splits the workspace into zones and schedules the zones' use as resources.
  - Sources: [DBLP](https://dblp.dagstuhl.de/rec/journals/constraints/WessenC0FPM23.html); [record](https://ersearch2.cvtisr.sk/vufind/SummonRecord/FETCH-LOGICAL-c512t-8e7b80e3135763b8442884b14f4f0d01eae661caffa15d4dcf4e58384f4dca683); [Springer DOI](https://doi.org/10.1007/s10601-023-09345-4).
- **Robotic flow-shop cells:**
  - The Dawande, Geismar, Sethi and Sriskandarajah survey (J. Scheduling 2005) and book *Throughput Optimization in Robotic Cells* (Springer 2007) cover cyclic production, dual-gripper robots, parallel machines and multi-robot cells — [MaRDI](https://portal.mardi4nfdi.de/wiki/Publication:880509); [book](https://ebooks.mpdl.mpg.de/ebooks/Record/EB000355839).
  - Elmi and Topaloglu (2017) give a MILP for cyclic flow-shop robotic cells with multiple robots — [search result summary](https://optimization-online.org/wp-content/uploads/2017/01/5828.pdf).
  - Levner et al. survey the complexity of cyclic robotic flow-shop scheduling — [survey PDF](https://orbi.uliege.be/bitstream/2268/202444/1/SurvLevner.pdf).
- **PESP:**
  - Feasibility is NP-complete even for a fixed period T ≥ 3 (Odijk 1994), and even at treewidth 2.
  - PESPlib has 20 railway and bus instances (e.g. R1L1: 3,664 events and 6,386 activities), and none has been solved to optimality.
  - Best methods combine MIP, the modulo network simplex, SAT and max-cut heuristics (concurrent solver from ZIB).
  - Sources: [PESPlib](https://timpasslib.aalto.fi/pesplib.html); [ZIB concurrent PESP](https://opus4.kobv.de/opus4-zib/frontdoor/index/index/docId/7190); [Lindner ATMOS'19 talk](https://www.zib.de/userpage/lindner/atmos-19-talk.pdf).

### Inferences
- The proposed decomposition is exactly the industrial pattern: the layout and robot paths are chosen first, then exact periodic timing minimizes cycle time (Helmberg 2022). Wessén 2023 goes further and puts layout and scheduling into one CP model for 2 arms. So the plan is current practice, not a speculative idea. Its novelty for us lies in applying it to Opus Magnum and in pairing it with an ML topology proposer.
- Helmberg's "binary search on the period" needs feasibility to be monotone in P. In Opus Magnum an arm can always wait, but glyphs fire on whatever sits on them each tick, inputs respawn as soon as their cell clears, and a waiting arm can block a sweep. So monotonicity is plausible but not guaranteed. A linear ascent P = P_lb, P_lb+1, … (as in Moovac) is safer and cheap because P ≤ ~15.
- Hoist and robot-cell schedulers abstract each move as a duration plus a travel time. Opus Magnum is discrete (ticks), so the formulation becomes simpler: time-indexed Booleans over P ≤ 10 ticks are tiny. Big-M continuous formulations are not needed.
- The 2023 zone result is the most relevant lesson for encoding collisions. Do not post O(n²·P²) pairwise blocking constraints. Instead, make each hex cell (or swept arc segment) a unit-capacity resource per tick, and have each (arm, tick, instruction) occupy the cells it sweeps — an "at most one per cell per tick" constraint.
- PESPlib being unsolved is not a warning for us: those networks have thousands of events, while an Opus Magnum period has on the order of tens.

### Gaps
- I did not get the multi-thread results or the largest-n solve times from the Horváth paper (the text past offset 200,000 was not read).
- I have no instance sizes or solve times for Helmberg 2022 or Wessén 2023 beyond the abstracts, because the Springer full text was behind a redirect.
- The Crama and Kats survey was not retrieved.
- The complexity of 1-unit cycles with multiple robots (Drobouchevitch, Sethi, Sriskandarajah, EJOR 2006) was not retrieved.

## Q3. CP-SAT and SAT for spatial plus temporal grid problems (collision avoidance, MAPF, compiling puzzle games like Factorio, Shapez or Zachtronics)

### Takeaway
SAT/CP compilation is mature for MAPF: time-expanded graphs, with the makespan raised until the formula is satisfiable. For Factorio it works but scales poorly when *layout* is part of the encoding. I found no published CP-SAT benchmark for MAPF or robot collision avoidance. Encodings stay small when the horizon is short. A periodic Opus Magnum encoding has horizon P (4-10), not the ~100-step one-arm horizon that got SAT planning rejected earlier.

### Cited Findings
- **SAT for MAPF (Surynek et al.):**
  - Encode a time-expanded graph and try makespans 0, 1, 2, … until satisfiable, which gives the optimal makespan.
  - Sum-of-costs is handled with cardinality constraints. MDD-SAT uses an SOC lower bound and a makespan upper bound to keep the variable count down.
  - On 32×32 grids MDD-SAT solved more instances, with more agents, than ICTS or ICBS.
  - Sources: [JAIR 2022, "Migrating techniques from search-based MAPF solvers to SAT"](https://jair.org/index.php/jair/article/download/13318/26769/29662); [AAMAS 2016](https://ifaamas.csc.liv.ac.uk/Proceedings/aamas2016/pdfs/p1435.pdf); [ECAI 2016](https://ebooks.iospress.nl/pdf/doi/10.3233/978-1-61499-672-9-810).
- A pure SAT MAPF model does very well on small, highly occupied graphs but struggles on larger graphs. This motivated lazy and CBS-hybrid compilation such as SMT-CBS, which adds collision constraints only when they are violated — [SoCS MIP vs SAT comparison](https://ojs.aaai.org/index.php/SOCS/article/view/18584); [IJCAI 2022 survey on MAPF compilation](https://www.ijcai.org/proceedings/2022/0783); [ar5iv 1812.10851](https://ar5iv.labs.arxiv.org/html/1812.10851).
- **Factorio-SAT (R-O-C-K-E-T, GitHub):**
  - Synthesizes belt-balancer layouts. Each tile has Boolean variables for input direction, output direction, underground state, splitter side, splitter id and "colour".
  - Constraints include "belts don't intersect" and colour consistency along a belt.
  - A solver either finds a layout or proves none exists.
  - Users report scaling problems, e.g. "couldn't even generate a blueprint for a single network because it was taking too long".
  - Sources: [repo](https://github.com/R-O-C-K-E-T/Factorio-SAT); [issue 8](https://www.github.com/R-O-C-K-E-T/Factorio-SAT/issues/8); [issue 14](https://www.github.com/R-O-C-K-E-T/Factorio-SAT/issues/14); [Reddit balancer-book thread](https://redlib.ssps.io/r/factorio/comments/u7zv6d/balancer_book_update_spring_2022/i5nbajz/?context=3).
- VeriFactory uses z3 (SMT) only to *verify* balancers, not to synthesize them — [ecosyste.ms entry](https://awesome.ecosyste.ms/projects/github.com%2Falegnani%2Fverifactory).
- The DMS* multi-agent combinatorial path-finding work used Google OR-Tools as a sub-solver. CP-SAT was also found competitive on the Assignment Problem with Conflicts. Neither result is a MAPF collision benchmark — [DMS* arXiv 2312.06314](https://arxiv.org/pdf/2312.06314); [MAPF survey 2025](https://arxiv.org/pdf/2505.19219).

### Inferences
- **Recommended concrete encoding (Level B, time-indexed cyclic CP-SAT model for one fixed topology and one candidate P):**
  - *Arm state.* For each arm a and tick t ∈ Z_P, a one-hot Boolean x[a,t,s] over poses s = (rotation 0-5, piston extension 1-3, track index). Size: 6 arms × 10 ticks × (6 × 3 × L) states, i.e. a few thousand Booleans.
  - *Instructions.* Booleans u[a,t,i] for i ∈ {R, r, E, e, G, g, P, p, A, a, noop}, plus transition constraints from x[a,t] and u[a,t] to x[a,(t+1) mod P]. The mod-P wrap is the "return to start" backedge, and it comes for free.
  - *Grip.* hold[a,k,t] per gripper k.
  - *Atom presence.* Booleans per cell c and tick t (on board, or held by gripper k of arm a, whose position follows from the pose).
  - *Rules.* Grab requires an atom under the gripper. Drop places it. Glyphs fire on their cells per tick (bonder → bond Booleans, calcification → element change). Input respawns when its cell is clear. Each period, output must receive the product exactly once (or m times, for a rational/multi-degree P).
  - *Collision.* For every (arm, pose, instruction) and every carried-atom shape, precompute in the Rust simulator the set of hex cells and sub-tick sweep samples it occupies. Then post "at most one occupant per (cell, tick, sub-tick sample)", following the zone/resource idea of Wessén 2023, instead of pairwise blocking constraints.
  - *Objective.* With P fixed the model is feasibility only. Lex-minimize latency (first output) as a secondary objective, as in modulo scheduling.
  - This removes both reasons SAT planning was rejected earlier. The horizon is P, not 100. The continuous sweeps become precomputed occupancy tables, which is how hoist models abstract travel into empty-move times.
- **Level A (hoist/PESP-style timing-only model, a cheaper first prototype):**
  - Fix each arm's sequence of transfers (the "which arm does which transfer" part of the topology). Let integer start times t_i ∈ [0, P) mod P be the only decisions, with known durations.
  - Constraints: precedence across hand-off cells (drop before pickup, distance 0 or 1 period); per-arm NoOverlap of interval variables on a circle; collision as forbidden (t_j − t_i) mod P windows from the precomputed sweep tables.
  - This is Helmberg's IPESP almost exactly, and CP-SAT handles it natively: with P fixed, t_i = y_i·P + m_i is linear.
- The Factorio experience suggests not putting the *layout* (arm positions, glyph placement) into the same SAT model at large grid sizes. Keep layout in an outer loop (enumeration, beam search, or an ML policy), or limit it to a few candidate positions per piece, as Wessén does with "variable task locations".
- Multi-period ("multi-degree") cycles, where some machines produce k products per period, are the rational-II analog and are needed for records whose tapes are longer than the single-product bound. Encode them as P' = k·P with k products required.

### Gaps
- I found no published numbers for OR-Tools CP-SAT on MAPF or on periodic multi-robot collision avoidance.
- I found no work on SAT/CP compilation of Shapez or of any Zachtronics game other than the community items in Q5.
- I did not verify in this session the exact rule omsim uses to sample collisions during arm sweeps (how many sub-steps per tick). The occupancy tables depend on it, so read it from our Rust simulator or omsim's source.

## Q4. Encoding sizes, solve times, and combining with a simulator for verification (CEGAR, lazy clause generation)

### Takeaway
Lazy and counterexample-guided constraint generation is standard practice. It is used in MAPF (SMT-CBS, lazy CBS) and in the hoist CP work (lazy clause generation in Chuffed). It is the natural way to keep exact Opus Magnum rules in the Rust simulator and out of the model: solve a relaxed model, simulate, add a nogood for the first violation, re-solve.

### Cited Findings
- **Size anchors:**
  - Hoist: up to 24 tanks solved optimally by CP-SAT within a 10-minute limit, and all literature benchmarks solved — [Horváth 2026](https://arxiv.org/html/2603.24316v1).
  - Moovac: median 54 operations, 179 of 188 loops proven II-optimal within 16 minutes in total — [Oppermann 2019](https://www.esa.informatik.tu-darmstadt.de/assets/publications/materials/2019/2019_TRETS_JO.pdf).
  - BLOOP: 99% throughput-optimal with 10 minutes per candidate II — [Kassel news](https://www.uni-kassel.de/eecs/digitech/news-digitaltechnik).
  - PESPlib: thousands of events, unsolved to optimality — [PESPlib](https://timpasslib.aalto.fi/pesplib.html).
- **Lazy collision handling:**
  - Wallace and Yorke-Smith suggest hybrid IP plus lazy clause generation on multiple cores for hoist scheduling — [TU Delft](https://research.tudelft.nl/en/publications/a-new-constraint-programming-model-and-solving-for-the-cyclic-hoi).
  - SMT-CBS and lazy CBS add MAPF collision constraints lazily, only when found — [ar5iv 1812.10851](https://ar5iv.labs.arxiv.org/html/1812.10851); [SoCS](https://ojs.aaai.org/index.php/SOCS/article/view/18584).
- Our own memory note says omsim rejected 25 of 25 first polymer machines that our simulator accepted (project memory, "check new machine kinds with omsim"). Any exact model has to be checked against omsim, not just against itself.

### Inferences
- **Proposed CEGAR loop:**
  1. The ML model or outer search proposes a topology.
  2. Compute bounds (ResMII/RecMII analogs) and reject if P_lb exceeds the best known.
  3. Build the CP-SAT model for P = P_lb.
  4. Solve on 24 cores. CP-SAT runs portfolio workers in parallel.
  5. Decode the tapes and run the Rust simulator.
  6. On a collision or rule mismatch, extract the minimal conflicting literals (arm a pose s at tick t, plus arm b pose s′ at tick t) and add them as a nogood clause. Re-solve, warm-started with the previous solution as a hint.
  7. If infeasible, set P += 1.
  8. Verify the final answer with omsim.
- From general knowledge, not verified in this session: CP-SAT is not incremental between solves, but accepts solution hints. For tight CEGAR loops, an incremental SAT solver with assumptions (CaDiCaL or Kissat through a Rust binding) may be faster than rebuilding the CP-SAT model each time. With models this small, rebuilding is probably fine.
- **Size estimate for Level B** (6 arms, P = 8, track ≤ 6, ~40 relevant cells, ~10 atoms in flight):
  - Variables: x ≈ 6·8·108 ≈ 5k, u ≈ 6·8·11 ≈ 0.5k, atom/cell presence ≈ 40·8·(#element types) ≈ 1-3k, bonds a few hundred.
  - Total: roughly 10^4 Booleans and 10^4-10^5 clauses, which is small for CDCL/CP-SAT.
  - This is my estimate and has not been measured. It needs a prototype.
- The rule "Whatever feature we add in classic or ML, needs to be implemented on the other side too" fits well:
  - Exact schedules give perfect training targets (topology → optimal P), and the ML policy learns to propose topologies.
  - Conversely, the ResMII/RecMII bounds can be ML features.

### Gaps
- I found no published CEGAR loop between a game simulator and CP-SAT to cite as a precedent.
- I have no measured encoding sizes for any Opus Magnum-like model. A prototype on one record puzzle with a hand-specified topology is the cheapest test.

## Q5. Existing Opus Magnum, SpaceChem or Zachtronics SAT/CP work

### Takeaway
I found none. The only automated Opus Magnum solver located is a constructive autosolver (gtw123/OpusSolver). omsim is a verifier with a bot API. An exact cyclic-scheduling solver for Opus Magnum looks unexplored.

### Cited Findings
- omsim (ianh/omsim; fork fenhl/omsim) is a C simulator/verifier for Opus Magnum, with `make libverify.so` for bot use. Search snippets say that, at the time of the snapshot, conduit "spooky action at a distance" and quantum bonds were not implemented — [ianh/omsim](https://github.com/ianh/omsim); [fenhl/omsim](https://github.com/fenhl/omsim).
- gtw123/OpusSolver is an autosolver that handles all main-campaign and journal puzzles except production puzzles. It was built for the 24-Hour Challenge and cannot solve puzzles with repeating molecules or several large reagents — [OpusSolver mirror](https://github.amrom.workers.dev/gtw123/OpusSolver).
- Sigmar's Garden solvers (a minigame) use brute-force backtracking and are not relevant — [ecosyste.ms](https://awesome.ecosyste.ms/projects/github.com%2Fbenediktwerner%2Fopus_magnum_sigmars_garden).
- TIS-100 leaderboards use a bot to score human-submitted solutions automatically, with no automated solution generation found — [TIS-100 wiki](https://redlib.hbubli.cc/r/tis100/wiki/index).
- General searches for SAT or constraint solvers on Opus Magnum returned only general SAT material and community pages — [Opus Magnum Bench](https://benchmarklist.com/benchmarks/opus_magnum_bench/); [biggieblog](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/).

### Inferences
- Because there is no prior art, we cannot borrow an encoding and must build it ourselves.
  - Level A (hoist/IPESP timing for fixed transfer sequences) is about 1 day of prototype work in OR-Tools.
  - Level B (full time-indexed cyclic model) is a larger build, but it is the one that can find instruction-level tricks such as simultaneous rotations and hand-offs mid-sweep.
- The weak point of the whole approach is the topology search space: arm count, positions, lengths, gripper counts, track shapes, glyph placement and the transfer assignment. The literature (Wessén 2023, Helmberg 2022) solves only small or fixed layouts exactly.
  - Topologies could be mined from leaderboard records (fixed topology → our solver should reproduce period 4-10, a strong test).
  - Or they could come from the ML model, with exact scheduling as the inner oracle.

### Gaps
- I did not search the Opus Magnum community Discord or reddit for unpublished solver experiments, so community work there is possible but not found.
- I did not check whether omsim's current master now implements the missing mechanics.
