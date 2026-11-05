# RL review: why the model does not solve more

Run-4, step ~36 000. Labels: **[M]** measured here, **[C]** read from the code, **[G]** my guess.

## 0. Update 2026-11-05: run-5 at step 220 000

Everything here is **measured** on ckpt-0067 (single seeds, so small differences mean little) unless marked. It
replaces the ranking in section 2 where they disagree.

**State.** 18 ±1 of 48 held-out since step 130 000. On 408 identical attempts at 64 look-aheads, solved attempts
went 54 (step 86 000), 85 (130 000), 90 (220 000), so the learning is real and has stopped. Fresh layouts on
held-out and training generated puzzles both solve 36 %, so it generalises across puzzles. 13 of 13 network
machines on leaderboard puzzles match omsim. Best of 4 solvers: 29/48 at 1 s, 31/48 at 5 s; on the leaderboard
alone 11/24 at 30 s.

| Held-out generated, 24 puzzles | Solved | Time |
|---|---|---|
| 8 layouts, 64 look-aheads | 17 | ~50 s |
| 8 layouts, 256 / 1 024 look-aheads | 20 / 22 | 260 / 1 062 s |
| 32 layouts, 64 look-aheads | 22 | ~145 s |
| Top 32 of 2 048 by V(s0), 64 look-aheads | 22 (random 32: 20) | ~150 s |
| Top 128 by V(s0), 1 look-ahead | 21 (random 128: 19) | ~18 s + 4 s scoring |
| 2 048 layouts, 1 look-ahead | 22 | ~155 s |

Times are halved from runs on all 48 puzzles. g7-23 and g7-24 stayed unsolved in the 1 024 look-ahead and 2 048
layout tests.

- **Layouts are the strongest lever.** Fresh layouts beat more search, and beat random restarts on the same
  layouts (20, flat after two rounds). Sum follows: the median gap to 5 s classical falls from 107 % at 8 layouts
  to 19.6 % at 2 048, both at 1 look-ahead.
- **V(s0) ranks layouts, modestly.** The top 32 solve 28 % of attempts against 20 % for random 32. It costs
  almost nothing (98 304 layouts generated and scored in 7.5 s), but the value head was not trained for this. A
  layout head trained on what actually solves is the logical next step; this reverses section 3 [G].
- **Solver machines alone hurt.** 4 000 steps on them only took 70 of 192 down to 41, stuck families unchanged,
  at 99.9 % accuracy. That test dropped all other data. A small share mixed into normal training is untested.
- **No effect:** root moves 4/8/12 (92/90/91), teacher off (87/90, on a network trained with it).
- **Leaderboard is also a program problem.** On layouts from solvers given 30 s it solves 3 of 11 puzzles (4 of 20
  layouts), the same at length 48, 96 and 192. Sampled layouts on training leaderboard puzzles: 3 of 192.
- **Stuck families (sampled attempts, held-out + training):** Bond 4 0/64, Project + bond 0/32, Mix 3/72,
  Reshape 2/48, Calcify + bond 3 5/40.

**Run-6 (steps 220 000-250 000, from ckpt-0067).** Fresh layouts and solver machines together, so their effects
cannot be separated. Fixed test, classical bar 31 of 48:

| | ckpt-0067 | run-6 ckpt-0012 |
|---|---|---|
| Puzzles solved | 22 (19 generated, 3 leaderboard) | 25 (22, 3) |
| Equal or better Sum than classical | 10 | 17 |
| Attempts solved, sampled layouts | 75 of 384 | 64 of 384 |
| Attempts solved, solver layouts | 68 of 107 | 73 of 107 |

Both columns come from one script. Rerunning it gives identical numbers, because the seed is fixed, so that is not a
noise estimate. The trainer's own evaluation of the same ckpt-0012 gave 144 attempts and 24 puzzles against 137 and
25 here, so differences of a few attempts or one puzzle mean little. Trainer evaluations at steps 232 000-250 000:
145, 144, 144, 147 attempts, against 143 before the run.

