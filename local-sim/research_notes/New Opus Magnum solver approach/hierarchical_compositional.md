# Hierarchical, compositional and rewrite-based approaches for an Opus Magnum assembly-line solver

Research date: 2026-11-08. Scope: approaches that design the machine top-down as a balanced assembly line. The plan is to decompose the product into sub-assembly tasks, give stations (arms) a balanced share of the period, build each station from a library of small proven patterns, and check the result in the simulator. Opus Magnum community technique notes that were already gathered in `research_notes/Opus Magnum optimization strategy/cycle_techniques.md` are reused only where they bear on decomposition and balancing.

Project facts used for judging fit (from the assignment, not re-sourced): Sum = cost + cycles + area, cycles ≈ latency + 5 × period. Records use several arms with period 4-10. Our solvers use one or two arms with long tapes and land at 11-15x the record Sum. Available: an exact Rust simulator, 24 cores, 2 GPUs, and about 20,000 record solution files for 224 puzzles.

---

## Q1. Assembly line balancing (SALBP-1/2, cycle-time minimisation): methods, and how they map to arms and glyph stations

### Takeaway
SALBP-2 ("given m stations, minimise the cycle time"), and especially its robotic variant RALBP-2 (task time depends on the robot type at the station), is a close formal match for "given k arms, minimise the shared period". Exact branch-bound-and-remember (BBR) solves the standard benchmarks in under a second. The two closest models of what one Opus Magnum period really is are the cyclic robotic-cell scheduling literature and compiler modulo scheduling. Modulo scheduling gives a ready-made lower bound (MII) and an "iterate the period upward from MII" search that fits our setting directly.

