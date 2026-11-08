# GPU-accelerated and learning-assisted search (without long-horizon end-to-end RL) for an Opus Magnum solver

Research date: 2026-11-08. Scope: GPU simulators, GPU metaheuristics, GPU heuristic search, surrogate models, neural LNS, GFlowNets. Project baseline used for judging fit: exact Rust CPU simulator (microseconds per step, 0.1-10 ms per full machine evaluation), 24 CPU cores, 2x RTX 4090; earlier Gumbel AlphaZero reached about 28k network evals/s.

Back-of-envelope baseline (inference, from project numbers, not a source): 24 cores x (1 / 0.1-10 ms) = about 2,400 to 240,000 full machine evaluations per second, and, at a few microseconds per step, on the order of 10^6 to 10^7 simulator steps per second across the machine. Most published GPU speedups below are measured against far weaker baselines than this.

## 1. Speedups from porting discrete simulators (board games, grid worlds) to JAX/CUDA; batch sizes; branching penalties

### Takeaway
Published 10-250x speedups for JAX ports are measured against Python simulators or single-threaded loops, not against an optimized multi-core native simulator. Absolute GPU throughput for rule-heavy games is about 10^5 to 10^6 steps/s per A100 at batch 1024+. That is the same order as a 24-core Rust simulator, and JAX's `vmap` runs every branch of rule-heavy code. Porting the Opus Magnum simulator to the GPU is unlikely to beat the CPU by more than a small factor, and may lose.

