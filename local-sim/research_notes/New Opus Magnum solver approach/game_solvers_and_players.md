# Automated solvers for Zachtronics and construction games, and how human record setters work

Research date: 2026-11-08. About 20 searches and fetches. Several pages render client-side (opusmagnumbench.com, zlbb.faendir.com) or timed out (the GitHub page for F43nd1r/zlbb), so their details are missing; see the Gaps sections.

## Q1. Opus Magnum automated optimizers beyond OpusSolver, and how they compare with records

### Takeaway
No public automated Opus Magnum solver I found comes near record quality. The tools that exist are simulators/validators (omsim, omclone), narrow constructive generators (OpusSolver, the Fandalah "bonded-pair-v1"), and a new LLM-agent benchmark (Opus Magnum Bench, June 2026). In that benchmark the best agent reaches about 60% of the human-normalised score and beats no world record. The leaderboard bot only processes and validates submissions. It does not search for solutions.

### Cited Findings
- **omsim** (ianh): a simulator that checks a solution against a puzzle file from the command line. It also builds a shared library (`libverify`, documented in verifier.h) meant for bots to call. Its README lists one unimplemented feature, conduit cloning. — [omsim GitHub](https://github.com/ianh/omsim), [README](https://github.com/ianh/omsim/blob/master/README)
- **OpusSolver** (gtw123): an autosolver built for the 24-Hour Challenge puzzles. It cannot solve puzzles with repeating molecules, puzzles with several large reagents, and some other cases. It uses omsim's libverify. — [OpusSolver GitHub](https://github.com/gtw123/OpusSolver)
- **Fandalah-tech/opus-magnum-pattern-library** (newer Python toolchain with simulator, parser and "autonomous solution generator"):
  - Its own simulator (`opus_engine`) completes 108 of 108 imported campaign solutions, with 0 engine errors. It uses omsim as an external check.
  - The first generator, `bonded-pair-v1`, is "intentionally narrow". It handles only two singleton reagents, a two-atom product, a calcification, a bonder and a single-arm pattern. It works by building a manufacturing graph, assigning reagent atoms to product atoms, then instancing a rotated and translated mechanism and validating it.
  - First autonomous solve: P007 Stabilized Water, validated by omsim.
  - Cost, cycles and area optimisation are listed as future work. No scores against records are reported, and the page gives no dates. — [README](https://raw.githubusercontent.com/Fandalah-tech/opus-magnum-pattern-library/main/README.md), [repo](https://github.com/Fandalah-tech/opus-magnum-pattern-library)
- **ssk97/omclone**: runs solutions with a UI aimed at long-tape solves. It is "heavily influenced by omsim". It is not a search tool. — [omclone](https://github.com/ssk97/omclone)
- **MasonCompress/opus-magnum-puzzle-solver-assistant**: a manual design and planning helper that tracks cost, cycles and area. It does not search automatically. — [repo](https://github.com/MasonCompress/opus-magnum-puzzle-solver-assistant)
- **Opus Magnum Bench** (Rob Haisfield, Max Bittker, Surya Narreddi; launched 2026-06-17):
  - Frontier LLM agents solve the 36 campaign puzzles through a Python REPL with hex coordinates and no vision. Scores are human-normalised against community world records. — [BenchmarkList](https://benchmarklist.com/benchmarks/opus_magnum_bench/), [Haisfield on X](https://x.com/RobertHaisfield/status/2067351404071768136)
  - Haisfield calls it "a long horizon benchmark": models must keep optimising their solutions "over 100+ turns". — [X](https://x.com/RobertHaisfield/status/2067366869292777478)
  - Results (reward out of 36): Claude Fable 5 21.65, 28/36 solved, about 60.15% of the human total. GPT-5.5 19.39, 31/36 solved but less efficient solutions. Gemini 3.1 Pro 11.20, 18/36. GLM 5.2 9.14, 15/36. Grok 4.3 0. — [BenchmarkList](https://benchmarklist.com/benchmarks/opus_magnum_bench/)
  - No model beat a world record. A few matched or came close on easy puzzles. One aggregator gives a different scale (Fable 60.2%, GPT-5.5 53.9%, Gemini 31.1%), so the two sources do not line up exactly. — [search summary of X trending / aggregators](https://x.com/i/trending/2067407135483297999)
  - The site has "Strategies", "Failure modes" and "Reward hacks" pages, but they render client-side and I could not extract them. — [opusmagnumbench.com/strategies](https://opusmagnumbench.com/strategies)
  - A related Hugging Face dataset suggests LoRA experiments on hex/instruction tasks; I did not inspect it. — [HF dataset](https://huggingface.co/datasets/robhaisfield/hex-lora-opus-magnum-instructions-only-results)
- **Leaderboard bot (zlbb)**: it checks overlap and track use, computes cost and instruction count, runs solutions to 6 outputs, and estimates throughput through omsim. The post describes no bot that generates solutions. Syx's project auto-generates GIFs from solution files. — [biggieblog, "Tracking the global Opus Magnum records", 2023-01-06](https://biggieblog.com/tracking-the-global-opus-magnum-records/)

### Inferences
- I found no public automated system, classical or ML, that holds or approaches Opus Magnum records. Our 11-15x-of-record Sum is in the same territory as the best general approach published so far.
- LLM agents at about 60% normalised score with many REPL turns are a public point to compare against. If their solutions can be obtained, they could seed our search or serve as demonstrations, but whether they are published is unknown.
- The Fandalah generator's approach (manufacturing graph, then atom assignment, then instancing a mechanism template) matches our constructive pipeline builder. It adds no cycle-optimisation idea.

### Gaps
- I could not render Opus Magnum Bench's strategies and failure-mode pages, so per-metric ratios (cycles vs record) are unknown.
- I found no Reddit or Discord "optimizer bot" or solution mutator. Reddit was not reachable through search results.
- I did not find a GitHub repo for the 2023+ leaderboard (the om-leaderboard repo mentioned for Artem's 38 below). The fetch of the GitHub page for F43nd1r/zlbb timed out.

## Q2. Superoptimizers and solvers for TIS-100, Shenzhen I/O and Exapunks

### Takeaway
The one automated result I found that is documented to beat a human record is MAKESPEARE (Rosin, AAAI 2019). It is a delayed-acceptance hill-climber over low-level looping programs and set a record on a TIS-100 puzzle. Other projects are hobby enumerators or genetic programming that solve only trivial puzzles. Shenzhen I/O and Exapunks have hand-made solution repositories but I found no program superoptimizers.

### Cited Findings
- **MAKESPEARE** (Christopher D. Rosin, arXiv 1811.10665, 2018-11-26, AAAI 2019):
  - The abstract calls it "a simple delayed-acceptance hillclimbing method that synthesizes low-level looping programs from input/output examples". Delayed acceptance lets the search pass over small gains to reach much better "stepping stone" programs, which generalise and lead to further progress.
  - It "synthesized a record-setting program on one of the puzzles from the TIS-100". It also solved Collatz Numbers, which was unsolved by program synthesis before, and rediscovered comb sort. — [arXiv abs](https://arxiv.org/abs/1811.10665)
  - A search snippet of the PDF says it matched the community best of 7 instructions on Image Test Pattern 1. It also found a 9-instruction single-node solution for Image Test Pattern 2, where the community had none under 11. — [PDF](https://arxiv.org/pdf/1811.10665) (snippet only; I did not verify these numbers in the full text)
- **dvberkel/TIS-100.superoptimizer** (Rust): iterates over programs in order of increasing size to find the shortest program, for a subset of tasks. — [repo](https://github.com/dvberkel/TIS-100.superoptimizer), [docs](https://dvberkel.github.io/TIS-100.superoptimizer/tis_100_superoptimizer/index.html)
- **melograph85/tis100**: emulator plus a genetic-programming `solve` command. The author says it handles "very simple puzzles" and not much more. — [repo](https://github.com/melograph85/tis100)
- Human TIS-100 records (cycles, nodes, instructions) are tracked on the r/tis100 wiki leaderboard and in repos such as brianhuffman/tis-100. — [r/tis100 wiki mirror](https://redlib.hbubli.cc/r/tis100/wiki/index), [brianhuffman/tis-100](https://github.com/brianhuffman/tis-100)
- **Shenzhen I/O**: the only solver found is a heuristic-search bot for the Solitaire minigame (Hegemege/shenzhen-solitaire-bot). Its author notes the search space "is rather huge", so it needed heuristics. **Exapunks**: only hand-written solution repos. — [search results](https://github.com/Andromander/exapunks-solutions), [YouTube solitaire solver](https://www.youtube.com/watch?v=VnkWLH7W8gc)

### Inferences
- MAKESPEARE's key idea maps directly onto our per-arm tape search: hill-climbing that accepts sideways or worse moves for a delay window so the search can reach structural "stepping stones". It has not been applied to OM tapes. It differs from our GA and NRPA in that it is a single-trajectory local search with deferred acceptance, which is cheap per step.
- Enumerating in order of increasing size (superoptimizer style) fits short OM tapes, since records use short tapes per arm. For example, exhaustively enumerate tapes of length ≤ k for one arm while the other arms are fixed, checking each with the fast simulator.

### Gaps
- I found no SAT- or STOKE-based superoptimizer for TIS-100, Shenzhen I/O or Exapunks. The searches turned up none, but some may exist on forums.
- I did not open the MAKESPEARE full text for the exact TIS-100 puzzle, metric or edit operators.

## Q3. SpaceChem, Infinifactory, Factorio and Shapez generators, and other puzzle-game solvers

### Takeaway
Factorio is where exact methods work best. Factorio-SAT generates belt balancers by SAT with iterative deepening on size, near-optimal (within about 1 tile), and beat human records (an inline 6-6 balancer 2 tiles shorter than the best known). A St Andrews constraint-programming model (Patterson et al. 2023) is only a feasibility study. SpaceChem and Infinifactory have essentially no public solvers. Baba Is You has a research competition (Keke AI) with tree-search baselines.

### Cited Findings
- **Factorio-SAT** (R-O-C-K-E-T):
  - Picks a balancer size and encodes validity as SAT clauses (no belt intersections, consistent "colours" along a belt). If the formula is unsatisfiable, it tries a new size.
  - Results are within 1 tile of optimal. Difficulty grows exponentially with the number of splitters.
  - It exports blueprints. — [GitHub](https://github.com/R-O-C-K-E-T/Factorio-SAT)
  - In 2022 the community balancer book replaced 8 balancers with Factorio-SAT-generated ones. A reported inline 6-6 balancer is 14 tiles long, 2 shorter than the previous best. — [r/factorio balancer book thread (mirror)](https://redlib.ssps.io/r/factorio/comments/u7zv6d/balancer_book_update_spring_2022/i5nbajz/?context=3)
  - VeriFactory: SAT/SMT verification of whether a blueprint balances. — [ecosyste.ms](https://awesome.ecosyste.ms/projects/github.com%2Falegnani%2Fverifactory)
- **"Towards Automatic Design of Factorio Blueprints"** (Espasa, Chang, Hoffmann, Patterson; St Andrews; arXiv 2310.01505; ModRef 2023):
  - Constraint models written in Essence Prime and compiled with Savile Row. They combine 2D orthogonal packing/knapsack with routing for assemblers, inserters and belts.
  - Uses a minimal building set and is a feasibility study. Its related work cites deep-RL factory optimisation (Duhan et al.). — [arXiv](https://arxiv.org/html/2310.01505v1)
  - There is also a community project that uses Z3 SMT plus A* pathfinding for Factorio layouts. — [same search results](https://arxiv.org/pdf/2310.01505)
- **Shapez 2**:
  - A community web solver (vystel) searches over shape operations, with settings for "Max States Per Level" and explorer depth limits. — [Shapez 2 Solver](https://vystel.github.io/shapez2-solver/)
  - A miner-layout solver generates platform blueprints within time limits. — [shapez2-tools.com](https://shapez2-tools.com/)
- **SpaceChem**:
  - fmc3's "SpaceChem Board Solver" on Bitbucket is described only as an AI for boards.
  - The other SpaceChem projects are solution archives or tournament tools (SpaceChemTool, SolutionNet, gregorulm/spacechem). — [Bitbucket](https://bitbucket.org/fmc3/spacechem-board-solver), [SpaceChemTool](https://github.com/spacechem-community-developers/SpaceChemTool), [SolutionNet](https://github.com/Deimos/SolutionNet)
- **Infinifactory**: no automated solver found.
- **Baba Is You**:
  - Keke AI Competition (Charity & Togelius, NYU, arXiv 2209.04911, 2022). Entrants submit solver agents. The baselines are tree-search agents. The motivation was that an existing level-validation solver could not solve levels humans solve quickly. — [arXiv](https://arxiv.org/abs/2209.04911)
  - "Baba Is AI" (2024) reports that state-of-the-art models fail when generalisation needs rule manipulation. — [arXiv 2407.13729](https://arxiv.org/abs/2407.13729)

### Inferences
- The Factorio-SAT pattern is: fix a bounding box, encode exact validity as SAT, deepen the size until satisfiable. This is the method that produced record-beating layouts in a construction game. For OM it could apply to a sub-problem. One example: given a target period P and a fixed set of arm bases and glyphs, encode the arm-state timeline over one period (positions, grabs, collisions, glyph firing) as SAT/CP and minimise P or arm count. Collision-free periodic scheduling of a few arms over a few cycles is small enough for SAT.
- No automated work in these games reaches records in throughput-type metrics. Exact methods win only on small, well-specified components (balancers, short programs).

### Gaps
- Factorio "Patterson CP model" scale numbers (largest blueprint solved, run times) were not extracted.
- I found no Shenzhen I/O or Exapunks or SpaceChem superoptimizer with results.

## Q4. How top Opus Magnum players design cycle records

### Takeaway
Record cycle designs are lower-bound driven. Players first derive a theoretical minimum from input rates, glyph latency and the 6-output finish. They then hand-build a pipeline with a fixed period that hits it. Tricks that recur: multigrab across a debond, alternating odd and even halves, two-stage pipelines, sacrificial or "surgery" products, input stealing, buddy duping. No computational search is used; the tools are spreadsheets of atom timings and a scaffolding mod.

### Cited Findings
- **Lower bounds come first.** Theoretical minimum cycles for the campaign were derived by January 2018 and published on Reddit. Four puzzles were left "theoretically improvable". — [biggieblog, "Conquering the Final Cycle", 2025-03-07](https://biggieblog.com/conquering-the-final-cycle/)
- **Bound from latency.** Alcohol Separation's bound of 16 comes from a triple multigrab on the first input, after which the debonder positions are forced. Debond latency matters because a broken molecule leaves an unheld piece, and grabbing takes a cycle. — [Conquering the Final Cycle](https://biggieblog.com/conquering-the-final-cycle/)
- **Bound from input supply (Universal Solvent, 38).**
  - Needs 12 salt outside the centre. 4 salt sources give 4 salt per 2 cycles, so 6 cycles per product. 6 products × 6 = 36 cycles of input, plus 2 for the final salts = 38.
  - The 6th product needs 6 salt, but the last two input sets supply 8, so two atoms must do other jobs via Van Berlo's wheel or animismus. — [biggieblog, "Reaching Long-Awaited Perfection…"](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)
- **Progression of the 38 (about 7 years of hand design).**
  - thomastc 49 (Oct 2017), MattLeCrack 44 (Nov 2017), S6l20 43 (2018-01-04), "Odd One Out" 42 (Jan 2018), Demios_ 41 (2018-02-01).
  - PentaPig 40 with "surgery" (2019-01-07). Grimmy 39, two-stage 4+2 (May 2020).
  - Artem 38, 3+3 two-stage (2024-09-21). Its cost is 3095g vs 1400g for the 39. — [same](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)
- **Named techniques** — [Reaching Long-Awaited Perfection](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/); [Conquering the Final Cycle](https://biggieblog.com/conquering-the-final-cycle/)
  - **Single pipeline at the input-limited rate** (one product every R cycles).
  - **Division of labour** across input sources: some inputs make cores, others make spikes.
  - **Odd One Out**: delay the machinery 4 cycles, over-draw inputs, build a spare output and drop it.
  - **Surgery**: build a defective first product and repair it later with a spare atom.
  - **Two-stage pipelines (4+2, 3+3)**: only the last stage's latency counts toward the finish, so the first stage gets spare latency.
  - **Handoff by bonding**: bond before unbonding to pass partial products, with a piston alternating between bonder and unbonder 2 cycles apart.
  - **Track loop output arm** that advances one extra step to avoid a rotate/drop collision.
  - **Buddy duping**: an atom duplicates onto the salt from the next input.
  - **Buffering** extra lead so tin can be made every 3 cycles instead of 4.
  - **Multigrab**: 2-3 arms grip one molecule so both pieces stay held after a debond. Only translations are allowed while several arms hold the same molecule.
  - **Alternating inputs** go to top and bottom halves, with odd and even inputs processed differently. This averages 2 cycles per output per glyph.
  - **Input stealing**: pulling extra inputs late to supply atoms.
  - **Calcification** to recycle fire into salt.
  - **"Latency carousel"** of cross-pipeline moves.
  - **Designs repeat on a fixed period**, for example 11 cycles for the basic loop and 2 cycles for input timing.
- **Process and tools.** No formal computational search is described.
  - The work is manual design with Discord collaboration and live streams, guided by spectria's spreadsheet of atom timings.
  - A "scaffolding mod" adds starting atoms and catalysts so a steady-state stage can be tested in isolation (used for reb's 16).
  - Alcohol Separation went 17 to 16 on about 2025-03-06 (reb, with Grimmy and others). Surrender Flare reached 16 three days earlier. As a result, the entire campaign is now solved in minimum cycles. — [Conquering the Final Cycle](https://biggieblog.com/conquering-the-final-cycle/)
- **Early baselines (Purified Gold).**
  - "Give every move its own arm" with per-stage glyphs gives 112 cycles if grabs are timed right.
  - Multi-arms (cost 1.5x) replace several basic arms. NoHatCoder's 425g design uses quadruple-duty multi-arms.
  - One purifier shared between two stages saves glyphs without adding cycles. — [Tracking the global records, 2023-01-06](https://biggieblog.com/tracking-the-global-opus-magnum-records/)
- **Other recurring patterns reported in search snippets** (not verified in full text):
  - Spinning wheels, where all earlier Universal Solvent designs had 6 cycles between products so the wheel spins fully round.
  - "Every arm has the exact same programming instructions with no delays" (clockwork) designs.
  - A large carousel arm plus a few helper arms. — [biggieblog search snippets](https://biggieblog.com/recapping-the-2022-opus-magnum-tournament/); [Steam discussions](https://steamcommunity.com/app/558990/discussions/0/2906376154318853576)
- **Tournaments.** The 2022 tournament included a "tarcles" metric, (tracks + arms) × cycles. The winning Lubricating Solvents entry used 2 arms, no track and 52 cycles. — [Recapping the 2022 OM Tournament](https://biggieblog.com/recapping-the-2022-opus-magnum-tournament/); [2023 recap](https://biggieblog.com/?p=869)

### Inferences (ideas we have not tried)
1. **Compute a lower bound before searching.** Derive per-puzzle bounds the way humans do:
   - Input rate. An input can be grabbed at most once per 2 cycles per source? This needs checking against our simulator.
   - Number of atoms needed per product divided by the number of sources.
   - Glyph latency.
   - The finish at 6 outputs, using the pipeline latency of the last stage.

   Then set a target period R and solve for a schedule that meets it. That turns cycle optimisation into "find a period-R steady-state machine plus a start-up/drain", instead of searching tapes freely.
2. **Design for the steady state first.** Search for a periodic steady state where every arm has tape period R (as in clockwork designs). Use a scaffolding-style start (pre-filled atoms) to evaluate the steady state alone, the way humans use the scaffolding mod, and only then solve the start-up transient.
3. **Pipeline templates from human practice**, as action primitives for the macro/pointer policy and the constructive builder:
   - Odd and even halves (parity alternation).
   - Two-stage pipelines.
   - Multigrab across a debond.
   - Handoff by bonding.
   - Track-loop output arm.
   - Spare product or surgery.
   - Input stealing.
4. **Exact SAT/CP for the scheduling core** (Factorio-SAT style). With a fixed layout of bases and glyphs, encode the per-cycle arm state over one period with collision constraints, and iterate R upward until satisfiable.
5. **MAKESPEARE-style delayed-acceptance hill-climbing** on tapes and layouts as a cheap local optimiser after our constructive solutions.
6. **Record-corpus learning.** Mine record solutions (see Q5) for arm counts, tape periods and glyph reuse, and use them for imitation or as priors.

### Gaps
- I found no wiki page listing named cycle patterns. The community wiki and Reddit were not reached.
- I did not confirm whether a GIF archive with per-record metadata exists apart from zlbb (Syx's GIF generator is mentioned).

## Q5. Public datasets of record solutions and analyses of record shapes

### Takeaway
Record solution files exist publicly:
- zlbb.faendir.com, which stores solution files and frontiers.
- F43nd1r/om-archive, an older read-only archive.
- Several personal solution repos.

I found no published statistical analysis of record shapes (arm counts, periods).

### Cited Findings
- **zlbb.faendir.com**: F43nd1r's site (2021) stores solution files and shows Pareto frontiers. It is integrated with the Discord bot. — [Tracking the global records](https://biggieblog.com/tracking-the-global-opus-magnum-records/)
- **Frontier size.** Grimmy extended the 7-axis frontier for Stabilized Water to 786 points (2021-2023). — [Tracking the global records](https://biggieblog.com/tracking-the-global-opus-magnum-records/)
- **Pareto manifold split.** 12345ieee's proposal (early 2023) separates metrics measured at the 6th output (@6) from those at infinity (@INF, throughput). — [Tracking the global records](https://biggieblog.com/tracking-the-global-opus-magnum-records/)
- **Frontier visualiser**: grimy.github.io/pareto. — [Tracking the global records](https://biggieblog.com/tracking-the-global-opus-magnum-records/)
- **F43nd1r/om-archive**: an Opus Magnum solution archive, now archived and read-only. — [GitHub](https://github.com/F43nd1r/om-archive)
- **Personal repos**:
  - talon-ward/Opus-Magnum-Solutions: best known hand-optimised scores. — [GitHub](https://github.com/talon-ward/Opus-Magnum-Solutions)
  - WW92030-STORAGE/OPUS_MAGNUM: includes a "QUAD" folder of solutions with at most 4 instructions per arm. — [GitHub](https://github.com/WW92030-STORAGE/OPUS_MAGNUM)
  - tanvirongh/opus-magnum-solutions (CC0). — [ecosyste.ms](https://awesome.ecosyste.ms/projects/github.com%2Ftanvirongh%2Fopus-magnum-solutions)
- **Artem's 38** was posted on Discord but "not yet submitted to the leaderboard repository". This implies a git-backed leaderboard repository exists. — [Reaching Long-Awaited Perfection](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)

### Inferences
- A corpus of records (zlbb plus om-archive) parsed with our solution reader would give arm counts, tape lengths, periods (cycles per output at steady state, available from the @INF rate) and glyph counts per record. That would directly test the claim that records use several arms with short tapes, and give priors and demonstrations for RL.
- The WW92030 "QUAD" folder (≤ 4 instructions per arm) is a small example set of short-tape solutions.

### Gaps
- I could not confirm zlbb's API endpoints or bulk-download format: the GitHub page fetch timed out and the site is JS-rendered. Checking the zlbb GitHub/API directly is the next step.
- I found no published analysis of record arm counts or periods.
