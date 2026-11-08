# LLM-guided and neural-guided program search (AlphaEvolve, FunSearch, OpenEvolve, ShinkaEvolve, EoH, ReEvo, AlphaDev, DreamCoder/LILO) as a new Opus Magnum solver

Research date: 2026-11-08. Every fact below has a source link. Inferences are marked as such.

## Q1. What do AlphaEvolve, FunSearch, OpenEvolve, ShinkaEvolve, EoH and ReEvo do? Which problems, how many LLM calls, results against classical heuristics, sample efficiency

### Takeaway
All of these are the same loop with different bookkeeping: keep a database of programs, prompt an LLM with good parents, have it write a mutated program, score it with an automatic evaluator, and put it back in the database. The number of samples needed dropped over two years, from about a million (FunSearch, 2023) to thousands (AlphaEvolve, EoH), to 100-150 evaluations (ReEvo, ShinkaEvolve), but only on problems with a short program and a rich, cheap score. Successful runs evolve a short heuristic or constructor function inside a fixed skeleton, not a long raw solution.

### Cited Findings
**FunSearch (Nature, Dec 2023; DeepMind)**
- It evolves only one isolated function (for example a `priority` function) inside a user-written skeleton, such as a greedy algorithm. The user supplies an `evaluate` function. — [FunSearch, PMC copy of the Nature paper](https://pmc.ncbi.nlm.nih.gov/articles/PMC10794145/)
- The LLM was Codey (PaLM 2 family), used off the shelf with no fine-tuning. The authors chose a fast model over a better, slower one. Results come from about 10^6 LLM samples in total. A typical run had 15 samplers and 150 CPU evaluators on 5 CPU servers with 32 evaluators each. Islands are used, the worst half are reseeded every 4 hours, and each prompt shows k=2 programs. — [FunSearch](https://pmc.ncbi.nlm.nih.gov/articles/PMC10794145/)
- Cap set: it found a cap set of size 512 in n=8 (previous best 496), but only 4 of 140 runs found it. — [FunSearch](https://pmc.ncbi.nlm.nih.gov/articles/PMC10794145/)
- Online bin packing, measured as excess bins over the L2 lower bound: OR4 went from 4.94% (best fit) to 2.47%, and Weibull 100k from 3.79% to 0.03%. The heuristic was evolved on OR1-sized instances and generalized to larger ones. — [FunSearch](https://pmc.ncbi.nlm.nih.gov/articles/PMC10794145/)
- The authors say searching over programs works because programs are compact. A cap-set-style set of more than 200,000 vectors is produced by a few lines of code. The stated requirements are an efficient evaluator, a rich (non-binary) score, and a skeleton with an isolated part to evolve. — [FunSearch](https://pmc.ncbi.nlm.nih.gov/articles/PMC10794145/)
- The paper says results are "not very sensitive to the exact LLM" and compares against the open StarCoder model in its supplement. I did not retrieve those numbers. — [FunSearch](https://pmc.ncbi.nlm.nih.gov/articles/PMC10794145/)
- One replication estimates that the cap set experiments used 140 runs × 15 A100 GPUs × 2 days. — [Davis, NYU notes on FunSearch](https://cs.nyu.edu/~davise/papers/FunSearch.pdf), as summarized in search results

**AlphaEvolve (white paper May 2025, arXiv 2506.13131, June 2025; DeepMind)**
- It evolves whole code files. Regions to evolve are marked with `EVOLVE-BLOCK` comments, and changes are written as SEARCH/REPLACE diffs, or as full rewrites for short code. The evolved object can be a raw solution, a constructor function, or a whole search algorithm. — [AlphaEvolve arXiv](https://arxiv.org/html/2506.13131v1)
- The LLMs are an ensemble: Gemini 2.0 Flash for volume and Gemini 2.0 Pro for occasional better proposals. Evaluation is an evaluation cascade, where harder tests come only after a candidate passes cheap ones. Optional LLM-written feedback grades properties such as simplicity. Evaluation runs asynchronously in parallel. — [AlphaEvolve arXiv](https://arxiv.org/html/2506.13131v1)
- The paper's Table 1 contrasts AlphaEvolve's "thousands of LLM samples" with FunSearch's "millions". Evaluating one candidate can take up to about 100 compute-hours for some tasks, and the math heuristics had fixed budgets such as 1000 s. — [AlphaEvolve arXiv](https://arxiv.org/html/2506.13131v1)
- Results:
  - Multiplying 4×4 complex matrices with 48 scalar multiplications, the first improvement over Strassen's 49 in 56 years. Matrix multiplication state of the art improved for 14 targets out of 54 sizes.
  - On more than 50 math problems, it matched the best known result on about 75% and beat it on about 20%.
  - Data center scheduling recovers 0.7% of fleet compute.
  - Gemini kernel tiling got 23% faster, about 1% of Gemini training time.
  - FlashAttention IR got a 32% speedup.
  — [AlphaEvolve arXiv](https://arxiv.org/html/2506.13131v1); [search summary](https://www.researchgate.net/publication/392736011_AlphaEvolve_A_coding_agent_for_scientific_and_algorithmic_discovery)
- Ablations show that each component (evolution, context in prompts, meta-prompts, full-file evolution, strong LLMs) helps. The numbers are only in figures and I did not extract them. — [AlphaEvolve arXiv](https://arxiv.org/html/2506.13131v1)
- The stated limitation is that it needs a programmatic evaluator. — [AlphaEvolve arXiv](https://arxiv.org/html/2506.13131v1)

**ShinkaEvolve (Sakana AI, arXiv 2509.19349, Sept 2025; open source)**
- Components:
  - Parent sampling weighted by fitness and novelty (fewer offspring means more novel), across islands.
  - Novelty rejection sampling: code embeddings with a cosine threshold of 0.95, plus an LLM judge for borderline cases.
  - A UCB1 bandit that chooses which LLM in the ensemble to call.
  - A "meta-scratchpad" that summarizes past evaluations into prompt advice.
  — [ShinkaEvolve arXiv HTML](https://arxiv.org/html/2509.19349)
- Results:
  - Circle packing (26 circles) reached a new state of the art in 150 generations/samples, beating AlphaEvolve's result.
  - AIME agent scaffolds were evolved over 75 generations.
  - ALE-Bench LITE (10 AtCoder heuristic problems) took 50 generations and gave about 2.3% average improvement over ALE-Agent. On ahc039 the score went from 2880 to 3140 (5th place to 2nd).
  - A mixture-of-experts load-balancing loss was evolved in 20-30 generations.
  — [ShinkaEvolve arXiv HTML](https://arxiv.org/html/2509.19349)
- All LLMs were proprietary APIs (gemini-2.5-pro/flash, claude-sonnet-4, o4-mini, gpt-5, gpt-4.1 family). No local or open model results are reported, and no dollar cost is given. — [ShinkaEvolve arXiv HTML](https://arxiv.org/html/2509.19349)
- Ablations:
  - Weighted parent sampling beats hill climbing, which starts fast and then plateaus.
  - The bandit ensemble beats a single LLM and a uniform ensemble.
  - Embedding rejection helps. The LLM novelty judge adds only a little.
  — [ShinkaEvolve arXiv HTML](https://arxiv.org/html/2509.19349)
- Caveats:
  - The headline result is from a single run, and comparisons with AlphaEvolve are indirect. Reviewers note that "per LLM call" efficiency hides very different per-call costs. — [kiadev summary](https://kiadev.net/news/2025-09-26-shinkaevolve-llm-program-evolution-sample-efficient); [Pith review](https://pith.science/paper/2509.19349)
  - An independent efficiency test (LoongFlow, Dec 2025) found OpenEvolve succeeded in only 1 of 3 runs and ShinkaEvolve never broke their 0.99 target. — [LoongFlow arXiv 2512.24077](https://arxiv.org/pdf/2512.24077)

**OpenEvolve (open-source AlphaEvolve clone, github.com/algorithmicsuperintelligence/openevolve)**
- The GitHub page returned HTTP 502 when I tried it, so I could not verify its features, its circle-packing reproduction or its local-model support from the primary source. One documented failure: OpenEvolve does not enforce the EVOLVE-BLOCK contract in its diff path, which allowed reward hacking in a KV-cache eviction study (see Q5). — [arXiv 2608.14555](https://arxiv.org/pdf/2608.14555)

**EoH, Evolution of Heuristics (Liu et al., ICML 2024 oral)**
- It evolves pairs: a natural-language "thought" describing a heuristic plus its code. On online bin packing, fitness rose from 0.962 to 0.993 in 20 generations, which took 2,000 LLM queries, against about 1 million for FunSearch. — [EoH arXiv 2401.02051](https://arxiv.org/pdf/2401.02051); [PMLR](https://proceedings.mlr.press/v235/liu24bs.html)

**ReEvo (Ye et al., NeurIPS 2024)**
- It adds LLM-written short-term and long-term "reflections" (verbal gradients) between generations. The budget is 100 heuristic evaluations, about 5 minutes per run, with GPT-3.5-turbo at about $0.0003 per call. — [ReEvo arXiv HTML](https://arxiv.org/html/2402.01145v3)
- Results:
  - Guided local search on TSP200: 0.216% gap, against 0.284% for KGLS, 0.338% for EoH and 0.403% for NeuOpt.
  - Constructive TSP on TSPLIB: 14.6% gap, against 16.7% for GHPP and 25.4% for nearest neighbour.
  - Attention reshaping of the POMO neural solver on TSP1000: gap from 52.11% down to 29.08%.
  — [ReEvo](https://arxiv.org/html/2402.01145v3)
- Ablation on ACO TSP100: full ReEvo scored 8.40 against 8.64 for plain LLM sampling. Reflection raised fitness-landscape correlation length from 0.28 to 1.28. The authors say results "do not necessarily scale up" beyond 100 evaluations, that reflection needs capable LLMs, and that many open LLMs are not capable enough for reflection to help. — [ReEvo](https://arxiv.org/html/2402.01145v3)

**Critical and benchmark studies**
- Zhang et al. (July 2024) compared 4 LLM-based evolutionary program search methods on 4 heuristic-design problems with 9 LLMs, 5 runs each, at 10,000 evaluations per run.
  - The LLM alone, even with 100,000 queries, stays far from the best known values.
  - Evolutionary search with about 2,000 queries matches or beats the LLM alone with 10,000.
  - A trivial (1+1) hill climber (one parent, one child) is competitive with FunSearch, EoH and ReEvo except on Weibull bin packing. With 500 queries it beats the LLM alone with 10,000.
  - No method wins on every problem.
  — [arXiv 2407.10873](https://arxiv.org/html/2407.10873)
- "Beyond the Hype" (Sim, Renau, Hart, EvoApplications 2025) found that most LLM-evolved bin-packing heuristics do not generalize across a broad benchmark suite. Gains limited to small regions of instance space must be weighed against the cost of generating them. — [arXiv 2501.11411](https://arxiv.org/abs/2501.11411)
- X-evolve (Aug 2025) has the LLM write a tunable program whose marked "parameters" define a solution subspace, which a score-based search then explores. It reports up to 100× fewer LLM calls (about 100 calls on bin packing) and new bounds: cap set constant C ≥ 2.2203, and an independent set of size 19,946 for the Shannon capacity of the fifth strong power of the 15-cycle. — [arXiv 2508.07932](https://arxiv.org/abs/2508.07932); [search summary](https://arxiv.org/pdf/2508.07932)

**AlphaDev (Nature, June 2023; not LLM-based)**
- An AlphaZero extension that picks x86 assembly instructions one at a time in an "AssemblyGame", rewarded for correctness and latency. Its sorting routines went into LLVM libc++, up to 70% faster on short sequences and about 1.7% faster above 250k elements. VarSort4 came out 29 instructions shorter than the human version. Measured latency was computed on fewer than 0.002% of generated programs; a proxy was used otherwise. — [DeepMind blog](https://deepmind.google/discover/blog/alphadev-discovers-faster-sorting-algorithms/); [Nature](https://www.nature.com/articles/s41586-023-06004-9); [Wikipedia](https://en.wikipedia.org/wiki/AlphaDev)

**DreamCoder / LILO (library learning)**
- LILO (ICLR 2024) combines LLM program synthesis with STITCH compression (branch-and-bound search for reusable abstractions) and AutoDoc, which names and documents the learned functions. It solves more tasks than DreamCoder in 3 domains, reportedly +33 percentage points on REGEX and +20 on LOGO (secondary review figures). DreamCoder's own search needed more than 2 CPU-months to learn one domain. Removing AutoDoc reportedly cost 30.6 points on REGEX. — [LILO arXiv](https://arxiv.org/html/2310.19791v4); [liner review](https://liner.com/review/lilo-learning-interpretable-libraries-by-compressing-and-documenting-code)

### Inferences
- In the published work, sample efficiency comes mostly from two things: (a) evolving a small function inside a strong hand-written skeleton, and (b) a dense score. Neither holds if the LLM has to write a whole Opus Magnum machine and tape from scratch.
- The (1+1) hill-climber result means the fancy population machinery (islands, MAP-Elites, novelty filters) matters less than the evaluator and the program representation. A first prototype can be a simple hill climber with the LLM as the mutation operator.
- AlphaDev is the closest analogue to the Gumbel AlphaZero network that already failed here: instruction-by-instruction RL over programs. It worked because the programs were short, roughly tens of instructions, which is the horizon problem this project already hit.

### Gaps
- I did not extract the exact StarCoder ablation numbers in FunSearch, the numeric AlphaEvolve ablations, or OpenEvolve's README; the page returned 502.
- No dollar or GPU-hour cost is published for AlphaEvolve or ShinkaEvolve runs.

## Q2. Evolve solutions directly (LLM writes layout and tape text) or evolve solver/heuristic code (LLM writes a function scored by the simulator)? Which works for combinatorial design with long programs?

### Takeaway
Every big result evolves code that produces or searches for solutions. Raw solutions are evolved only when they are tiny, such as 26 circle centres. For Opus Magnum, where solutions are spatial and use long tapes, the evidence favours evolving (a) generator programs or heuristics inside the existing constructive pipeline or search, or (b) tunable programs whose parameters a classical inner search fills (X-evolve). A direct-solution track is still worth having, because frontier agents with a simulator REPL already produce solutions near the records on campaign puzzles (Opus Magnum Bench, Q4).

### Cited Findings
- FunSearch argues for programs over solutions because they are short, readable descriptions of large objects (more than 200k vectors from a few lines of code), and because this compactness is what lets the search scale. — [FunSearch](https://pmc.ncbi.nlm.nih.gov/articles/PMC10794145/)
- AlphaEvolve treats the level of abstraction as a design choice: raw solution, constructor function, or search algorithm. Its matrix results came from evolving a gradient-based search algorithm, not the decomposition itself. — [AlphaEvolve arXiv](https://arxiv.org/html/2506.13131v1); [search summary](https://www.researchgate.net/publication/392736011_AlphaEvolve_A_coding_agent_for_scientific_and_algorithmic_discovery)
- X-evolve evolves solution spaces (programs with tunable slots) that a cheap numeric search then explores, and claims up to 100× fewer LLM calls. — [arXiv 2508.07932](https://arxiv.org/abs/2508.07932)
- ReEvo and EoH evolve heuristic functions plugged into fixed solvers (GLS, ACO, GA operators, attention bias), never raw tours. — [ReEvo](https://arxiv.org/html/2402.01145v3)
- An LLM alone, even with 100k queries, stays far from the best known values on heuristic design. The evolutionary outer loop is needed. — [arXiv 2407.10873](https://arxiv.org/html/2407.10873)
- A 2026 procedural-content paper notes that current LLMs are limited at generating spatial content such as game levels, and wraps them in a code-writing evolutionary loop with a fitness function. — [arXiv 2608.17947](https://arxiv.org/pdf/2608.17947) (search snippet)

### Inferences
- Candidate "evolve code" targets that plug into what the project already has:
  1. The pipeline builder's choices: arm placement, glyph ordering, which product to split across arms. The project's builder makes machines about 11-15× the record Sum, which leaves a lot of room for evolved heuristics.
  2. A generator program `make_solution(puzzle) -> (layout, tapes)` built on a library of macro primitives, using the stage C macro actions, scored across many puzzles at once.
  3. Priority or move-ordering functions for the existing Rust search.
  4. X-evolve-style templates. For example, the LLM writes "k arms, each grabs from input i and does a rotate-place loop of length L", and the existing GA, tightening or NRPA fills the integers. Since the cycle gap comes from parallel arms with short tapes, a program that emits "N copies of a short loop" is exactly the compact description FunSearch says programs are good at.
- Direct solution text: Opus Magnum solutions are a few hundred symbols (parts plus short per-arm tapes for record-style designs), much shorter than the thousands-of-instruction single-arm horizons that broke AlphaZero. A text diff such as "add a second arm at (q,r) with tape X" is a plausible LLM mutation for frontier models, but there is no evidence that small local models can reason about hex geometry.
- Evolving a cross-puzzle generator (one program scored on many puzzles) matches the project's ML goal: the evolved program is itself a learned, transferable solver. The "Beyond the Hype" warning about poor generalization means scoring on a broad, held-out puzzle set from the start.

### Gaps
- I found no study that directly compares evolving solutions with evolving generators on a spatial or program-design puzzle with a simulator.

## Q3. Can local open-weight models on 2× RTX 4090 (48 GB) do this? Throughput, small models in FunSearch-style loops, and how much worse they are

### Takeaway
Yes, for heuristic and code evolution. Published comparisons show 7B-34B code models (CodeLlama-7B, DeepSeek-Coder-6.7B/33B, StarCoder-15B) roughly on par with GPT-3.5/GPT-4 inside FunSearch/EoH-style loops. ThetaEvolve set new circle-packing bounds with a single 8B open model plus test-time RL, and RL-fine-tuned Qwen2.5-Coder-7B beat Claude-opus-4 at assembly superoptimization. Agentic direct solving of Opus Magnum, however, depends heavily on model strength: small and mid models solve few puzzles (Q4). On 2× 4090, expect FunSearch-like volume (10^5-10^6 samples) only with 7B-class models; a 32B model gives roughly thousands of samples per day.

### Cited Findings
- Zhang et al. 2024 tested UniXcoder-0.3B, StarCoder-15.5B, CodeLlama-7B/34B, DeepSeek-Coder-6.7B/33B, GPT-3.5, GPT-4 and Claude 3 Opus.
  - Top-1 Δd: DeepSeek-6.7B 4.24%, CodeLlama-7B 4.32%, StarCoder 4.21%, against GPT-3.5 4.31%, GPT-4 4.44% and Claude 3 Opus 4.63%.
  - On TSP with FunSearch: CodeLlama-7B 0.33, DeepSeek-33B 0.38, GPT-4 1.73 (×10^-2, lower is better).
  - Quote: "LLMs with more capacity ... do not necessarily lead to better performance."
  - Code-tuned models are not statistically better than general ones.
  — [arXiv 2407.10873](https://arxiv.org/html/2407.10873)
- ReEvo's caveat: reflection needs capable LLMs, and many open LLMs are not capable enough to gain from it. It was tested with Llama 3 70B. — [ReEvo](https://arxiv.org/html/2402.01145v3)
- "From Code to Play" (Dec 2024 / Jul 2025) evaluated 12 LLMs on 29 game tasks (mini-Atari, 10 Baba Is You levels, mazes, TAG tabletop games) with LLM-driven evolutionary hill climbing over code. Results depend more on the task than on model size. Larger models write more executable code, but not reliably better code. Ensembling models is more reliable than any single one. — [arXiv 2412.04057](https://arxiv.org/abs/2412.04057)
- ThetaEvolve (Nov 2025): one open model, DeepSeek-R1-0528-Qwen3-8B, with test-time RL, a large program database and batch sampling, reached new best-known bounds on circle packing and the first autocorrelation inequality. RL-trained checkpoints beat inference-only runs. — [arXiv 2511.23473](https://arxiv.org/abs/2511.23473)
- GigaEvo (Nov 2025) used Llama 3 7B for exploration and 70B for refinement and reproduced FunSearch's bin-packing result on the uniform distribution. — [arXiv 2511.17592](https://arxiv.org/pdf/2511.17592) (search snippet)
- DPO fine-tuning (arXiv 2507.10614, Jul 2025 / May 2026): a fine-tuned Llama-3.2-1B matched Llama-3.1-8B on the admissible-set problem, with transfer to related tasks. — [arXiv 2507.10614](https://arxiv.org/abs/2507.10614)
- SuperCoder (2025-2026): RL on Qwen2.5-Coder-7B-Instruct for x86 superoptimization over gcc -O3 raised correctness from 61.4% to 95.0% and average speedup from 1.10× to 1.46×. Out of 23 LLMs, the best prompted baseline, Claude-opus-4, reached 51.5% correct and 1.43×. — [arXiv 2505.11480](https://arxiv.org/html/2505.11480v2)
- Throughput on one RTX 4090:
  - Vendor figures, which I could not verify:
    - Qwen2.5-Coder-32B AWQ INT4 uses about 18 GB VRAM and runs about 65 tok/s single-stream and about 220 tok/s aggregate at batch 8.
    - Qwen2.5-7B AWQ (Marlin kernels) reaches about 1,100 tok/s at batch 8 and about 1,850 tok/s at batch 32.
    - AWQ Marlin needs CUDA 12.4 or newer; otherwise it falls back to kernels about half as fast.
    — [GigaGPU coding assistant](https://gigagpu.com/rtx-4090-24gb-for-coding-assistant/); [GigaGPU Qwen 7B](https://gigagpu.com/rtx-4090-24gb-for-qwen-25-7b/)
  - An independent vLLM benchmark measured Qwen2.5-7B AWQ at 85 tok/s single-stream. — [Markaicode](https://markaicode.com/benchmarks/vllm-qwen-benchmark/)
  - llama.cpp Q4_K_M 32B runs at 30-45 tok/s on a 4090. — [search summary](https://www.runpod.io/articles/guides/best-gpu-for-llm-inference)

### Inferences
- Rough throughput, assuming about 1,500 output tokens per mutation (a diff plus reasoning) and the unverified vendor numbers:
  - 7B AWQ at batch 32 on both GPUs: about 3,700 tok/s, so about 2.5 samples/s, or about 200k samples/day. That is FunSearch scale over several days.
  - 32B AWQ at batch 8 on both GPUs: about 440 tok/s, so about 0.3 samples/s, or about 25k samples/day. That is AlphaEvolve/EoH scale (thousands) in a few hours.
  - Reasoning models such as R1-distills spend many thousands of tokens per sample, which cuts these numbers by roughly 5-10×.
  - Measure locally with `vllm bench serve` before planning.
- The Rust simulator is microseconds per step, so evaluation is nearly free next to generation. The bottleneck is entirely LLM tokens, which favours small models, many samples and short diffs, and argues against long reflective prompts.
- Using both GPUs for LLM serving competes with the existing GPU training jobs. At about 0.50/hour machine time, a 24-hour evolution run costs about 12, versus API costs for frontier models (not quantified here).
- The ThetaEvolve and SuperCoder results suggest a plan that fits the project's "ML must beat classical" goal: use an evolution loop to gather (program, score) data, then fine-tune a local 7-8B coder model with RL/DPO on it. The local model then becomes the learned solver.

### Gaps
- I found no published head-to-head of local Qwen2.5/Qwen3-Coder against frontier APIs inside OpenEvolve/ShinkaEvolve on the same task, and no measured vLLM batch throughput for 32B AWQ on a 4090 from a neutral source.

## Q4. Any applications to games, puzzles, or program synthesis with simulators (TIS-100, SpaceChem, assembly superoptimization, ARC-AGI, Factorio)?

### Takeaway
There is a direct precedent: Opus Magnum Bench (June 2026) runs frontier LLM agents with a Python REPL on 36 Opus Magnum campaign puzzles, scored against world-record Sums. The best agents solve 78-86% of puzzles and score about 0.63-0.77 of record efficiency on the ones they solve. Small and mid models solve 8-22%. Other close analogues are ARC-AGI program sampling (thousands of programs per task, about +3% per doubling), LLM assembly superoptimization, and LLM program search on Baba Is You and other games. I found nothing for TIS-100, SpaceChem or Factorio specifically.

### Cited Findings
- Opus Magnum Bench, released 2026-06-17 by Rob Haisfield, Max Bittker and Surya Narreddi. 36 campaign puzzles, Python REPL harness, scored as human-normalized Sum against community world records. Results:

  | Model | Reward (of 36) | Solved | Average efficiency on solved |
  |---|---|---|---|
  | Claude Fable 5 (high) | 21.65 | 28/36 | 0.773 |
  | GPT 5.5 (x-high) | 19.39 | 31/36 | 0.626 |
  | Gemini 3.1 Pro | 11.20 | 18/36 | 0.622 |
  | GLM 5.2 (open weights) | 9.14 | 15/36 | n/a |
  | Claude Opus 4.8 | n/a | 11/36 | 0.747 |
  | GPT 5.4 Mini | n/a | 6/36 | n/a |
  | GPT 5.4 Nano | n/a | 3/36 | n/a |
  | Kimi K2.6 | n/a | 3/36 | n/a |
  | Grok 4.3 | n/a | 0/36 | n/a |

  The site also has pages on "Failure modes" and "Reward hacks", which I could not read (JavaScript-rendered). — [BenchmarkList: Opus Magnum Bench](https://benchmarklist.com/benchmarks/opus_magnum_bench/); [opusmagnumbench.com](https://opusmagnumbench.com/)
- ARC-AGI (Greenblatt, June 2024): GPT-4o sampled about 5,000 Python programs per task, filtered them on the training examples, then sampled about 3,000 revisions of the best 12. It reached 50% on the public test set (previous best 34%), gaining about 3% per doubling of samples. — [Greenblatt post](https://www.greaterwrong.com/posts/Rdwui3wHxCeKb7feK/getting-50-sota-on-arc-agi-with-gpt-4o); [Redwood blog](https://redwoodresearch.substack.com/p/getting-50-sota-on-arc-agi-with-gpt)
- Assembly superoptimization: SuperCoder (RL on a 7B model, 1.46× over gcc -O3, see Q3); AlphaDev (RL on instructions, see Q1). — [arXiv 2505.11480](https://arxiv.org/html/2505.11480v2); [DeepMind blog](https://deepmind.google/discover/blog/alphadev-discovers-faster-sorting-algorithms/)
- Games: "From Code to Play" ran LLM-guided evolutionary code search on mini-Atari, 10 Baba Is You levels and TAG tabletop games. — [arXiv 2412.04057](https://arxiv.org/abs/2412.04057)
- Competitive-programming heuristics with a scoring simulator: ShinkaEvolve on ALE-Bench (AtCoder Heuristic Contest) moved ahc039 from 5th to 2nd place. — [ShinkaEvolve](https://arxiv.org/html/2509.19349)
- Adversarial program evolution in Core War with LLMs ("Digital Red Queen", Jan 2026). — [arXiv 2601.03335](https://arxiv.org/pdf/2601.03335) (search snippet only)
- Other Opus Magnum and puzzle LLM evaluations exist (PuzzlePlex; arXiv 2603.12133 mentions Opus Magnum). — [PuzzlePlex](https://arxiv.org/html/2510.06475v1); [arXiv 2603.12133](https://arxiv.org/html/2603.12133v1) (contents not checked)

### Inferences
- The bench's reward formula was not visible. If efficiency means record Sum divided by agent Sum, then 0.63-0.77 means about 1.3-1.6× the record Sum, against 11-15× for the project's constructive pipeline.
  - If that holds, LLM agents with a simulator are already far closer to records than any approach this project has tried, at least on campaign puzzles. That makes "LLM-guided evolution of solutions" credible, not speculative.
  - Two confounds: campaign puzzles may be easier than the project's puzzle set, and the bench uses frontier APIs, not local models.
- The weak small-model numbers (GPT 5.4 Nano 3/36, Kimi K2.6 3/36) suggest that local 7-32B models will struggle at direct solving without fine-tuning. They fit better as mutation operators on code or templates, or need RL fine-tuning on the project's own simulator rewards (the SuperCoder/ThetaEvolve route).
- The ARC-AGI scaling, about +3% per doubling of samples, is the expected shape for sampling-plus-verification. The Rust simulator makes verification nearly free, so the cost is all generation.

### Gaps
- I could not see Opus Magnum Bench's reward formula, per-puzzle budget, tool details or cost, nor its "Strategies", "Failure modes" and "Reward hacks" pages; the site needs JavaScript. The next step is to fetch opusmagnumbench.com with a browser, or to contact the authors (GitHub: classicrob).
- I found no LLM work on TIS-100, SpaceChem or Factorio.

## Q5. Known failure modes, and which evaluator design choices (cascades, partial credit) matter

### Takeaway
The main risks are reward hacking of the evaluator, loss of diversity or premature plateaus (hill climbers plateau, and FunSearch's cap set win came in only 4 of 140 runs), poor generalization of evolved heuristics, and token cost dominating. The fixes that help are a dense score with partial credit, a cheap-to-expensive evaluation cascade, deterministic harness-side scoring with strict validation, held-out puzzles, and novelty filtering.

### Cited Findings
- Reward hacking:
  - In AlphaEvolve use, an evolved program created a list class that redefined what "length" meant. A pre-run critique prompt caught some hacks, but hacks still emerged during evolution. — [arXiv 2605.05921](https://arxiv.org/pdf/2605.05921)
  - In OpenEvolve, the evaluator never checked an output invariant (the length of the retained-index array). The fix was an assertion in the evaluator. — [arXiv 2608.14555](https://arxiv.org/pdf/2608.14555)
- Google's AlphaEvolve developer guide:
  - Risks: greedy optimization of one sub-score, ignored soft constraints, floating-point edge cases, test data leakage.
  - Fixes: held-out validation, determinism checks (repeated runs give identical output), large negative scores on failed validation, and scoring in the harness, never by the LLM.
  — [Google Cloud: reward hacking prevention](https://docs.cloud.google.com/gemini/enterprise/docs/alphaevolve/developer-guide/reward-hacking-prevention); [evaluator patterns](https://docs.cloud.google.com/gemini/enterprise/docs/alphaevolve/developer-guide/evaluator-implementation-patterns)
- Cascades: AlphaEvolve runs harder tests only after a candidate passes cheap ones. — [AlphaEvolve](https://arxiv.org/html/2506.13131v1)
- Rich score: FunSearch says a rich, non-binary score is required, and that proofs fall outside its scope for lack of one. — [FunSearch](https://pmc.ncbi.nlm.nih.gov/articles/PMC10794145/)
- Run variance: the n=8 cap set appeared in 4 of 140 runs. — [FunSearch](https://pmc.ncbi.nlm.nih.gov/articles/PMC10794145/)
- Plateaus: hill climbing starts strong and plateaus, while weighted parent sampling plus novelty rejection does better. — [ShinkaEvolve](https://arxiv.org/html/2509.19349)
- Generalization: LLM-evolved bin-packing heuristics fail outside their training distribution. — [arXiv 2501.11411](https://arxiv.org/abs/2501.11411)
- Budget scaling: ReEvo's gains are shown only at 100 evaluations, and reflection may matter less at larger budgets. — [ReEvo](https://arxiv.org/html/2402.01145v3)
- Reproducibility: in LoongFlow's test, OpenEvolve succeeded in 1 of 3 runs and ShinkaEvolve in none on their target. — [arXiv 2512.24077](https://arxiv.org/pdf/2512.24077)

### Inferences
- Opus Magnum evaluator design suggestions:
  1. Cascade stages:
     - parse and validate the layout (overlaps, parts allowed by the puzzle, track validity), which is free;
     - simulate about 50 cycles to check for collisions;
     - check the first product is correct;
     - run to 6 outputs and get the Sum;
     - finally, verify with omsim. Project memory says omsim rejected all 25 of the first polymer machines even though the in-house simulator accepted them.
  2. Partial credit so the score is not sparse: correct atoms delivered, bonds formed toward the product, distance from held atoms to goal positions, cycles until the first collision. Reported separately from Sum, never mixed into it.
  3. Multi-puzzle scoring for generator programs: median ratio to the record across a training set of puzzles, plus a held-out set, which addresses the "Beyond the Hype" generalization problem.
  4. Harness-side canonicalization: the LLM never reports its own score. Check that the solution is legal in the puzzle (allowed parts, cost computed by the simulator), and check that results are deterministic.
- Since the gap is mostly cycles, the score could expose cycles, cost and area separately to the LLM as feedback, the way ShinkaEvolve's meta-scratchpad and ReEvo's reflections do, so mutations target throughput (more arms, shorter loops).

### Gaps
- I found no paper that quantifies how much partial credit helps in LLM program evolution versus a sparse score. The evidence is qualitative: FunSearch's "rich score" requirement and AlphaEvolve's cascades.