Run-6 improved Sum and reach on solver layouts, and got no better on sampled layouts. The three new puzzles are one
Bond 3, one Reshape and the first Bond 4. The leaderboard stayed at 3 of 24 and is 4 of the 6 puzzles short of the bar
(generated is 2 short). The solve rate on solver layouts (68 %) is about four times the sampled one (17 %), but
solver layouts exist only for puzzles a solver could solve, so that ratio is partly selection.

**Layout scorer.** 24 000 labelled attempts on training puzzles (ckpt-0015, 32 look-aheads, half on top-V layouts).
A small head on frozen network features ranks layouts of unseen puzzles far better than V(s0): within-puzzle AUC
0.72 vs 0.58. Fine-tuning the whole network overfits at once and does no better. Held-out test on ckpt-0015, 2 048
layouts per puzzle, 64 look-aheads, attempts solved / puzzles / equal or better Sum against the solvers:

| Layouts | Top 32 | Top 8 |
|---|---|---|
| Random | 18.8 % / 23 / 1 | 17.4 % / 18 / 0 |
| V(s0) | 22.7 % / 25 / 6 | 21.9 % / 21 / 2 |
| Scorer, solved only | 32.1 % / 25 / 0 | 33.3 % / 24 / 0 |
| Scorer, solved + Sum equally | 28.8 % / 25 / 10 | 29.7 % / 23 / 4 |

Solved alone picks easy, expensive layouts, so the second head predicts log Sum relative to the puzzle. The blend was
chosen on this same test, so its numbers are slightly flattering. Both heads now train during self-play from finished
attempts, without touching the shared layers (`selfplay.layout_scorer`). Half of self-play's fresh layouts and a separate
evaluation pass use them. That pass does not count towards `attempts_solved`, so auto-pause stays comparable, but it does
count towards puzzles solved. Run-7's first scored evaluation (step 256 000, about 1 500 scorer steps): 102 of 384 scored
attempts, 25 of 48 puzzles. Whether training on scored layouts improves the network is not measured yet.

**Performance.** Applied: integer layout candidates (identical layouts, 5× faster), `make_layouts_many`,
parallel `pending`, u8 tokens to the GPU. Not applied, static estimates only: inference on GPU 1 (`device_for`
reads only the first id, +50-80 % evaluations [G], changes the learner/actor balance), smarter length buckets
(+10-15 % [G]), relabelling off the search barrier (3-15 % [G]), a persistent thread pool (3-10 % [G]), and
early stop of terminal evaluation (5-15 % [G]). Inference was 87 % of self-play time in the recorded phase shares.

## 1. Diagnosis

The "chemistry wall" at difficulty 5 is mainly a **layout wall**. Project, Split pair and Bond need atoms on
both cells of a two-cell glyph, and most sampled layouts cannot reach both cells. No program can solve those.

| Difficulty | 2 | 4 | 5 | 6 |
|---|---|---|---|---|
| Sampled training layouts that can reach both cells [M] | 100 % | 100 % | **20.5 %** | 50 % |
| Live self-play solve rate [M] | 85 % | 70 % | **5 %** | 26 % |

- **Cause [C].** A stationary arm of length 2–3 reaches six non-adjacent hexes (`solvers/layout.rs:23-24`), and
  placement anchors only one glyph cell (`layout.rs:172-181`; `layout.rs:111` asks for two cells only for bonders).
  For Project and Split pair, 0 of 269 such layouts passed [M]. 64 % of Split pair and 65 % of Project training
  puzzles have no reachable layout at all, because each puzzle gets two fixed layouts (`train.py:1118`) [M].
- **Cost.** About 48 % of generated attempts run on layouts failing this check [M]. "Provably unsolvable" was too
  strong: the rule rejects 16 % of real leaderboard machines (1 518 of 9 397), which get there with carried molecules
  on harder puzzles. On the simple generated families it holds up: at ckpt-0036 the network solved 0 of 2 256 attempts
  on failing layouts, against 8-79 % on passing layouts of the same puzzles [M]. Change 1 below is applied. That probably also stalls the
  curriculum, and the look-ahead rise from 16 to 24 may have been a false "stall" [G: inferred, not tested].