### Cited Findings
**SALBP core literature**
- Scholl & Becker, "State-of-the-art exact and heuristic solution procedures for simple assembly line balancing", *EJOR* 168(3):666-693, 2006 (DOI 10.1016/j.ejor.2004.07.022). It is the standard SALBP survey: SALBP "has attracted attention of researchers and practitioners of operations research for almost half a century". — [MaRDI record](https://portal.mardi4nfdi.de/wiki/Publication:2569059); [EconPapers](https://econpapers.repec.org/RePEc:eee:ejores:v:168:y:2006:i:3:p:666-693)
- SALOME (Scholl & Klein) is a well-known exact bidirectional branch-and-bound procedure for SALBP. A 2008 Jena working paper extends it to ABSALOM, for lines with assignment restrictions. — [db-thueringen working paper 2008](https://db-thueringen.de/servlets/MCRFileNodeServlet/dbt_derivate_00020979/2008-2.pdf)
- Exact SALBP-1 methods "are usually branch and bound algorithms that differ in their dominance rules, lower bounds, and organization of the search tree". The state of the art is BBR (Sewell & Jacobson 2012; Morrison, Sewell & Jacobson 2014), improved further by Li et al. (2020). — [Álvarez-Miranda, Pereira, Vilà (arXiv 1708.04127)](https://arxiv.org/pdf/1708.04127v2)
- Morrison, Sewell & Jacobson, *EJOR* 236(2):403-409, 2014: BBR with cyclic best-first search solved 86% of the previously unsolved problems of a new, harder SALBP dataset (Otto et al.) to proven optimality. — [EconPapers](https://econpapers.repec.org/RePEc:eee:ejores:v:236:y:2014:i:2:p:403-409)
- The best known B&B solves all classic benchmark instances in under 1 second each, though it stays exponential in the worst case. — [IPU RAS paper](https://www.ipu.ru/sites/default/files/publications/18336/4484-18336.pdf)
- A 2020 re-implementation study (Li, Küçükkoç, Tang) compared SALOME, bounded dynamic programming and BBR. It concluded that BBR "shows clear superiority" and "might be regarded as the state-of-the-art exact methodology". — [search summary of the Balikesir record](https://acikerisim.balikesir.edu.tr/items/213d27cc-74f3-4a98-89bc-53a39ae442c1/full)
- An open BBR-for-SALBP-1 implementation (David Morrison), which reads ALB-format input, is listed at assembly-line-balancing.de. — [assembly-line-balancing.de](https://assembly-line-balancing.de/salbp/bbr-branch-bound-remember-for-salbp-1/)

**Robotic assembly line balancing (closest SALBP variant)**
- RALBP assigns a set of tasks *and a robot type* to each station under precedence constraints. Station time C_s is the sum of the task times p_tr given robot r. The cycle time is C = max_s C_s. RALBP-1 minimises the number of stations for a fixed cycle time. RALBP-2 minimises the cycle time for a fixed number of stations. — [Borba, Ritt & Miralles, EJOR 2018 (author copy)](https://riunet.upv.es/bitstream/10251/120233/9/borba2018_Autor.pdf)
- Borba et al. (2018) propose a lower bound, exact methods (BBR) and an iterative beam search for RALBP-2, and improve on results in the literature. — [Borba et al. 2018](https://riunet.upv.es/bitstream/10251/120233/9/borba2018_Autor.pdf)
- Extensions with sequence-dependent setup times also make operation order *within* a station matter. One approach models this as a min-max path. — [HAL hal-03178123](https://hal.archives-ouvertes.fr/hal-03178123)

**Cyclic robotic-cell scheduling (the period of one handling robot moving parts between machines)**
- Crama, Kats, van de Klundert & Levner, "Cyclic scheduling in robotic flowshops", *Annals of OR* 96, 2000. It surveys bufferless cyclic robotic flowshops. The models "explicitly incorporate the interaction between materials handling and classical job processing decisions", which determines cell efficiency. — [ORBi survey PDF](https://orbi.uliege.be/bitstream/2268/202444/1/SurvLevner.pdf); [IDEAS](https://ideas.repec.org/a/spr/annopr/v96y2000i1p97-12410.1023-a1018995317468.html)
- Dawande, Geismar & Sethi, "Dominance of cyclic solutions and challenges in the scheduling of robotic cells", *SIAM Review* 2005. It covers bufferless cells producing identical parts, with long-run throughput as the objective. — [typeset PDF](https://typeset.io/pdf/dominance-of-cyclic-solutions-and-challenges-in-the-1yc1v4kpjt.pdf)
- Dawande, Geismar, Sethi & Sriskandarajah, *Throughput Optimization in Robotic Cells* (Springer 2007). Its chapters cover cyclic production, dual-gripper robots, parallel machines and multiple-robot cells. — [MPDL ebook record](https://ebooks.mpdl.mpg.de/ebooks/Record/EB000355839)
- A 2018 review of dual-gripper cells: the goal is "a cyclic sequence of robot moves that minimises the long-run average time to produce a part". — [IDEAS, IJPR 56(1-2) 2018](https://ideas.repec.org/a/taf/tprsxx/v56y2018i1-2p817-847.html)

**Modulo scheduling (compiler software pipelining): one shared period, overlapping iterations**
- MII = max(ResMII, RecMII). ResMII = max over resources r of ⌈uses(r)/count(r)⌉. RecMII = max over dependence cycles of delay(c)/distance(c). The bound "is not necessarily achievable". — [Cornell ECE6775 lecture 13](https://www.csl.cornell.edu/courses/ece6775/pdf/lecture13.pdf); [UMich EECS583 L13](https://web.eecs.umich.edu/~mahlke/courses/583w24/lectures/583L13.pdf)
- Rau's Iterative Modulo Scheduling (MICRO-27, 1994) starts at II = MII and increments II whenever scheduling fails. — [UMich EECS583 L13](https://web.eecs.umich.edu/~mahlke/courses/583f25/lectures/583L13.pdf); [Princeton COS320 cyclic scheduling](https://www.cs.princeton.edu/courses/archive/spring15/cos320/lectures/12-CyclicScheduling.pdf)

**Opus Magnum community statements of the same balancing logic**
- "The component with the most instructions sets the period"; speeding up any other arm does nothing. — [Steam guide "Golf"](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049) (via our earlier notes)
- If a product needs 3 reagents from one source, the interval is 6, so split any part slower than 6 into parallel parts: "every station's job fits within the interval". — [Steam guide 1246619642](https://steamcommunity.com/sharedfiles/filedetails/?id=1246619642)
- Rate-optimal play requires a grab every 2 cycles, which "implies at least 2 arms grabbing each input". Choose the period from the ratio of input value to output value. Refined Gold's ideal period is 10; Tax Fraud (input 6, output 10) has an ideal period of 10 but was built at period 5 and period 4. — [biggieblog, "Combining Rate and Instructions…", 12 Apr 2026](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/)
- Work sharing as balancing: in Refined Gold, three arms did five quicksilver transfers (two arms acted twice, one once) for 23 instructions. Tax Fraud at period 5 cut 14 arms to 11, and "each arm had at least three instructions" (grab-action-drop). — [biggieblog, 12 Apr 2026](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/)
- Mixed-rate parallelism: two machines reach the same 3/16 throughput as 1/8 + 1/16. — [biggieblog, 2022 tournament recap](https://biggieblog.com/recapping-the-2022-opus-magnum-tournament/)

### Inferences
- **How the problem maps.** Task = one atomic handling operation from the AND/OR plan (Q2): "take input X", "carry partial molecule from glyph A to glyph B", "rotate on bonder", "drop on output". Station = one arm, plus its track and the glyph cells it reaches. Cycle time = the shared period P. Task time = the number of instructions the operation costs on that arm type. This depends on arm type (arm1, arm2, arm3, arm6, piston, track), which is exactly the RALBP "robot type" dimension. RALBP-2 with a fixed number of arms k, swept over k, is the natural formulation.
- **What plain SALBP misses**, and why the robotic-cell and modulo-scheduling models fit better:
  1. Stations are not on a straight conveyor. Hand-offs need a shared cell at a given time mod P, and two stations can share one glyph.
  2. There are hard per-resource rate limits: one grab per input every 2 cycles, and glyph occupancy. These are exactly ResMII terms.
  3. The objective is Sum. Each extra arm adds cost and area, so the true objective is cost-oriented, close to SALBP-E (stations × cycle time), not pure SALBP-2.
- **A direct period lower bound for the solver** (ResMII analogue): P ≥ max(
  - 2 × (input molecules from source i per product), for each input i;
  - glyph uses per product × occupancy cycles / copies of that glyph;
  - ⌈total handling instructions / k arms⌉;
  - output-drop constraints). RecMII ≈ 0 for feed-forward lines, unless waste recirculates.
- **Algorithm.** Run Rau-style iterative search: try P = MII, then P+1, and so on. At each P, solve a RALBP-2 or CP-SAT assignment of tasks to arms, check it with the simulator, and increment P if no feasible instance exists. The BBR or beam search from Borba 2018 is cheap (under a second per instance in SALBP), so thousands of (k, P) candidates per puzzle are affordable on 24 cores.
- **Space-time modulo reservation table.** Each hex cell and each glyph is a resource that is busy at certain time slots mod P. Arm sweeps and molecule paths reserve (cell, t mod P) pairs. This turns collision avoidance into a modulo-scheduling resource conflict, which CP-SAT and ILP handle well.
- **The community "track loop that moves once per 5 loops" trick** (a period-4 machine that is really period 20) is the multi-unit cycle concept from robotic cells (k-unit cycles). It is an advanced extension, not a first target.

### Gaps
- I did not get full texts of Scholl & Becker 2006 or the Dawande 2007 book. In particular I could not verify the k-unit cycle results (Geismar 2005, "Approximation algorithms for k-unit cyclic solutions", found only as a bibliography entry).
- I found no paper that applies ALB or modulo scheduling to Zachtronics-style games. The mapping above is my own.
- Cost-oriented ALB (minimising station cost plus cycle time together) exists in the literature as I recall, but I did not retrieve a source.

---

## Q2. Assembly sequence planning from product structure (AND/OR graphs, disassembly), plus HTN and abstract-then-refine planning, for decomposing a molecule build

### Takeaway
The Homem de Mello & Sanderson AND/OR graph (1986/1990) compactly lists every way to build a product from sub-assemblies and can be searched with AO*. For a molecule it is the natural task decomposition: nodes are connected sub-molecules, AND-arcs are "bond these two sub-molecules" (or "glyph-transform this atom") operations. Assembly-by-disassembly, which plans the reverse and checks feasibility by simulation, is the modern way to make that tractable. Angelic hierarchical planning adds provable cost bounds on abstract plans, which can prune bad decompositions before concretization.

### Cited Findings
- Homem de Mello & Sanderson, "AND/OR Graph Representation of Assembly Plans" (AAAI 1986; CMU-RI-TR-86-08). It is a compact AND/OR encoding of all assembly plans for a product, demonstrated on a four-part assembly. It is used for offline best-plan selection and online opportunistic scheduling, and "a generic search algorithm, such as AO*, may be used". — [CMU RI](https://www.ri.cmu.edu/?p=15273); [mlanthology AAAI 1986](https://mlanthology.org/aaai/1986/demello1986aaai-graph)
- Journal version: *IEEE Trans. Robotics & Automation* 6(2):188-199, 1990. The AND/OR graph is equivalent to a state-transition graph "but requires fewer nodes". Applications: plan selection, scheduling, error recovery. A 1989 ICRA paper gives a correct and complete sequence-generation algorithm. A 1991 T-RA paper compares AND/OR graphs with directed graphs and precedence relations. — [search summary of IEEE records (manuscript.isc.ac)](https://manuscript.isc.ac/Inventory/49/1504662.htm); [Sanderson, Peshkin & Homem de Mello 1988 PDF](https://peshkin.mech.northwestern.edu/publications/1988_Sanderson_TaskPlanningSpaceApplications.pdf)
- Sanderson, Peshkin & Homem de Mello (1988): the AND/OR graph "encompasses all possible partial orderings of assembly operations". — [Northwestern PDF](https://peshkin.mech.northwestern.edu/publications/1988_Sanderson_TaskPlanningSpaceApplications.pdf)
- Tian et al., "Assemble Them All: Physics-Based Planning for Generalizable Assembly by Disassembly", *ACM TOG* 41(6) art. 278, SIGGRAPH Asia 2022. It plans disassembly with a physics simulator over a *discrete* set of actions, then reverses the result. Its dataset is two orders of magnitude larger than earlier benchmarks; it solves 80-part assemblies in minutes and reports state-of-the-art success. Code: github.com/yunshengtian/Assemble-Them-All. — [arXiv 2211.03977](https://arxiv.org/pdf/2211.03977); [project page](https://assembly.csail.mit.edu)
- Marthi, Russell & Wolfe, "Angelic semantics for high-level actions" (ICAPS 2007). A high-level action is described by the set of states reachable by *some* refinement, which the planner itself will choose ("angelic"). This allows proving that a high-level plan reaches the goal without refining it down to primitives. — [ICAPS07 PDF](https://aima.eecs.berkeley.edu/~russell/papers/icaps07-hla.pdf)
- Angelic Hierarchical A* (ICAPS 2008) gives provably optimal hierarchical plans. The cost-extended semantics bounds the costs of high-level plans, "enabling the identification of provably high-quality (or even optimal) high-level solutions". Wolfe's thesis adds DASH-A*. — [ICAPS08 PDF](https://aima.eecs.berkeley.edu/~russell/papers/icaps08-hla.pdf); [Revised TR 2009](https://www2.eecs.berkeley.edu/Pubs/TechRpts/2009/EECS-2009-122.html); [Wolfe thesis, EECS-2011-138](https://www2.eecs.berkeley.edu/Pubs/TechRpts/2011/EECS-2011-138.pdf)
- **Existing Opus Magnum compositional solver: gtw123/OpusSolver.**
  - Every solution follows a fixed three-phase decomposition: disassemble reagents into single atoms, convert atoms with glyphs, assemble products one atom at a time. "All solutions can be constructed from a small set of discrete parts."
  - Pipeline: (1) a *recipe* via an integer linear system in `lp_solve`, with one equation per element, scaling the product count 1-6x and relaxing to inequalities (waste) if infeasible; (2) a *plan* that fixes element orders; (3) an abstract *element-generator pipeline* (reagents → glyphs → products); (4) a dry run that produces Consume/Generate/PassThrough commands; (5) concrete *atom generators* per stage; (6) program fragments; (7) merge and prune.
  - The low-cost solver uses one central arm on a track with glyphs in a circle around it, and an A* arm path-finder over (track cell, rotation, molecule pose, holding).
  - The standard solver lays generators out linearly, "output arm of each generator feeds directly into the next one". It "doesn't produce very optimal solutions".
  - `--optimize` enumerates parameter combinations and validates each with omsim. The low-cost solver solves about 75% of the 1000 24-hour-challenge puzzles, about 95% with `--optimize`.
  - It cannot do production puzzles or puzzles whose molecules can't be reduced to single atoms. It is a .NET 8 command-line tool using omsim's libverify.
  - — [gtw123/OpusSolver README](https://github.com/gtw123/OpusSolver) (read 2026-11-08; commit dates not retrieved)

### Inferences
- **The molecule AND/OR graph.**
  - Nodes: connected sub-molecules of the product, plus input molecules and their fragments.
  - AND-arcs: bond two fragments on a bonder; glyph-transform an atom (calcification, projection, purification, duplication, animismus); unbond or split an input.
  - OR-choices: which bond to form last; whether to keep a reagent fragment intact ("brick" / "biggiebricking") or split it to atoms.
  - The number of connected subgraphs of a product with 4-12 atoms is small enough to enumerate. AO* (or simply DP over subgraphs) with a cost lower bound picks plans that minimise *operations on the bottleneck*, not total operations. That is the key difference from a sequential planner.
- **What the AND/OR graph gives the line.** The selected AND-tree is the precedence graph for Q1's line balancing. Its depth is the latency lower bound, and its per-resource operation counts give the ResMII terms.
- **Where OpusSolver stands.** It is proof that a compositional, generator-based architecture solves almost everything. It is also a direct example of why a *fixed* decomposition (always down to single atoms, one atom at a time) gives poor Sum, much as our "constructive pipeline builder" did. The new element is choosing the decomposition (AND/OR plan with bricks), the station split (ALB) and station patterns (mined, Q3) *optimally per puzzle*, rather than hard-coding them. OpusSolver's recipe ILP is directly reusable for the multi-copy and waste reasoning (scale 1-6x, relax to waste).
- **Assembly-by-disassembly** suggests generating sub-assembly options by *cutting record products and the record machines' intermediate molecules*, checked in our simulator, instead of reasoning about bonding geometry analytically.
- **Angelic bounds for pruning.** For each abstract station ("arm type T on glyph G does operation set S"), store a cost/instruction lower bound and an optimistic upper bound, learned from the library or from enumerating small machines. With these, whole decompositions can be discarded before any concrete layout search. This is the hierarchical-A* answer to "abstract-then-concretize". The ML side can learn these bounds as a value network over abstract plans, which fits the "both sides" project rule.

### Gaps
- I found no published AND/OR-graph treatment of *chemical* or bond-graph assembly where parts are interchangeable atoms. Symmetry handling (identical atoms, rotations) is unexplored in the sources I found.
- I could not retrieve OpusSolver's commit history or measured Sum or cycles on the main campaign. Its README gives no score quality figures beyond "not very optimal".

---

## Q3. Pattern/library mining from existing solutions (case-based reasoning, DreamCoder-style library learning, HTN method learning)

### Takeaway
Library learning works best when there is a large corpus of solved programs. Stitch (POPL 2023) compresses corpora of hundreds of programs 2.5-11.6x in seconds and is written in Rust. DreamCoder shows that a learned library plus a learned search policy goes from at most 60% to nearly 100% of held-out tasks in structure-building domains (LOGO, towers). Our 20,000 record solutions are a far bigger corpus than either used. The main design decision is the representation: mine *station-level* motifs (arm type + relative glyph/track geometry + tape fragment, normalised by rotation and translation), not raw instruction n-grams. Case-based planning warns that conservative adaptation can be harder than planning from scratch. Retrieved cases should therefore seed a solver, not be patched by hand.

### Cited Findings
**DreamCoder** (Ellis et al., PLDI 2021, pp. 835-850, DOI 10.1145/3453483.3454080)
- It learns a library of reusable components together with a neural search ("recognition") policy, in a wake-sleep loop. The library is built by refactoring found programs with a data structure that is a hybrid "of an E-graph and a version space", using n-step inverse beta-reduction and a beam per version space. — [PLDI'21 page](https://pldi21.sigplan.org/details/pldi-2021-papers/55/DreamCoder-Bootstrapping-Inductive-Program-Synthesis-with-Wake-Sleep-Library-Learnin); [author PDF](https://people.csail.mit.edu/asolar/papers/EllisWNSMHCST21.pdf)
- In LOGO graphics and tower building, "neither ablation ever solves more than 60% of held-out tasks while DreamCoder learns to solve nearly 100% of them". Mean solve time is 54.1 s (median 15.0 s). Training to convergence "typically takes around a day using moderate compute resources (20-100 CPUs)". — [author PDF, §5](https://people.csail.mit.edu/asolar/papers/EllisWNSMHCST21.pdf)
- In symbolic regression / physics laws, DreamCoder solves up to 86.6% of tasks (best of 3, mean 81.1%). Starting from 1959-Lisp primitives, it rediscovers map/fold/zip in about 5 days on 64 CPUs. — [author PDF](https://people.csail.mit.edu/asolar/papers/EllisWNSMHCST21.pdf)

**Stitch** (Bowers et al., "Top-Down Synthesis for Library Learning", POPL 2023, PACMPL 7, art. 41)
- Corpus-guided top-down search for the abstraction that best compresses a program corpus. It prunes partial abstractions with upper bounds on achievable compression. Each abstraction is applied (rewriting the corpus) before the next one is learned, so abstractions build on each other. It is written in Rust, with Python bindings. — [arXiv 2211.16605](https://ar5iv.labs.arxiv.org/html/2211.16605)
- It is 3-4 orders of magnitude faster than DreamCoder's library learning and uses 2 orders of magnitude less memory, with equal or better compression. On large corpora (8 domains × 250 programs, 76-189 symbols each) it reaches 2.55x-11.57x held-out compression in 0.24-77 s. DreamCoder could not run on these even with 256 GB RAM. — [arXiv 2211.16605](https://ar5iv.labs.arxiv.org/html/2211.16605)
- Caveat: Stitch measures held-out *compression*, not held-out task solving. It cannot learn higher-order abstractions without its version-space extension. — [arXiv 2211.16605](https://ar5iv.labs.arxiv.org/html/2211.16605)

**HTN method learning from traces**
- HTN-MAKER (Hogg, Muñoz-Avila, Kuter; AAAI 2008; journal version in *Computational Intelligence* 2016) learns HTN task-reduction methods from STRIPS plans plus semantically annotated tasks. It is sound and complete and was tested on logistics. ND-HTN-Maker (IJCAI 2009) extends it to nondeterminism. A 2024 follow-up (CurricuLaMA) notes that HTN-MAKER still needs manual task annotation. — [mlanthology AAAI 2008](https://mlanthology.org/aaai/2008/hogg2008aaai-htn/); [ICAPS 2007 workshop PDF](https://icaps07-satellite.icaps-conference.org/workshop1/paper3.pdf); [IJCAI 2009](https://ijcai.org/proceedings/2009/285); [arXiv 2404.06325](https://arxiv.org/pdf/2404.06325v1.pdf)

**Case-based planning**
- Veloso & Carbonell, "Derivational analogy in PRODIGY", *Machine Learning* 10(3):249-278, 1993. It stores and replays the planner's *derivation trace* rather than the finished plan. Transformational analogy instead adapts the finished plan. Derivational replay is more flexible but needs the trace. — [Muñoz-Avila & Cox review (IEEE Intell. Syst. 2008)](https://www.cs.auckland.ac.nz/~ian/CBR/ReviewAdapt.pdf); [Spalazzi survey, AI Review 2001 (DOI)](https://doi.org/10.1023%2FA%3A1011081305027)
- Nebel & Koehler (1995): under a conservative strategy (reuse as much of the case as possible), plan adaptation can be harder than planning from first principles. — [arXiv cs/0407034 (On the complexity of case-based planning)](https://arxiv.org/pdf/cs/0407034)

**Opus Magnum motifs named by players** (these are what a miner should rediscover)
- Multi-arm replacement rules: rotate 3 then reset → arm2; rotate 2 then reset → arm3; rotate 1 then reset → arm6 with a single release. — [Steam guide "Golf"](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049)
- Two arms alternating on one input; "double pipeline". — [biggieblog 12 Apr 2026](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/); [biggieblog "Surrendering optimally"](https://biggieblog.com/surrendering-optimally/)
- Track loops and "track river" (arms leave and do not come back). — [biggieblog Litharge](https://biggieblog.com/separating-litharge-at-top-speed/); [biggieblog Refined Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/)
- "Wands" (arms that grab but never drop) give three useful actions per period-4 loop instead of two. — [biggieblog 12 Apr 2026](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/)
- Bricks: keep atoms bonded so they move together. — [biggieblog "Playing by different rules"](https://biggieblog.com/playing-opus-magnum-by-different-rules/)
- Counting sticks; deliberately making waste to hold the rate. — [biggieblog 12 Apr 2026](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/); [biggieblog Litharge](https://biggieblog.com/separating-litharge-at-top-speed/)

### Inferences
- **What to mine and how.**
  1. Parse every record into stations. A station is an arm plus its track plus every glyph or output cell its grippers touch. Split at hand-off cells, where one arm drops and another grabs.
  2. Canonicalise each station: translate it to the origin, pick the rotation that is smallest in lexicographic order, rotate its tape cyclically to a fixed phase, and turn the atoms it carries into abstract slots.
  3. Run Stitch (Rust, fast) on station tapes written in a small DSL. Example: `seq(grab, rot+, rot+, drop, rot-, rot-)` with holes for element and glyph.
  4. Run frequent-subgraph mining on layout geometry.

  The output is a library of perhaps a few hundred parametrised "station patterns", each with (task signature → instructions per period, footprint, cost). That is exactly the task-time table that RALBP needs (Q1).
- **Why this differs from what was tried.** It uses the records for *structure* (what stations exist and how they are balanced), not for imitation of whole solutions or as a GA seed. Held-out puzzles stay excluded.
- **Case-based retrieval at puzzle level.** Embed the product and reagent graphs, find the k nearest record puzzles, and pull their station decompositions as *derivational* seeds ("this record used 3 arms: input-splitter, bonder-rotator, output-dropper") for the AND/OR plus ALB search. Do not patch layouts directly; Nebel & Koehler show conservative adaptation can be harder than solving from scratch.
- **ML side (project rule: features on both sides).**
  - A DreamCoder-style recognition model predicts which library patterns and which station count k to try for a new puzzle, so it acts as a policy over the hierarchical search.
  - The library grows from the solver's own verified outputs (wake-sleep). Our existing AlphaZero and pointer-head infrastructure could output pattern IDs instead of primitive instructions, which is a far shorter action sequence.
- **Expected yield.** Unknown. DreamCoder's 60% → ~100% held-out jump came from structure-building domains, which are the closest analogue to machine layouts. That is the most encouraging data point found.

### Gaps
- I found no published work mining Opus Magnum (or SpaceChem/TIS-100) solution corpora for motifs. A cheap first experiment would answer this: count how often canonical stations repeat across the 20k records.
- Stitch's own evaluation does not show held-out *solving* gains, only compression.
- The size and growth rate of a useful station library is unknown.

---

## Q4. Sketch-based synthesis and CEGIS: filling holes in a template with a solver

### Takeaway
Sketching is the right tool for *instantiating one station pattern*: fixed structure (arm type, glyph set, period P), with holes for positions, rotations, tape phase and track shape. CEGIS's propose-then-verify loop maps onto "solver proposes, Rust simulator checks, collision or timing failure becomes a constraint". The known weakness, bounded unrolling, does not matter here because one period is a short bounded horizon.

### Cited Findings
- Sketching "aims to bridge the gap between a programmer's high-level insights about a problem and the computer's ability to manage low-level details". A sketch contains "(a) a harness procedure, (b) holes marked by generators, and (c) assertions". — [Solar-Lezama, "Program Sketching", STTT 2013 (MIT DSpace)](https://dspace.mit.edu/bitstream/1721.1/106200/1/10009_2012_Article_249.pdf)
- CEGIS "combines a SAT-based inductive synthesizer with an automated validation procedure, a bounded model-checker, that checks whether the candidate implementation … is indeed correct and to produce new counterexamples". — [Solar-Lezama PhD thesis, UC Berkeley EECS-2008-177](https://www2.eecs.berkeley.edu/Pubs/TechRpts/2008/EECS-2008-177.pdf)
- Failing candidates add a counterexample input to the example set, and synthesis continues. — [TerpreT, arXiv 1608.04428](https://arxiv.org/pdf/1608.04428)
- PSKETCH generalises CEGIS to concurrent programs. — [Solar-Lezama, Jones, Bodík, PLDI 2008](https://people.csail.mit.edu/asolar/papers/Solar-LezamaJB08.pdf)
- Limits: loops are unrolled to a fixed bound, and in some cases a single counterexample is not enough. — [MIT synthesis course 2020, lecture 13](https://people.csail.mit.edu/asolar/SynthesisCourse2020/Lecture13.htm)

### Inferences
- **The station sketch.** Given a station pattern from the library and the line plan (period P, incoming molecule pose and time slot mod P, outgoing pose and slot), the holes are:
  - arm base hex and arm type/length;
  - initial rotation;
  - track cells, if any;
  - glyph placement within the station;
  - tape phase offset;
  - optional extra instructions in idle slots.

  Assertions: the molecule is delivered at the hand-off cell with the required orientation at t ≡ slot (mod P); no cell is double-booked in the modulo reservation table; the station's period is ≤ P. Encode this in CP-SAT or SMT rather than in the Sketch language itself.
- **The concurrency analogue.** Multiple arms acting in the same cycle is the PSKETCH situation, where interleavings matter.
- **CEGIS with our simulator as the verifier.** The solver proposes a full layout plus tapes. The Rust simulator runs steady state for a few periods. Any collision, missed grab or wrong product becomes a learned constraint: forbid this (cell, slot) pair, or forbid this arm-base/glyph adjacency. Because the simulator is exact and fast, the loop should converge in a few iterations per station.
- **Composition.** Synthesize stations independently against interface contracts (hand-off cell, pose, slot), then check the whole machine in the simulator. When cross-station collisions appear, add them as global constraints. This is factored or compositional synthesis: assume-guarantee contracts at hand-off points.
- **ML side.** A model can predict hole values (a "neural sketch completion" prior) to order the solver's search. This is the same "both sides" pattern as above.

### Gaps
- I did not find Sketch or CEGIS applied to spatial or robot-cell layout synthesis specifically. I also have no benchmark of CP-SAT versus SMT for this kind of modulo-reservation layout problem.

---

## Q5. Equality saturation (e-graphs / egg) for rewriting a working machine into a cheaper equivalent, with simulator checks

### Takeaway
Equality saturation applies all rewrites at once without phase ordering, then extracts the cheapest equivalent under a cost model. egg is a mature Rust library. Tensat shows that the approach is practical even for non-local graph rewrites, giving up to 16% better results than prior sequential rewriting with up to 300x less optimization time. For Opus Magnum the rewrites are only *conditionally* sound: the community patterns hold only if no collision occurs. Equality saturation fits best as a generator of candidate machine-level transformations, followed by simulator validation of the extracted best few. Its best use is on the *abstract line plan*, where equivalences are exact, rather than on concrete tapes.

### Cited Findings
- Willsey et al., "egg: Fast and Extensible Equality Saturation", POPL 2021 (arXiv 2004.03082). Rewrites are applied until a fixed point or timeout, so the e-graph represents all equivalent forms. "A final extraction procedure … selects the optimal program according to a user-provided cost function." egg is parameterised over user languages, rewrites and costs. — [arXiv 2004.03082](https://arxiv.org/pdf/2004.03082); [ar5iv](https://ar5iv.labs.arxiv.org/html/2004.03082)
- Extraction can use simple greedy per-e-class cost, or ILP or genetic algorithms for non-additive costs. — [Ruler / rewrite-rule inference, arXiv 2108.10436](https://arxiv.org/pdf/2108.10436)
- Tensat (Yang, Phothilimthana, Wang, Willsey, Roy, Pienaar; MLSys 2021) re-implements TASO with egg. It extends exploration to complex, non-local rewrites, with multi-output subgraphs and cycle filtering. It produces graphs up to 16% faster than the prior state of the art and up to 68.9% faster than unoptimized, while cutting optimization time by up to 300x. — [arXiv 2101.01332](https://www.arxiv.org/pdf/2101.01332); [Google Research page](https://research.google/pubs/equality-saturation-for-tensor-graph-superoptimization/)
- DreamCoder's library refactoring itself uses an e-graph / version-space hybrid, showing that e-graphs also serve library learning. — [DreamCoder author PDF](https://people.csail.mit.edu/asolar/papers/EllisWNSMHCST21.pdf)

### Inferences
- **Two levels of rewrites.**
  1. **Abstract-plan level, where rewrites are exact equivalences.** Examples: reassociate the bond order of the AND/OR tree; merge two stations with a combined load ≤ P into one; split a station over P into two parallel copies (the 1/8 + 1/16 trick); swap "unbond to atoms then rebond" for "keep the brick". The extraction cost is the estimated Sum = Σ station cost + area estimate + latency + 5P, with P = max station load. Because P is a max, the cost is non-additive, so ILP extraction is needed (or a greedy pass with a separately enumerated P).
  2. **Concrete-machine level, conditional rewrites.** Examples: arm1 rotate-3-reset → arm2; "arm with reset" → hex arm with single release; a track segment replaced by a pivot. Here the e-graph proposes and the simulator disposes. Extract the top-N candidates and validate each. Store failed rewrites as negative side-conditions, a CEGIS-like refinement of the rewrite rules.
- **Fit with the project.** The project already tried STOKE-like stochastic tightening (local MCMC on a concrete solution). Equality saturation differs: it searches *structural* alternatives across the whole design at once, and it is mostly useful once we have an abstract plan representation. As a stand-alone method on our current long-tape single-arm outputs it is unlikely to reach record shapes: the records differ in architecture, not by local rewrites.
- **Mining the rewrites.** Rewrites can be learned from the record corpus by comparing record pairs on the same puzzle, such as the Pareto-front neighbours in the ~20k files, in the spirit of Ruler-style rule inference.

### Gaps
- I found no egg application where rewrites are validated by an external simulator inside the loop. I also found no application to cyclic or spatial schedules.
- Whether the e-graph stays small for a realistic number of station-merge and split rewrites is unknown.

---

## Q6. Zachtronics community writing on systematic design (SpaceChem, Opus Magnum theory, tournament write-ups)

### Takeaway
The best systematic writing is on biggieblog (2022-2026 tournament recaps and rate/throughput posts) and in Steam guides. They describe a rate-first top-down workflow:
1. find the ideal period from the input/output rate limits;
2. give every station at most that many instructions;
3. use two arms per input;
4. use multi-arms, track loops and wands to remove resets;
5. keep bricks bonded;
6. accept waste to hold the rate.

This *is* the line-balancing workflow, done by hand. I found no automated solver for SpaceChem. The only full Opus Magnum autosolver found (gtw123/OpusSolver) is compositional but uses a fixed, unbalanced decomposition.

### Cited Findings
- Throughput or "rate" is the metric of producing outputs as fast as possible, forever. The game does not check rate itself. — [biggieblog "Playing Opus Magnum by different rules"](https://biggieblog.com/playing-opus-magnum-by-different-rules/)
- From the 12 Apr 2026 post on combining rate and instructions:
  - Choose the period from the value ratio and the required cycle count (Critellium: a steady state of 272 cycles, a multiple of 4, so period 4).
  - "A few instructions should do unbounded work": bonders and calcification cost no instructions.
  - Synchronise stations with "a single extra steal" (2 instructions) to stall upstream.
  - Counting sticks for portioning.
  - Several entrants' designs differ in arm count and instructions at the same period: Tax Fraud at period 5 used 36 instructions; at period 4, designs used 43 or 50; at period 10, one used 47.
  — [biggieblog, 12 Apr 2026](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/)
- "Getting inputs onto the board at the fastest possible rate is the easy part of minimizing cycles. Making the outputs from these inputs is the hard part." There is also a community latency notation, "L=3 … +0". — [biggieblog "Surrendering optimally"](https://biggieblog.com/surrendering-optimally/)
- The bottleneck arm (most instructions) sets the period. Reset-to-multi-arm conversion rules (see Q3). — [Steam guide 1176971049](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049)
- Splitting stations so every job fits the interval set by the input count. — [Steam guide 1246619642](https://steamcommunity.com/sharedfiles/filedetails/?id=1246619642)
- SpaceChem: I found no published solver or synthesis work. SChem is a clean-room Python reimplementation of the game backend that runs and scores solutions. — [PyPI schem](https://pypi.org/project/schem); [SChem GitHub mirror](https://gh.r-mj.com/spacechem-community-developers/SChem)
- gtw123/OpusSolver (see Q2) is the only general Opus Magnum autosolver found; others on GitHub solve the Sigmar's Garden minigame. — [gtw123/OpusSolver](https://github.com/gtw123/OpusSolver); [search results listing Sigmar solvers, e.g. benediktwerner](https://awesome.ecosyste.ms/projects/github.com%2Fbenediktwerner%2Fopus_magnum_sigmars_garden)

### Inferences
- **Turning the manual workflow into code.** The community workflow becomes these solver steps:
  1. compute rate bounds (MII);
  2. choose P from {MII, MII+1, …} that are compatible with the required cycle count;
  3. choose an AND/OR plan that minimises bottleneck load;
  4. balance with RALBP-2;
  5. instantiate stations from mined patterns with sketch/CEGIS;
  6. run conditional rewrites (multi-arm, wand, track loop) validated by the simulator.
- The "+0 latency" notation gives a natural latency lower bound for the latency term of Sum: the critical path in the AND/OR tree plus hand-off delays.

### Gaps
- The Opus Magnum Discord (where much design discussion happens) is not indexable. I could not retrieve write-ups from it.
- I found no Opus Magnum wiki page that systematically catalogues patterns ("conveyor", "wheel", "multi-gripper") with definitions. The definitions above come from blog posts and Steam guides.

---

## Q7. Which combined approach is strongest, and what are the risks?

### Takeaway
The strongest candidate is a three-level hierarchical solver, each level backed by an established method:
- **(L1) Plan:** AND/OR assembly plan plus recipe ILP. Homem de Mello & Sanderson; OpusSolver's recipe step.
- **(L2) Balance:** pick the period with a modulo-scheduling MII and Rau-style iteration, and assign tasks to arm types with a RALBP-2 solver (BBR or beam search, CP-SAT). Uses angelic lower bounds per abstract station to prune.
- **(L3) Instantiate:** fill each station from a Stitch-mined library of canonical record stations, via sketch/CEGIS against a space-time modulo reservation table, with the Rust simulator as verifier. An optional final pass of simulator-checked equality-saturation rewrites follows.

The ML counterpart is a DreamCoder-style recognition model that predicts the plan, k, P and pattern IDs. It is trained on the library-rewritten corpus and on the solver's own verified outputs.

### Cited Findings
- Each component's source is cited in Q1-Q5: [Borba et al. 2018](https://riunet.upv.es/bitstream/10251/120233/9/borba2018_Autor.pdf), [Cornell modulo scheduling](https://www.csl.cornell.edu/courses/ece6775/pdf/lecture13.pdf), [Homem de Mello & Sanderson](https://www.ri.cmu.edu/?p=15273), [Angelic HLA](https://aima.eecs.berkeley.edu/~russell/papers/icaps08-hla.pdf), [Stitch](https://ar5iv.labs.arxiv.org/html/2211.16605), [DreamCoder](https://people.csail.mit.edu/asolar/papers/EllisWNSMHCST21.pdf), [Sketch/CEGIS](https://www2.eecs.berkeley.edu/Pubs/TechRpts/2008/EECS-2008-177.pdf), [egg](https://arxiv.org/pdf/2004.03082), [OpusSolver](https://github.com/gtw123/OpusSolver).
- A precedent that a fixed compositional decomposition without balancing produces valid but far-from-optimal Opus Magnum solutions: OpusSolver "doesn't produce very optimal solutions". — [gtw123/OpusSolver](https://github.com/gtw123/OpusSolver)

### Inferences
- **Why this could beat what was tried.** All previous approaches searched at the instruction level, or built one atom at a time. The records' advantage is architectural: k arms × short tapes. A balancing layer that commits to (k, P) *first* removes the main failure mode, long single-arm tapes, by construction. The search then only has to find a feasible instance of a bounded, short-period station, which is a small CEGIS problem.
- **Cheap experiments, in order** (per the stop-flat-runs rule):
  1. **Corpus analysis, hours of CPU.** For the 20k records, compute k, P, per-arm instruction counts and the ratio max/mean arm load (the balance quality). Count how often canonical stations repeat. If a few hundred station patterns cover most records, L3 is viable.
  2. **Bound check.** Compute the ResMII-style lower bound per puzzle and compare it with the record P. If records sit at or near MII, the L2 formulation is validated.
  3. **Instantiation check.** Run L3 alone. For each record, take its own line plan (stations and hand-offs), erase the concrete layout, and test whether sketch/CEGIS from the mined library rebuilds a valid machine at the same P. This tests instantiation without the planning layers.
  4. Only then run full L1-L3 on held-out puzzles.
- **Main risks.**
  - Hand-off geometry between stations is tightly coupled in records: arms share cells and glyphs. Independent per-station synthesis may often fail at the global check.
  - Records often use tricks (wands, track rivers, period-4-is-really-period-20) that break the "one station = one fixed job" abstraction.
  - Sum includes area, which balancing ignores.
  - Experiment 3 measures the first risk directly.

### Gaps
- There is no empirical evidence (in published sources) that this hierarchy reaches record-level Sum in any Zachtronics game. The claim is an inference from analogous domains (assembly lines, robotic cells, software pipelining, library learning).