### Cited Findings
- Pgx (NeurIPS 2023 Datasets & Benchmarks; arXiv 2303.17503) is JAX board-game environments (backgammon, chess, shogi, Go). The authors report it simulates "10-100x faster than existing implementations available in Python". — [Pgx arXiv abstract](https://arxiv.org/abs/2303.17503)
- Pgx details: "at least 10x faster throughputs" than PettingZoo/OpenSpiel on one A100 at large batch sizes (e.g. 1024), and about 100x with eight A100s. The baselines were Python libraries run as a sequential for-loop (DummyVecEnv) or with subprocess parallelism (SubprocVecEnv). The hardware was a DGX-A100 with 256 CPU cores, but the paper does not say how many cores the baselines used. — [Pgx HTML v4](https://arxiv.org/html/2303.17503v4)
- Pgx absolute numbers: the slowest Pgx environment reaches about 10^5 samples/s on one A100 (batch 1024). Eight GPUs (batch 8192) give a 7.4x average gain over one GPU (at least 6.6x). The paper says throughput depends on "game complexity... and implementation quality". The version benchmarked was v0.8.0. — [Pgx HTML v4](https://arxiv.org/html/2303.17503v4)
- Craftax (ICML 2024, arXiv 2402.16801) is a ground-up JAX rewrite of the Crafter grid-world. It runs "up to 250x faster than the Python-native original". With PureJaxRL PPO, Craftax-Classic and the full Craftax run 257x and 169x faster than Crafter. One PPO run of 1 billion environment interactions takes under an hour on one GPU. — [Craftax arXiv](https://arxiv.org/abs/2402.16801v1), [Craftax site](https://craftaxenv.github.io)
- Kinetix (ICLR 2025, arXiv 2410.23208) is a JAX 2D physics engine (Jax2D) for open-ended RL. It claims "millions of steps per second on a single GPU". The speed comes from keeping the whole pipeline on the accelerator with no CPU-GPU transfer. I found no table with the exact GPU model or conditions. — [Kinetix site](https://kinetix-env.github.io), [Kinetix arXiv](https://arxiv.org/abs/2410.23208v2)
- Branching penalty: under `vmap`, `lax.cond` with a per-element (batched) predicate becomes `select()`, so both branches run for every element. This includes expensive `while_loop`s inside a branch that should not run. — [JAX lax.cond docs](https://docs.jax.dev/en/latest/_autosummary/jax.lax.cond.html), [JAX issue #2947](https://github.com/jax-ml/jax/issues/2947), [JAX issue #8409](https://github.com/google/jax/issues/8409)
- In JAX issue #8409, a commenter notes that when one branch is cheap and the other expensive, this costs unexpected memory and compute. The workarounds are `lax.map` (sequential), restructuring into masks, or moving the condition into loop termination. — [JAX issue #8409](https://github.com/google/jax/issues/8409)

### Inferences
- The Opus Magnum simulator has dozens of instruction types, per-glyph rules, collision checks and variable-size molecules. Under `vmap` every instruction/glyph handler would run as a masked op on every lane, every step. Cost per step would be roughly the sum of all rule handlers, not the cost of the one that applies. A hand-written CUDA kernel (one machine per thread or warp) has a smaller but similar problem from warp divergence. I found no measurement of this for Opus-Magnum-like simulators.
- Pgx's slowest games manage about 10^5 steps/s per A100. A Rust simulator at a few microseconds per step manages about 2x10^5 to 10^6 steps/s per core, so 24 cores already reach millions per second. An RTX 4090 is in A100 class for int/fp32 work, so a JAX port would plausibly land around 10^5 to 10^6 steps/s per GPU. That is at best about 1-3x the CPU with two GPUs, and plausibly slower, after a large engineering cost and a second simulator to keep exactly matched with omsim. This is an estimate, not a measurement.
- GPU simulation pays off when the policy or network also lives on the GPU and CPU-GPU transfer is the bottleneck (the Craftax/Kinetix argument). That is the end-to-end RL setup the project already tried and dropped.

### Gaps
- No published GPU-vs-optimized-multicore-native-CPU comparison for a rule-heavy discrete simulator was found. All the headline numbers compare against Python.
- Per-game Pgx throughput (chess vs Go) is shown only in figures, not text, so exact numbers were not extracted.
- No published measurement of warp-divergence slowdown for a cellular/rule-based simulator was found in this pass.

## 2. GPU-parallel metaheuristics (SA, parallel tempering, GA/ES) on combinatorial problems vs CPU

### Takeaway
GPU SA/PT papers report 10-80x speedups, mostly against a single CPU core and on regular problems (spin lattices, QAP permutations) whose cheap fitness deltas vectorize well. Against 24 cores that becomes roughly 1-3x. The most careful recent study (Jan 2026) finds GPU gains vanish for small populations and low arithmetic intensity, and for algorithms with heavy synchronization or irregular memory access.

### Cited Findings
- A GPU multistart simulated annealing for QAP (PMSA) runs "up to 29x faster than a single-core CPU" and finds best-known solutions on many benchmarks (Engineering Science and Technology, Oct 2018). — [Karabuk repository](https://acikerisim.karabuk.edu.tr/items/8cefa62b-dcb9-41ed-9548-bad0de2443e4/full), [DOAJ](https://doaj.org/article/d0e9a5f2b8864dd098b396a75ef50f8c)
- GPU parallel tempering on spin models: up to 37x over CPU for Potts models, and about 10x over 32 CPUs (IBM p655, MPI) for Ising. In one study the speedup over CPU code was about 30x (Tesla C1060) and about 80x (GTX 480), with the replica-exchange step kept on the CPU because it needs synchronization between thread blocks (2010-2011 era). — [Performance potential for simulating spin models on GPU, arXiv 1101.1427](https://arxiv.org/pdf/1101.1427), [Leipzig EPJB 2020](https://www.physik.uni-leipzig.de/~janke/Paper/epjb93_79_2020.pdf)
- Yu, Jiang, Cheng, Jin, Tan, "Scaling Behaviors of Evolutionary Algorithms on GPUs: When Does Parallelism Pay Off?" (arXiv 2601.18446, 27 Jan 2026). Hardware: RTX 3090 and RTX 2080 Ti vs a Xeon Gold 6226R (16 cores). At population 128 and 1M fitness evaluations, CMA-ES gained up to about 55.8x, IPOP-CMA-ES about 62.5x, HypE about 160x and SPEA2 about 22.7x. PSO/CSO gained only 1.5-4.5x. NSGA-III was slower on GPU on some problems (0.60-0.74x). — [arXiv 2601.18446v2](https://arxiv.org/html/2601.18446v2)
- Same study: the 2080 Ti is slower than the CPU for population N < 256, and the two are comparable for dimension D < 512. Algorithms with heavy synchronization, irregular memory access or global reductions (NSGA-III, MOEA/D) gain less. Low-arithmetic-intensity algorithms (PSO, CSO) gain only modestly. Under a fixed 30 s budget, larger populations (DE at 128-1024 and above) eventually gave better solutions. Neuroevolution throughput plateaus as population grows. — [arXiv 2601.18446v2](https://arxiv.org/html/2601.18446v2)
- The study does not test expensive or non-vectorizable fitness functions. — [arXiv 2601.18446v2](https://arxiv.org/html/2601.18446v2)
- EvoGP (EMI-Group; arXiv 2501.17168, later revision titled "Enabling Population-Level Parallelism in Tree-Based Genetic Programming for GPU Acceleration", accepted to IEEE TEVC, revised through Jan 2026). It evaluates whole tree populations in one kernel, using a 2D CUDA grid over trees x data points. It reports peak throughput above 10^11 GP operations/s, up to 304x over earlier GPU tree-GP and 18x over state-of-the-art CPU libraries. The CPU core count of that baseline was not found. — [EvoGP arXiv v3](https://arxiv.org/html/2501.17168v3), [arXiv abs](https://arxiv.org/abs/2501.17168)
- The EvoX paper says EvoJAX, evosax and EvoTorch mostly target single-objective evolution strategies over continuous parameters. EvoX itself offers 50+ algorithms and 100+ benchmark problems as a distributed GPU framework. — [EvoX arXiv](https://arxiv.org/html/2301.12457v10)
- EvoJAX's headline result is task-level: a ConvNet policy reaching more than 98% MNIST test accuracy within 5 minutes on one GPU. It is not a population-scaling benchmark. — [EvoJAX GitHub](https://github.com/jakevdp/evojax)

### Inferences
- In the GPU-metaheuristic wins (spin lattices, QAP swaps, CMA-ES on dense vectors, GP over a shared dataset), fitness is a regular, arithmetic-dense computation that is identical across individuals. Opus Magnum fitness is a long, branchy, data-dependent simulation, the worst case the Jan 2026 study describes (irregular memory, low arithmetic intensity).
- The 29x QAP figure is against one core, so it equals about 1.2x against 24 cores. The 18x EvoGP figure applies to symbolic regression, not program simulation.
- evosax, EvoJAX and EvoX operate on continuous vectors. They do not supply the structural mutation operators this project's GA/MAP-Elites already has, so adopting them adds nothing unless the simulator is also on the GPU (see section 1).
- Parallel tempering as an algorithm (as opposed to GPU PT) runs fine on the 24 CPU cores with the existing Rust simulator: one replica chain per core with cheap swaps. That is a CPU method, not a GPU one.

### Gaps
- No GPU SA/PT/GA paper found compares against a modern multi-core native CPU implementation on a simulation-based fitness.
- No GPU metaheuristic results were found for program-synthesis or machine-design problems with simulation fitness (closest: EvoGP for tree GP).

## 3. Surrogate / learned fitness models, learned heuristics for batched search, and neural LNS

### Takeaway
Here GPUs clearly help: batched neural inference. Learned heuristics, value functions or destroy policies are scored on the GPU in large batches, while the exact simulator and the search loop stay on the CPU. Neural LNS works with short-horizon decisions, picking which part to destroy at each step. It is trained by imitation learning from logs of an existing solver, not by long-horizon RL. Even random LNS beats strong solvers in the ILP literature.

### Cited Findings
- Song, Lanka, Yue, Dilkina, "A General Large Neighborhood Search Framework for Solving Integer Linear Programs" (arXiv 2004.00422, March 2020; NeurIPS 2020). LNS repeatedly selects a subset of variables to re-optimize with an existing solver, so it "inherits the benefits" of engineered solvers. A learned neighborhood selector is trained with imitation learning and RL. Notably, "even a random decision procedure within the LNS framework significantly outperforms Gurobi on many problem instances", and the learned version significantly outperforms Gurobi in bounded-time optimization. — [arXiv 2004.00422](https://arxiv.org/abs/2004.00422v2), [ar5iv](https://ar5iv.arxiv.org/html/2004.00422)
- Wu, Song, Cao, Zhang, "Learning Large Neighborhood Search Policy for Integer Programming" (arXiv 2111.03466, Nov 2021; NeurIPS 2021). A deep RL destroy operator selects variables to free, with an IP solver as the repair operator. The subset action space is factorized into one binary decision per variable. Results: better solutions than SCIP "in much less time", significantly better than other LNS baselines at equal runtime, beats Gurobi within the same time limit, and generalizes to larger instances. — [arXiv 2111.03466](https://arxiv.org/pdf/2111.03466.pdf), [NeurIPS 2021 paper](https://proceedings.neurips.cc/paper/2021/file/fc9e62695def29ccdb9eb3fed5b4c8c8-Paper.pdf)
- DeepCubeA introduced batch weighted A* (BWAS). Each cycle it pops K nodes from OPEN and scores all their successors with the neural heuristic in one batched inference call. — [BWAS_GPU / related, SoCS](https://ojs.aaai.org/index.php/SOCS/article/download/43083/50643/47188), [A* Search Without Expansions, arXiv 2102.04518](https://arxiv.org/pdf/2102.04518)
- BWAS_GPU moves the whole BWAS search onto the GPU and is about 12.03x faster than BWAS on the 3x3x3 Rubik's Cube. Its slides give about 9.8x10^4 to 1.18x10^6 nodes/s, expanding nodes in the same order as plain BWAS. — [GPUAStar slides, U. South Carolina](https://cse.sc.edu/%7Eforesta/assets/files/GPUAStar_slides.pdf)
- "A* Search Without Expansions: Learning Heuristic Functions with Deep Q-Networks" (Q*): a single network forward pass outputs the heuristic values of all children of a node. This removes the per-child expansion and evaluation cost. — [arXiv 2102.04518](https://arxiv.org/pdf/2102.04518)
- "A Parallel CPU-GPU Framework for Batching Heuristic Operations in Depth-First Heuristic Search" (arXiv 2507.11916, July 2025) is a hybrid design: CPU threads run the search and batch heuristic calls to the GPU. Specific speedups were not extracted. — [arXiv 2507.11916](https://arxiv.org/html/2507.11916v2)
- K-Focal Search batch-evaluates DeepCubeA's heuristic on GPU over nodes in the FOCAL list. — [AAAI 2022](https://cdn.aaai.org/ojs/21785/21785-77-25828-1-2-20220717.pdf)

### Inferences
- The pattern that fits this project: CPU search plus a GPU-batched learned scorer. The CPU runners (beam/width search, LNS, GA) propose many candidate edits or partial machines. The GPU scores them in batches of thousands with a small network (predicted final Sum, or predicted "completes the product") before the exact Rust simulator verifies only the top-k. The network then acts as a filter or prior, not a policy over thousands of steps, so the horizon problem that killed AlphaZero does not apply.
- At the measured 28k network evals/s, a surrogate is worth it only if it replaces simulator calls costing more than about 24 cores / 28k/s, or about 0.85 ms of CPU time each. Many Opus Magnum evaluations cost 0.1-10 ms, so the benefit is large for slow machines and marginal for fast ones. A much smaller MLP or GNN than the 7M transformer would give far higher throughput; batch-1024 inference of a 100k-1M parameter model can plausibly exceed 10^6 evals/s per 4090 (estimate, not measured here).
- Neural LNS maps onto Opus Magnum directly. Destroy = pick a region (one arm and its tape, a tape segment, a glyph and the arms around it, a track). Repair = the existing CPU search or planner on that small subproblem. Training data comes from the project's own CPU runs: logging which destroys led to improvements gives imitation labels without long-horizon RL. Song 2020's finding that random LNS is already strong suggests building the LNS loop first, then adding a learned selector.
- Data needs: Song 2020 and Wu 2021 both train per problem distribution and test on held-out instances of the same family. Generalizing across very different puzzles probably needs either many puzzles in training or puzzle-specific fine-tuning. I did not find their sample counts in this pass.
- Surrogates must stay filters: the exact simulator, and omsim for new machine kinds, must keep the final say, consistent with project rules.

### Gaps
- Exact numbers from the Song 2020 and Wu 2021 tables (objective gaps, training-set sizes, wall-clock) were not extracted.
- No published surrogate-assisted search was found for program or machine design with a cycle-accurate simulator (e.g. Zachtronics-like or assembly-superoptimization with learned cost models) in this pass.
- No Bayesian-optimization-over-discrete-structures results were gathered. BO typically targets evaluation budgets of hundreds to thousands, far below the project's 10^3-10^5 evals/s, so it is likely a poor fit (inference).

## 4. GFlowNets / diffusion for discrete structure generation: maturity and sample efficiency

### Takeaway
GFlowNets remain research-grade. On the main sample-efficiency benchmark (PMO, molecular design), classical methods, including genetic algorithms, often beat them. The best reported results come from hybrids that bolt a GA onto GFlowNet training. Do not make a GFlowNet the core of an Opus Magnum solver.

### Cited Findings
- The authors of Genetic-guided GFlowNets (NeurIPS 2024, arXiv 2402.05961) note that "classical algorithms often outperform recently proposed methods such as GFlowNets when the sample efficiency is considered" on the PMO benchmark. — [arXiv 2402.05961](https://arxiv.org/pdf/2402.05961v2.pdf), [NeurIPS 2024 paper](https://proceedings.nips.cc/paper_files/paper/2024/file/4b25c000967af9036fb9b207b198a626-Paper-Conference.pdf)
- Genetic GFN combines GA-based exploration with GFlowNet training. It reports a state-of-the-art PMO total AUC Top-10 score of 16.213 across 23 oracles, and fewer reward calls for SARS-CoV-2 inhibitor design. These are the authors' own results. — [arXiv 2402.05961](https://arxiv.org/pdf/2402.05961v2.pdf)
- Shen et al. (ICML 2023) improved GFlowNet training: it reaches target mean reward significantly faster than standard trajectory balance (TB) and MaxEnt on Bag, SIX6, PHO4, QM9 and sEH. These are small, short-horizon construction tasks. — [PMLR v202](https://proceedings.mlr.press/v202/shen23a.html)

### Inferences
- GFlowNets build an object step by step, so they share AlphaZero's horizon and credit-assignment problem when the object is a long instruction tape. Their tested domains (molecules, bit strings, sequences of about 8-100 tokens) are short.
- A GFlowNet (or discrete diffusion model) might fit as a layout proposer, sampling diverse small layouts (arms, glyphs, I/O placement) proportional to exp(-predicted Sum), with tapes filled in by the CPU solvers. This is speculative, and the PMO evidence says a GA over layouts is a strong baseline to beat first.

### Gaps
- No independent 2025-2026 benchmark comparing GFlowNets with GA/LNS on combinatorial design was found.
- Discrete diffusion for program or machine design was not covered in this pass. No results were gathered.

## 5. Practical recommendation: the most promising way to turn 2x RTX 4090 into solution quality for a rule-heavy simulator

### Takeaway
Do not port the simulator to the GPU, and do not use the GPU as the search engine. Keep the exact Rust simulator and search loop on the 24 cores. Use the GPUs for batched inference of small learned models that make short-horizon decisions: a surrogate or value filter for candidate machines, and a learned destroy selector for LNS. Train them by supervised or imitation learning on the CPU runners' own logs. The evidence: GPU speedups for rule-heavy simulators are measured against Python, GPU metaheuristic gains collapse for irregular fitness, and the big wins in learned search (DeepCubeA BWAS, neural LNS) all come from batching neural scoring around a conventional search.

### Cited Findings
- Headline GPU simulator speedups (Pgx 10-100x, Craftax 169-257x) are against Python baselines, and the slowest Pgx game reaches about 10^5 steps/s per A100. — [Pgx HTML v4](https://arxiv.org/html/2303.17503v4), [Craftax site](https://craftaxenv.github.io)
- `vmap` turns batched conditionals into `select`, so every branch runs. — [JAX lax.cond docs](https://docs.jax.dev/en/latest/_autosummary/jax.lax.cond.html)
- GPU EAs lose to a 16-core CPU at population N < 256 (2080 Ti), and gain little for low-arithmetic-intensity or irregular-memory algorithms. — [arXiv 2601.18446v2](https://arxiv.org/html/2601.18446v2)
- Random LNS already beats Gurobi on many instances, and a learned selector improves on it. — [Song et al. 2020](https://arxiv.org/abs/2004.00422v2); learned destroy policies beat SCIP and Gurobi at equal time — [Wu et al. 2021](https://arxiv.org/pdf/2111.03466.pdf)
- Batched GPU heuristic scoring inside a best-first search (BWAS) reaches about 10^5-10^6 nodes/s, and putting it fully on GPU gives about 12x over CPU-orchestrated BWAS. — [GPUAStar slides](https://cse.sc.edu/%7Eforesta/assets/files/GPUAStar_slides.pdf)

### Inferences (ranked plan)
1. **Neural LNS on CPU, learned destroy on GPU (most promising).** First build an LNS loop: destroy a region (arm plus tape segment, glyph neighborhood, track), repair it with the existing A*/width search/STOKE tightening on the small subproblem, and verify with the exact simulator. Measure random-destroy LNS against current runners. Then log (state, destroy choice, improvement) from runs across many puzzles and train a small GNN or transformer by imitation (as in Song 2020) to rank destroy choices. Each decision is one step, so there is no long-horizon credit assignment. The ML side and the classical side share one loop, as the project rule requires.
2. **Learned value/surrogate filter for beam and width search (BWAS-style).** The CPU expands candidates, the GPU scores batches of 1k-10k with a small model predicting final Sum or feasibility, and only the top-k reach the exact simulator. The break-even is roughly a simulator call costing more than (24 cores / network evals/s). It is clearly profitable on slow machines (above about 1 ms), and becomes profitable more broadly if the model is shrunk to reach 10^5-10^6 evals/s instead of the 28k/s of the 7M transformer.
3. **CPU parallel tempering or replica exchange** across the 24 cores, using the existing structural mutation operators. It is cheap to try, needs no GPU, and the literature shows PT's value is algorithmic (escaping local minima), while its GPU advantage applies only to regular lattice models.
4. **Not recommended as the core:** a JAX or CUDA port of the simulator (expect at most about 1-3x over 24 cores, a second simulator to keep matched with omsim, and branch-heavy rules), evosax/EvoJAX/EvoX (built for continuous vectors), GFlowNets (classical GAs often more sample-efficient), and Bayesian optimization (built for tiny evaluation budgets).
- Cheap first tests, consistent with project cost rules: (a) random-destroy LNS against the current best runner on a fixed puzzle set for 1 machine-hour; (b) log 10^6 (candidate, final Sum) pairs from existing runs and check a small model's offline rank correlation and top-k recall before wiring it into search.

### Gaps
- No direct published example of GPU-batched learned scoring around an exact CPU program or machine simulator, specifically for game-puzzle solution optimization, was found. The recommendation extrapolates from DeepCubeA/BWAS and ILP neural LNS.
- The 4090 inference throughput for a small surrogate is an estimate, not a measurement. It should be benchmarked on this machine with padded batches against plain float32 outputs, per project rules.
