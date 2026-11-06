# Post-optimisation methods and their combination with RL, for an Opus Magnum solver

Reading guide: "Cited Findings" are sourced. "Inferences" are this researcher's mapping onto Opus Magnum (OM). None of the OM-specific designs or budget numbers in Inferences have been tested, and nearly all evidence below is by analogy from other domains. Where a source was seen only as an abstract or a secondary citation, the bullet says so.

## Existing Opus Magnum automated solvers and optimisers (and other Zachtronics games)

### Takeaway
I found one real public OM autosolver (OpusSolver, constructive, not learned), one bot-grade verifier (omsim/libverify), a leaderboard and frontier system, and a new LLM-agent benchmark. I found no public OM post-optimiser or solution compressor, and no academic paper or RL solver for OM. Post-optimisation on OM looks like open ground, but that rests on a failed search, not on proof that none exists.

### Cited Findings
- **omsim** is a simulator for OM. It builds `libverify`, a shared library "with an API designed for bots" (documented in `verifier.h`), and prebuilt Linux and Windows releases exist — [omsim](https://github.com/ianh/omsim), [README](https://github.com/ianh/omsim/blob/master/README).
- omsim's known gaps: "spooky action at a distance" via conduit cloning is not implemented, and track reset differs from the game in some situations — [README](https://github.com/ianh/omsim/blob/master/README).
- **OpusSolver** (gtw123) is constructive. It disassembles reagents into atoms, converts elements, then assembles products atom by atom, using `lp_solve` for reaction and reagent counts — [OpusSolver](https://github.com/gtw123/OpusSolver).
  - The `standard` solver is a linear pipeline of preprogrammed generators. It handles all main campaign puzzles, all journal puzzles except production, and "most" standard-editor puzzles. It is self-described as "far from optimal".
  - The `lowcost` solver uses one arm on a track with glyph stations in a circle, a modified A* (ArmPathFinder) over arm and molecule states, and brute-force product placement. It was built for the 24-Hour Challenge, cannot handle repeating molecules or multiple large reagents, and succeeds on about 75% of 24-hour puzzles by default and about 95% with `--optimize`.
  - `--optimize` is an exhaustive sweep over solution parameters, validated with libverify, keeping the lowest cost, cycles or area. The README says it "significantly" increases runtime and gives no numeric quality figures.
- **Leaderboard system:** a bot scores seven axes (cost, cycles, area, instructions, height, width, rate) plus trackless and overlap flags, and keeps Pareto-frontier solutions. Since 2023, solutions are split into `@6` and `@INF` manifolds. A "sum" metric was added in early 2018. Overlap and crash detection exist — [biggiemac42 history](https://biggieblog.com/tracking-the-global-opus-magnum-records/).
- Overlap solutions are flagged and rank worse than non-overlap solutions, all else equal — [zlbb help](https://zlbb.faendir.com/help). The site and API are at [zlbb.faendir.com](https://zlbb.faendir.com/), with bot source at [zachtronics-leaderboard-bot](https://github.com/F43nd1r/zachtronics-leaderboard-bot).
- The in-game top percentile was used as a reference partly because raw top scores can be cheated through overlap and a since-patched glitch — [biggiemac42](https://biggieblog.com/tracking-the-global-opus-magnum-records/).
- **opus-magnum-dataset** is a provenance-aware corpus factory (om-archive solutions, leaderboard observations, pinned omsim puzzles), with metrics recomputed by pinned libverify. No row counts or trained models are described, and rights are mixed per source — [repo](https://github.com/laurajoyhutchins/opus-magnum-dataset).
- **om-record-analyzer** verifies `.solution` files via WebAssembly and charts Pareto frontiers — [repo](https://github.com/Akias86/om-record-analyzer). **omsim-rs** currently only parses files — [repo](https://github.com/fenhl/omsim-rs).
- **Opus Magnum Bench** (listed 2026-06-17) scores agents on 36 campaign puzzles against community records. Top entries: Claude Fable 5, 28/36 solved, average reward 0.773; GPT-5.5, 31/36 solved, average 0.626. This comes from an aggregator page importing from opusmagnumbench.com, and I did not check the primary site — [benchmarklist](https://benchmarklist.com/benchmarks/opus_magnum_bench/).
- **Other Zachtronics games:** [TIS-100.superoptimizer](https://github.com/dvberkel/TIS-100.superoptimizer) is a Rust project that "attempts to" superoptimise some tasks. Its [docs](https://dvberkel.github.io/TIS-100.superoptimizer/tis_100_superoptimizer/index.html) describe enumerating programs by increasing size to find the shortest; no results were stated. [SChem](https://github.com/spacechem-community-developers/SChem) is a clean-room SpaceChem simulator with a Python API, and it does not search.

### Inferences
- OpusSolver's split is reusable: a repair-style arm path search (A* over arm and molecule state) and a fallback that gets valid but poor solutions on puzzles the model fails. A poor valid solution is what local search needs as a start (see next section).
- **Check the benchmark before trusting "worse than leaderboard" gaps.** Compare against records with the overlap flag off, the same manifold (`@6` versus `@INF`), and no trackless or looping restrictions you don't apply yourself. Mixed-solution records may combine several solutions, so per-metric records are not one achievable solution. Only a Sum entry or frontier point is a true target.
- Keep libverify as the final gate for anything reported. The Rust simulator and omsim may each diverge from the game on edge cases, and an optimiser will actively seek out simulator bugs (see the STOKE overfit item below). This is the largest non-ML risk.

### Gaps
- No OM post-optimiser, "solution compressor", GA or RL project was found across several searches. Community tools may live on Discord, which search cannot reach, so this is absence of evidence.
- No numeric Sum, cost or cycle quality for OpusSolver compared with records was found.
- No blog by an author of a game solver for SpaceChem, Shenzhen I/O or Infinifactory was found. Two targeted searches returned simulators and solution archives only.

## Post-optimisation: which methods suit a discrete program with an expensive-to-break feasibility constraint

### Takeaway
The best-evidenced pattern is two-phase: get a correct solution, then optimise cost while staying on or near the feasible set, using a very cheap evaluator and few full checks. Warm-started stochastic search matches RL when the cheap proxy tracks the true objective, and it gets stuck when it doesn't. Three families fit best: feasible-only neutral walks (flip graphs), ruin-and-recreate with a capable repair step, and STOKE-style search with a graded correctness cost. Local search does not fix the unsolved half of puzzles.

### Cited Findings
- **STOKE:** cost is correctness + performance. Correctness is approximated on test cases by counting differing output bits, a much smoother signal than pass or fail. It uses Metropolis-Hastings acceptance and four simple moves (opcode, operand, swap two lines, replace an instruction or insert UNUSED). A synthesis phase looks only at correctness, then an optimisation phase searches the correct sequences. Test cases run at 1 to 10 million per second, against under 1,000 per second for the symbolic validator, so the sound validator is only used on finalists. Performance during search is a static estimate. The top 20% by estimate are re-ranked by measured runtime — [Acolyer on the CACM 2016 paper](https://blog.acolyer.org/2017/03/30/stochastic-program-optimization/); original: [Schkufza et al.](https://arxiv.org/abs/1211.0557).
- STOKE results: its Figure 1 example runs 1.6x faster than `gcc -O3`, and it can sometimes beat expert handwritten assembly. Known weak spots are loops and deceptively simple benchmarks. A reader comment suggests one result may be overfit to test data that fits in 16 bits (unconfirmed) — [Acolyer](https://blog.acolyer.org/2017/03/30/stochastic-program-optimization/).
- **AlphaDev versus stochastic search (primary paper, most relevant comparison found):** the team built AlphaDev-S on STOKE, using add, swap, opcode, operand and instruction transforms with weights set by "an extensive hyperparameter sweep" — [Mankowitz et al., Nature 2023](https://ai.dmi.unibas.ch/research/reading_group/mankowitz-et-al-nature2023.pdf).
  - Cold start fails: "AlphaDev-S-CS is unable to discover a sorting function when training from scratch" — [Extended Data Table 2](https://ai.dmi.unibas.ch/research/reading_group/mankowitz-et-al-nature2023.pdf).
  - Warm start on branchless sort matches AlphaDev and is more computationally efficient, though it explores orders of magnitude more programs for sort 3 and sort 5 — [same paper](https://ai.dmi.unibas.ch/research/reading_group/mankowitz-et-al-nature2023.pdf).
  - Where length and latency are not well correlated (branching), AlphaDev finds lower latency "even when warm starting" with a near-optimal program. Warm-started search "is biased towards exploring its vicinity and struggles to escape this local maxima" — [same paper](https://ai.dmi.unibas.ch/research/reading_group/mankowitz-et-al-nature2023.pdf).
  - Worst-case programs explored: 12 million (AlphaDev) versus 31 trillion (AlphaDev-S) — [same paper](https://ai.dmi.unibas.ch/research/reading_group/mankowitz-et-al-nature2023.pdf).
  - Caveats: AlphaDev used up to 16 TPU cores and 512 actors for up to 2 days ([Methods](https://ai.dmi.unibas.ch/research/reading_group/mankowitz-et-al-nature2023.pdf)), so "fewer programs" does not mean cheap. The authors present the exploration explanation as a hypothesis with "may be", backed by a t-SNE plot.
- **Learned proposals:** Bunel et al. learn the proposal distribution with unbiased gradient estimators of expected improvement, reporting that they "significantly outperform" uniform proposals on generated and Hacker's Delight programs. Abstract only, no numbers seen — [arXiv 1611.01787](https://arxiv.org/abs/1611.01787).
- **Feasible-only walks (flip graphs):** vertices are correct matrix multiplication schemes. A flip keeps the count, and a reduction lowers it. You start from a known scheme and random-walk. Reductions are rare but occur often enough to improve (4,4,5) and (5,5,5) — [Kauers and Moosbauer](https://arxiv.org/pdf/2212.01175).
- **Neutrality in programs:** over 30% of random code mutations were neutral with respect to the test suite, across 22 programs at source and assembly level — [Schulte et al.](https://arxiv.org/abs/1204.4224). Caveat: those programs are mainstream software, not tightly timed OM programs, and an OM move is likely to be less neutral.
- **Ruin-and-recreate:** SISR's removal of adjacent strings, recreated by greedy insertion with blinks, is described by its authors as simple and "consistently out-performing" general and dedicated methods for vehicle routing — [Christiaens and Vanden Berghe](https://pubsonline.informs.org/doi/fpi/10.1287/trsc.2019.0914). Its key idea is removing adjacent items to create "spatial slack" — [same paper](https://pubsonline.informs.org/doi/fpi/10.1287/trsc.2019.0914).
- **Restarts:** combinatorial search runtimes are often heavy-tailed, and restarts eliminate that and greatly improve runtime — [as summarised in the ProbSAT restarts paper](https://arxiv.org/pdf/1904.11757) and [Gomes and Selman et al. on dynamic restarts](https://www.erichorvitz.com/drestart.pdf). Luby et al. give provably optimal speedup strategies for Las Vegas algorithms — [paper](https://cs.utexas.edu/~diz/Sub%20Websites/Research/optimal_speedup_of_las_vegas_algorithms.pdf). I saw these through secondary citations and abstracts, not full text.

### Inferences
OM mapping (all untested):
- **Feasibility is a cliff.** One timing shift can collide arms or scramble a molecule. So plain mutate-and-simulate SA is likely to waste most proposals. AlphaDev's note that a single wrong instruction can invalidate a whole algorithm is the same situation, except that a looping OM program can also fail far from the edit.
- **Ranking for OM, best first:**
  1. Deterministic reductions, run first and cheaply: delete an instruction and re-check, drop unused parts, shorten loops, trim tracks, and try a cheaper arm or part type.
  2. Feasible-only neutral walk plus reductions (flip-graph style). Accept equal-Sum moves such as moving a glyph, re-phasing an arm or re-routing a path, and accept a reduction whenever one appears.
  3. Ruin-and-recreate with arm-level or time-window ruin and model, A* or planner repair (next section).
  4. STOKE-style SA with graded infeasibility, only if 1 to 3 stall. It needs a smooth correctness score, for example outputs completed, cycle of first failure, and atoms correct in the product.
- **Move design that respects the cliff:** make a *compound* move, for example move a part and retime the affected arm, because a part move alone almost always breaks. Spatial slack translates to clearing a whole arm's program or a time window, so that repair has room.
- **The AlphaDev warning maps to Sum directly.** If layout is fixed, cost is constant and only cycles and area move, so a local proxy probably tracks the objective. Structural changes (a different arm count, or a different glyph order) are likely the "branching" case, where warm-started local search stays near its seed. Expect polish to win easy Sum points and expect structural gaps to need a new seed, i.e. multi-start from different layouts.
- **Cheap evaluation stack:** static exact cost delta first (no simulation needed), then area lower bound from parts, then simulate with early exit on first collision or on exceeding the incumbent's cycle count, then memoise on normalised program hash. Run libverify only on new bests.
- **Unsolved puzzles are out of scope for polish.** AlphaDev-S cold start failing is direct evidence that this search doesn't discover solutions, so a fallback constructive seed has to supply them.

### Gaps
- No study was found of local search on looping, multi-agent, spatially coupled programs like OM. STOKE avoided loops, so the closest analogues exclude OM's defining feature.
- The neutral fraction for OM moves is unknown and is cheap to measure: sample N random moves on a known-good solution, and record valid, neutral and improved rates.
- I did not retrieve numeric tables from the AlphaDev extended data, only the text and captions.

## Hybrids of RL and local search

### Takeaway
The strongest repeatable pattern is RL plus search in a fixed split: a simple destroy step and a learned repair, or a learned neighbourhood selector with a strong repair solver. The closest fit here is using the existing Gumbel model as the *repair* operator inside LNS. Self-imitation of improved solutions has moderate support, provided targets come from search rather than one-hot copying. The AlphaTensor story shows that RL finds structure and cheap local search then improves it within days.

### Cited Findings
- **NLNS (learned repair):** Hottung and Tierney use simple handcrafted destroy (point-based or tour-based) and an attention-based repair policy trained with REINFORCE. Repair input scales with degree of destruction, not instance size. Single-instance search rebuilds a batch of 300 copies of the incumbent, with 80% reset to the current solution each round — [paper](https://ar5iv.labs.arxiv.org/html/1911.09539).
  - Results on CVRP100: NLNS 15.99, attention model 16.20, RL-BS 16.96 — [same paper](https://ar5iv.labs.arxiv.org/html/1911.09539).
  - An LNS with handcrafted repair trails NLNS by 0.89% to 12.14% relative to UHGS — [same paper](https://ar5iv.labs.arxiv.org/html/1911.09539).
  - It still loses to the best classical solver: UHGS is best on every CVRP group, with NLNS gaps of 0.32% to 3.10%. It is roughly level with LKH3 (11 of 17 groups) — [same paper](https://ar5iv.labs.arxiv.org/html/1911.09539).
  - Training took several hours to about 4 days — [same paper](https://ar5iv.labs.arxiv.org/html/1911.09539).
- **Neural LNS (learned destroy):** Sonnerat et al. use Neural Diving for a start and a neighbourhood selection policy, imitating a target policy that with enough compute finds the best next assignment. "2× to 37.8× better average primal gap than the best baseline" on three datasets at large running times — [arXiv 2107.10201](https://arxiv.org/abs/2107.10201) (abstract).
- **Wu et al. 2021:** an RL policy picks variables to destroy, and an IP solver repairs. Subsets are factorised into per-variable binary decisions. Reported better solutions than SCIP in much less time, and it can outperform Gurobi in the same time limit — [arXiv 2111.03466](https://arxiv.org/abs/2111.03466) (abstract, no numbers). Related: [Addanki et al.](https://mlanthology.org/neuripsw/2020/addanki2020neuripsw-neural).
- **Learning moves directly:** da Costa et al. train a policy to choose 2-opt moves, improving even from random initial solutions — [SN Computer Science 2021](https://link.springer.com/article/10.1007/s42979-021-00779-2). Wu et al. use self-attention for 2-opt and node swap — [arXiv 1912.05784](https://arxiv.org/pdf/1912.05784).
- **AlphaTensor then local search:** AlphaTensor reached 47 multiplications for 4×4 and 96 for 5×5, both in characteristic 2. Kauers and Moosbauer took the 5×5 scheme, applied "a sequence of transformations" to a point where one multiplication could be eliminated, and reached 95 — [arXiv 2210.04045](https://arxiv.org/pdf/2210.04045). Secondary coverage says the record held for about a week — [The Decoder](https://the-decoder.com/deepmind-alphatensor-record-for-matrix-multiplication-held-for-a-good-week/).
- **AlphaDev:** the authors state that combining RL and stochastic search to get complementary advantages is an open direction — [paper](https://ai.dmi.unibas.ch/research/reading_group/mankowitz-et-al-nature2023.pdf). Its action pruning removed program invariances (for example register allocation order) and illegal instructions, which "increases convergence rate" — [same paper](https://ai.dmi.unibas.ch/research/reading_group/mankowitz-et-al-nature2023.pdf). It had separate correctness and latency value heads, and it measured real latency on under 0.002% of generated programs — [same paper](https://ai.dmi.unibas.ch/research/reading_group/mankowitz-et-al-nature2023.pdf).
- **AlphaProof:** the policy acts in Lean, where a proof is built step by step, and it runs test-time RL on generated variants of the target — [Google Research abstract](https://research.google/pubs/olympiad-level-formal-mathematical-reasoning-with-reinforcement-learning/). The tactic details and the "~400,000 variants" figure came only from aggregators I could not verify, so I omit relying on them.
- **Rollout:** repeatedly applying a heuristic one decision at a time is a policy iteration step, with conditions guaranteeing improvement over the base heuristic — [Bertsekas, Tsitsiklis and Wu 1997](https://www.mit.edu/~jnt/Papers/J066-97-rollout.pdf), [survey](https://www.mit.edu/~dimitrib/Rollouts_Survey.pdf).
- **Search as teacher:** Expert Iteration separates planning (tree search) and generalisation (network), and it beat REINFORCE on Hex — [Anthony et al.](https://arxiv.org/abs/1705.08439).
- **Starts from good states:**
  - Go-Exploit samples self-play starts from an archive of states of interest, with shorter trajectories and more independent value targets. It reports better sample efficiency than AlphaZero and KataGo-style control on Connect Four and 9x9 Go (no numbers seen) — [arXiv 2302.12359](https://arxiv.org/abs/2302.12359).
  - Jump-Start RL uses a guide policy for starting states, with its influence reduced as the learner improves, and bounds sample complexity as polynomial rather than exponential in horizon for non-optimism exploration — [Uchendu et al.](https://proceedings.mlr.press/v202/uchendu23a.html).
  - Go-Explore's "first return, then explore" solved all previously unsolved Atari games — [Ecoffet et al.](https://Gwern.net/doc/reinforcement-learning/exploration/2021-ecoffet.pdf).
- **Replaying own best:** Self-Imitation Learning replays past high-return experience as demonstrations and significantly improves A2C on several hard-exploration Atari games — [Oh et al.](https://arxiv.org/abs/1806.05635). Hindsight Experience Replay enables sparse, binary reward learning with implicit curriculum, on any off-policy method — [Andrychowicz et al.](https://arxiv.org/abs/1707.01495). Caveat: AlphaZero's search target is on-policy-ish, so these are not direct fits.
- **Self-competition for single-player tasks:**
  - Ranked Reward reshapes each episode to +1 or −1 against a percentile of a buffer of recent results (250 games). It beat a rank-free baseline, for example 3D 10 items 0.902 versus 0.807 for the network alone. The 50% threshold was most robust, and 75% trained faster — [Laterre et al.](https://ar5iv.arxiv.org/html/1807.01672).
  - GAZ PTP, built on Gumbel AlphaZero, places a historical policy inside the tree and beats all selected single-player GAZ variants even with half the simulations, on TSP and job-shop — [Pirnay et al.](https://arxiv.org/abs/2306.04403). It also reports that AlphaZero-type methods can stall when the value net cannot estimate outcomes well enough — [ICLR poster](https://iclr.cc/virtual/2023/poster/11255).

### Inferences
Concrete options, cheapest and most promising first:
1. **Suffix re-generation, needing little or no model change.** Freeze the first k instructions or cycles of an incumbent and let Gumbel search re-plan the rest. This is LNS destroy by time window plus Go-Exploit or Jump-Start style starts. If the environment can resume from a mid-episode state, this is nearly free.
2. **Per-arm freeze.** Fix all arms except one and let the model rewrite that arm. This is the variable-selection neighbourhood from MIP LNS applied to a multi-arm program. It needs masking and probably a state feature for "frozen".
3. **Optimiser as a terminal transform (preferred tool form).** Run a small fixed polish after a valid episode, and use polished Sum as the value target. The policy learns to reach solutions that polish well, without action-space changes or tree-cost explosion.
4. **Optimiser as an action in the tree.** This is the riskiest form. Each `polish()` would be an expensive, non-local step, so search budget would go to it. Consider it only as a root-level or episode-end action, with results cached.
5. **Learned neighbourhood or proposal selector.** Build this last. It is justified only once LNS logs show which destroys succeed, since a Bunel-style proposal model can be trained offline from those logs.

Feeding replay:
- **Prefer search-relabelled targets to one-hot imitation.** Walk the improved solution through the state sequence, run Gumbel search at each state (Reanalyse-like), and train on search targets, adding the improved actions to the candidate set. That keeps Expert Iteration's logic of learning from search, not from a fixed teacher.
- **Be careful about what is proven.** No source here tests imitation of LNS-improved solutions in AlphaZero. Nearest evidence is SIL, Jump-Start and Neural LNS imitation, so treat it as an A/B test.
- **Value targets should be Sum after polish, normalised per puzzle** against a rolling per-puzzle or per-layout best. Ranked Reward's 50% threshold is the robust default, and the leaderboard best is not needed for the target. Split heads for validity and Sum, as with AlphaDev's correctness and latency heads, so that an unsolved outcome doesn't get conflated with a poor Sum.
- **An improved program may not be reachable in the model's action sequence.** This holds if LNS produces orderings or structures the policy can't express. Canonicalise before storing, and drop or flag anything that fails replay in the environment.
- **Prune symmetries.** AlphaDev's rule is cheap: canonical arm order and part ordering shrink the space and reduce wasted exploration.

Small-budget pattern (suggested starting values, not evidence):
- Stage A, reductions: at most a few hundred simulations per solution.
- Stage B, neutral walk: about 10^3 to 10^4 simulations with early exit.
- Stage C, LNS: about 10 to 50 repairs with low-simulation Gumbel, batched as in Hottung's 300-copy design, resetting about 80% to the incumbent.
- Pass only the top quantile of solutions to later stages (successive halving), and stop on no improvement within a budget. This fits the project's rule to stop flat runs and test cheaply.

Cheapest first experiment, with no training: run stages A and B on the existing solved puzzles' solutions and on any leaderboard files available, and plot Sum gap closed against simulations spent. This measures how much of the gap is local (the AlphaDev warm-start case) versus structural, and it decides whether to build stage C at all.

### Gaps
- No direct published comparison of "optimiser as tree action" with "optimiser as terminal transform" was found. The ranking above is judgment.
- No primary evidence was found for AlphaZero combined with incumbent-improving local search. One search produced only adjacent work such as [CombOpt Zero](https://arxiv.org/pdf/1905.11623.pdf).
- Baldwinian versus Lamarckian (memetic) writeback under AlphaZero was not researched. Reanalyse was not sourced in this round and is named only as a pattern.
- GAZ PTP's gain needs a historical policy in the tree, and its cost on a sim-heavy environment is unknown.

## Rule injection: mixing heuristics into search, and allocation methods

### Takeaway
Heuristics do the least damage when they constrain or seed rather than steer: action masking, input features, portfolio seeds, and root-only exploration mixing. There is no well-evidenced universal percentage. Fixed simple allocation is a defensible default, because the largest meta-analysis found adaptive operator selection adds only 0.14%. Portfolio selection across seeds and solvers has better evidence than bandits over fine-grained moves.

### Cited Findings
- **Adaptive operator selection:** a meta-analysis of 25 ALNS implementations found the adaptive layer improves the objective by 0.14% on average (95% CI 0.07 to 0.22%). It adds "considerable complexity" and is recommended only in specific situations — [Turkeš et al., EJOR 2021](https://econpapers.repec.org/RePEc:eee:ejores:v:292:y:2021:i:2:p:423-442). The companion data article gives the interval as 0.06 to 0.21% — [Data in Brief](https://doaj.org/article/da0294a4b47d419492d992e89ba1b917). The point estimate agrees.
- Later work argues the classic roulette-wheel layer is the weak part and proposes learned, solution-conditioned selection — [Johnn et al.](https://arxiv.org/pdf/2302.14678v1.pdf). That could partly rescue adaptivity, but it is not comparable meta-analytic evidence.
- **Portfolios:** SATzilla predicts per-solver runtime from instance features, handling timeouts as censored data — [SATzilla](https://www.cs.ubc.ca/~hutter/papers/SATzilla.pdf). In one study SATzilla closed 55% of the gap from the best single solver to the best possible portfolio, and simple k-NN closed 80% — [Nikolić et al.](https://arxiv.org/pdf/1107.0268).
- **Priors can help and diverse beats strong:** AlphaGo's "SL policy network performed better in AlphaGo than the stronger RL policy network, presumably because humans select a diverse beam of promising moves, whereas RL optimizes for the single best move" — [Silver et al. 2016](https://www.cs.princeton.edu/courses/archive/spring16/cos598F/Google-go-nature16.pdf).
- **Gumbel specifics:** sampling without replacement gives policy improvement, and Sequential Halving gives a guarantee for correctly estimated action values, with major gains at few simulations — [Danihelka et al.](https://mlanthology.org/iclr/2022/danihelka2022iclr-policy), [ICLR page](https://iclr.cc/virtual/2022/poster/6418).
- A 2026 Chalmers master's thesis that nudged the Gumbel prior toward expert moves found small gains relative to expert-query cost. In uncertain positions the value estimate dominated, so the prior had little influence — [thesis](https://odr.chalmers.se/items/6ec1b9ba-7f8e-48de-9652-d5c795bc20a6). This is a low-authority single source.
- **Numeric reference points from KataGo** — [Wu 2019](https://ar5iv.labs.arxiv.org/html/1902.10565):
  - Root prior mix of 75% raw prior, 25% noise.
  - Playout cap randomisation: 25% of turns get a 600-node search and are recorded, others a 100-node one. Removing it costs about 1.37x in training.
  - Forced playouts with target pruning: about 1.25x.
  - Go-specific features: about 1.55x, for all features and passing tweaks combined. The paper says these are noticeable but a small part of the total gain.
  - KataGo's target pruning is the key lesson: exploration playouts are removed from the policy target.
- **Reward shaping:** with F = γΦ(s′) − Φ(s), optimal policies are preserved in both directions — [Ng et al., slides](https://teach.cs.toronto.edu/~csc2542h/fall/material/csc2542f16_reward_shaping.pdf), and the abstract says distance and subgoal potentials can substantially cut learning time while non-potential shaping accounts for known "bugs" — [abstract](https://aminer.org/pub/53e9af40b7602d970397ca5d/policy-invariance-under-reward-transformations-theory-and-application-to-reward-shaping). Advice that is hard to write as a potential can be learned as one (DPBA) — [Useful Policy Invariant Shaping from Arbitrary Advice](https://arxiv.org/pdf/2011.01297).
- **Quality diversity:** MAP-Elites keeps the best solution per cell of a user-chosen feature space, and tends to find a better single best than standard search. The abstract gives no numbers — [Mouret and Clune](https://arxiv.org/abs/1504.04909).

### Inferences
Use in this order of safety:
1. **Hard masks and canonicalisation** from provable rules (illegal instructions, symmetric orders): near-zero downside if the rule is truly sound. AlphaDev rule 6 ("no consecutive compares") is a heuristic prune, and any such rule should be checked against leaderboard solutions for accidental exclusion. Replay record solutions through the masks: a mask that rejects one is unsound.
2. **Heuristic outputs as input features**, not as priors. The network can learn to ignore them, as with KataGo's ladder features. Example: "next useful atom path", distance-to-goal.
3. **Heuristic as seeds:** classical solutions as LNS starts or archive entries.
4. **Root-only prior mix.** Set the search sampling prior to `(1-ε)π_net + ε·π_heur`, with ε about 0.1 to 0.25 in self-play only, following KataGo's 25% scale. Keep it out of the policy target.
5. **Avoid in-tree biased priors and non-potential shaping** unless an A/B test shows benefit.

Gumbel-specific trap: the improved-policy target is computed from logits plus completed Q. If mixed logits are used, the heuristic flows into the training target and its influence compounds each generation. The fix is to use mixed logits only to choose which actions to simulate, and to compute the target from the net's own logits. Check this in the project's implementation. This is derived from the method, not from a published test.

Shaping for OM:
- Ng's invariance holds at the *optimum*. With limited simulations and a value net, a potential still changes what is found. Any Φ (atoms placed, distance to product) is safe in the limit, not in a small run.
- Sum-based terminal reward should stay the ground truth. Report evaluation only on unshaped Sum.

Allocation (no strong evidence, so suggested starts only):
- Inside one optimiser: fixed uniform or lightly hand-weighted operators first, because 0.14% says a bandit is unlikely to repay its complexity. Run one offline sweep, as AlphaDev-S did, then freeze.
- Across solvers on a puzzle: this is where allocation matters. Use a simple k-NN or per-puzzle-family choice over {Gumbel, classical, seed-plus-LNS}, plus restarts with varied seeds. Portfolio evidence and heavy tails both favour many short tries over one long one.
- A plain UCB across *puzzles or seeds* (which to spend on next) is plausibly more useful than across move types. Treat this as a hypothesis.
- **Archive:** a small MAP-Elites grid keyed by (cost bucket, cycles bucket) or by arm count per puzzle keeps structurally different seeds and is a direct remedy for AlphaDev's warm-start trap. It also maps onto the leaderboard's Pareto view.

### Gaps
- No controlled study was found of an exact ε for heuristic mixing in Gumbel AlphaZero. The 0.1 to 0.25 range is an analogy from Dirichlet noise.
- MAP-Elites on discrete programs or combinatorial problems was not found in the one search run.
- Bandit (UCB or Thompson) operator results were not retrieved quantitatively.
- The Luby and Gomes full texts were not read, and no restart schedule has been evaluated for this kind of search.

## Risks: shaping bias, imitation reducing exploration, and how they were detected

### Takeaway
Documented failure modes are real but mostly detected by the same simple method: hold out a clean comparison (no shaping, no injected data, cold start) and look at coverage, not only score. The largest specific risk is the warm-start trap, where polished data pulls both the search and the policy towards one basin.

### Cited Findings
- **Warm-start trap, detected by coverage plot:** t-SNE of explored programs (features: correctness, latency, length, instruction histogram) showed stochastic search covering "a densely packed circular region around their initial seed", while AlphaDev covered a more diverse space — [Mankowitz et al.](https://ai.dmi.unibas.ch/research/reading_group/mankowitz-et-al-nature2023.pdf). The explanation is offered as a hypothesis.
- **Proxy mismatch:** AlphaDev-S optimised length as a proxy, which failed where length and latency were uncorrelated (VarSort4 and VarSort5) — [same paper](https://ai.dmi.unibas.ch/research/reading_group/mankowitz-et-al-nature2023.pdf).
- **Overfitting the evaluator:** a reader comment on STOKE suggests a result may exploit test data limits, and the sound validator on finalists is the design safeguard — [Acolyer](https://blog.acolyer.org/2017/03/30/stochastic-program-optimization/).
- **Exploration settings can harm training:** Go-Exploit's motivation is that AlphaZero's exploration mechanisms mean training under weaker, exploratory policies — [arXiv 2302.12359](https://arxiv.org/pdf/2302.12359). KataGo disables noise on the fast playouts and prunes forced playouts from targets — [Wu 2019](https://ar5iv.labs.arxiv.org/html/1902.10565).
- **Tabula rasa versus human data:** AlphaGo Zero learned with no human examples and the DeepMind team stressed exploration to avoid local optima — [NPR](https://www.npr.org/sections/thetwo-way/2017/10/18/558519095/computer-learns-to-play-go-at-superhuman-levels-without-human-knowledge), [AMA mirror](https://lr.in.psf.lt/r/MachineLearning/comments/76xjb5/ama_we_are_david_silver_and_julian_schrittwieser/dollwqr). This suggests but does not prove that imitation narrows search, and in contrast AlphaStar used human data as a starting point successfully in a huge strategy space — [NeurIPS 2023 paper](https://papers.neurips.cc/paper_files/paper/2023/file/94796017d01c5a171bdac520c199d9ed-Paper-Conference.pdf), [Nature](https://www.nature.com/articles/s41586-019-1724-z).
- **Diversity decay:** in later AlphaStar training iterations, exploiters lose the ability to find weaknesses — [same NeurIPS paper](https://papers.neurips.cc/paper_files/paper/2023/file/94796017d01c5a171bdac520c199d9ed-Paper-Conference.pdf).
- **Primacy bias:** agents overfit to early data, hurting later learning, and periodic resets of parts of the network help across many tasks — [Nikishin et al.](https://arxiv.org/abs/2205.07802). A 2025 paper finds resets alone insufficient in continuous control — [Forget-and-Grow](https://arxiv.org/pdf/2507.02712). So a replay buffer loaded with early polished or rule-based data may have the same effect.
- **Value-driven stalling in single-player AlphaZero:** the value net may not estimate outcomes well enough — [ICLR poster](https://iclr.cc/virtual/2023/poster/11255).
- **Ranked reward instability on difficulty:** Laterre et al. analyse varying difficulty and ranking thresholds, so the threshold matters — [paper](https://ar5iv.arxiv.org/html/1807.01672).

### Inferences
Practical detection for this project (each cheap):
- **Always keep a clean arm:** same run with injected data and heuristics off, on the same seeds and puzzles. Compare on unshaped Sum and solve rate on held-out puzzles.
- **Coverage metric, not only score:** per puzzle, count distinct solutions by normalised signature (layout hash, arm count, instruction histogram), and track unique structure over generations. A collapse while Sum improves slightly is the warm-start trap.
- **Policy drift:** track KL(π_net‖π_heur) and the share of root visits going to heuristic moves. If it heads to zero, the net has become a copy of the heuristic.
- **Polish dependency:** log raw Sum against polished Sum. If the polish gain falls, the model has learned what polish does (good). If raw Sum worsens while polished Sum stays flat, it has become reliant on polish (bad).
- **Solve-rate regression:** optimised, short and tightly-timed examples could bias the policy away from robust solutions, reducing solve rate on hard puzzles. Watch solve rate separately from Sum. Run this per puzzle family.
- **Replay share cap:** keep injected and improved data under a fixed share (start around 10% to 25%, decayed as in Jump-Start, which is judgment not evidence), and tag every sample by source so that a bad source can be removed or the loss split by source.
- **Simulator exploitation audit:** run a sample of each generation's new bests through libverify and count mismatches. Reject overlap. Any rise in the mismatch rate means the optimiser is exploiting a simulator divergence.
- **Value calibration:** compare predicted against realised Sum per source. Polished data may raise predicted values for states the policy alone cannot convert.
- **Stop rule:** end any arm that shows no held-out improvement after a fixed compute budget, in line with the project's stop-flat-runs rule.

### Gaps
- No published study was found that measures imitation of rule-based or optimised data reducing exploration in AlphaZero-style single-player combinatorial search. The evidence above is indirect.
- No empirical study of shaping bias under approximate or learned potentials in low-budget MCTS was found.
- AlphaStar's primary Nature text was not read. Its claims here are through a later paper.