- **The model can do the chemistry [M].** In all 8 evaluations, g7-5 (Split pair) and g7-8 (Bond 2) were solved 8/8,
  and g7-3 (Project) and g7-4 (Split pair) 5/8, although none of their sampled evaluation layouts is reachable. Those
  wins must come from the classical layout; the evaluation does not record which layout won.
- **Method.** I recomputed reach with the trainer's seeds; the puzzle order may differ, the distribution does not. It
  is a necessary condition only: it ignores collisions, so real feasibility is lower. Check: all 28 classical
  solutions and all 4 stored neural samples pass.

**Why 83 % does not mean solving.** Most of it is the above; the rest:
- It is one-step accuracy on expert states, and imitation breaks the i.i.d. assumption [Ross].
- No-ops do not inflate it much: 40 % of targets are no-ops, accuracy on the others is 0.78. Pivots are weak (0.40,
  but n≈38) [M, checkpoint 10, 1 024 decisions, 13 held-out puzzles].
- Sampled demonstrations run ~143 decisions; one miss per six is not a working program.
- Only 18 % of leaderboard demonstrations show END (1 050 of 5 911) [M], and they use expert multi-arm layouts, while
  ~87 % of sampled layouts have one arm [M].
- Beyond layouts there is real weakness: g7-10 (Bond 2) has reachable sampled layouts, a classical layout and 0/8.
  Bond 3+ and Mix stay near zero. Layouts alone will not reach Hybrid. The 24 of 48 is 21 generated + 3 leaderboard.

## 2. What I would change, by gain per effort

**1. Train only on reachable layouts, and report by family.** *Half a day.*
- What: reject unreachable layouts in `make_layouts` (`om-py/src/lib.rs:100-106`). That leaves the shared solver code
  alone. Raise `--layouts-per-puzzle` from 2 to 8. Add `generated_by_family` to `diag` and record the winning layout
  in evaluation rows. Re-baseline the evaluation, which uses the same sampler.
- Measure: from today's competence alone, difficulty 5 should reach ~24 % (5 / 20.5) [G]; ceiling above 6 within
  ~10 000 steps [G]; `eval_solve_rate` up on sampled layouts. Compare a branch from ckpt-0010 at equal steps.
- Source: unsolvable environments are the named failure mode in UED [Dennis].

**2. Classical solutions for every training puzzle.** *One day; ~8 min on all cores per data build, then cached [G].*
- What: call `add_solver_runs` on `train_gen` before `sp_tasks` is built (`train.py:250-262`) and cache the result.
- Why: the buffer holds 16 solver demonstrations, 360 decisions [M]. `FULL_SOURCE` scaling (`train.py:389`) makes that
  about 0.3 samples per batch [C]. Each new run adds a verified layout and a closed program. It also supplies the
  on-distribution single-arm demonstrations with END that item 1 cannot.
- Source: Go-Explore: solve by any means, then make it robust by imitation.
- Measure: `acc_solver`, self-play on Bond 3 and Mix, held-out generated above 15/24 [G].

**3. Let hindsight produce single atoms and two outputs.** *Half a day.*
- What: `free_molecule` rejects `comp.len() < 2` (`data.rs:87`) and `relabel` makes one product (`data.rs:172`), so a
  projected metal or an unbonded atom can never become a goal. This also limits failure relabelling. Allow singles
  (the `trivial` filter at `data.rs:163` already drops plain reagents) and pairs of molecules.
- Source: GCSL treats any trajectory as a demonstration of its own final state; HER relabels for sparse rewards.
- Measure: `relabelled_failures` per hour (now ~130) and how many use Project or the unbonder.

**4. Compare fairly, and search for whole programs.** *1–3 days.*
- What: evaluation is one greedy attempt per layout (`search.rs:273`), against 3 s of Hybrid. Use best-of-N sampled
  attempts at equal wall time, as M2 specifies. Rank many reachable layouts by `V(s0)` first. Then try policy-guided
  best-first search over the simulator.
- Source: in deterministic puzzles PHS\* solved 1000/1000 Sokoban against PUCT's 229 (best of five runs) [Orseau].
- Measure: solved puzzles and median Sum gap at equal wall time.

**5. Station-level actions.** *1–2 weeks; the biggest bet after 1–3, payoff uncertain [G].*
- What: an action "go to part X, grab/drop", expanded to instructions. `arm_stations` and `route_tape`
  (`layout.rs:234-280`) already do this for the solvers. Polish cycles afterwards with `Polisher` or neural LNS.
- Why: 24 look-aheads split over 8 root moves reach about 3–4 decisions deep [G], and a program is 30+. So search almost only
  sees the value head; `search_agreement` 0.88 fits that [G]. At 6–12 decisions per program, search could reach END.
- Source: DreamCoder's learned abstractions; AlphaDev's pruned action space.
- Measure: solves on Bond 3 and Mix at the same evaluation budget.

**6. Small checks, each hours.**
- Add Q min-max rescaling: mctx (the reference Gumbel code) rescales by default, `search.rs:63` uses a fixed range. It may amplify noise [G].
- Measure how many expert moves sequential masks forbid: `data.rs:336` allows them only in training, so self-play
  cannot make some coordinated moves (`env.rs:119`). Impact unknown; likely leaderboard only [G].
- About 80 % of generated failures are "collision with an atom" [M], on repeats, since masks keep the written pass
  legal [C]. AlphaDev rewards correctness per step; a bonus for firing the right glyph could help. Decide after item 1.

## 3. What I would not do

- **More look-aheads or the 40 M model.** Neither helps on an unsolvable layout; decide after item 1.
- **More teacher rules.** It compares only with the first unfinished output (`feat.rs:70`) and picks the nearest
  input and glyph cell regardless of role. So it misguides on the very families it targets. Re-judge after item 1.
- **Stronger reward shaping now.** About half of generated attempts are impossible tasks.
- **Chasing leaderboard puzzles.** Hybrid itself solves 3/24 there. 77 % of attempts hit the 48-cycle limit [M], and
  that limit may be too short [G].
- **Layout head (M3) now.** Worthwhile later [Mirhoseini], but filtering plus classical layouts is days, not weeks.
- **Decision Transformer, GFlowNets.** The state is already Markov, and both need solved data we lack.
- **PAIRED/ACCEL/PLR.** They fix the same failure at higher cost; PLR is worth revisiting once tasks are solvable.
- **LLM-guided search as the core.** One listing reports LLM agents solving up to 31/36 campaign puzzles (secondary
  source, not reproduced). That is a baseline to note, not a plan.

I found no published RL work on Opus Magnum.

## 4. Sources (all opened)

- Danihelka et al., Gumbel, ICLR 2022: https://iclr.cc/virtual/2022/poster/6418
- mctx `qtransforms.py`: https://raw.githubusercontent.com/google-deepmind/mctx/main/mctx/_src/qtransforms.py
- Mankowitz et al., AlphaDev, Nature 2023: https://pmc.ncbi.nlm.nih.gov/articles/PMC10247365/
- Andrychowicz et al., HER: https://arxiv.org/abs/1707.01495
- Ghosh et al., GCSL: https://arxiv.org/abs/1912.06088
- Ecoffet et al., Go-Explore: https://arxiv.org/abs/1901.10995
- Ross et al., DAgger: https://arxiv.org/abs/1011.0686
- Dennis et al., PAIRED: https://arxiv.org/abs/2012.02096
- Parker-Holder et al., ACCEL: https://arxiv.org/abs/2203.01302
- Jiang et al., PLR: https://arxiv.org/abs/2010.03934
- Orseau & Lelis, PHS: https://ar5iv.labs.arxiv.org/html/2103.11505
- Ellis et al., DreamCoder: https://arxiv.org/abs/2006.08381
- Hottung & Tierney, Neural LNS: https://arxiv.org/abs/1911.09539
- Mirhoseini et al., chip placement: https://arxiv.org/abs/2004.10746
- Chen et al., Decision Transformer: https://arxiv.org/abs/2106.01345
- Bengio et al., GFlowNets: https://arxiv.org/abs/2106.04399
- Opus Magnum Bench listing: https://benchmarklist.com/benchmarks/opus_magnum_bench/
