# Handover

State of the project and how to continue. Written for whoever picks this up next, including Claude
running locally on the GPU machine.

## Start here (24 Nov 2026)

**`local-sim/docs/STRATEGY.md` is the current direction.** Every leaderboard puzzle exists twice: `lb:<id>` from
scratch and `seed:<id>` started from the leaderboard's machines ("Leaderboard, seeded" in the Race tab, made by
`opus-lab seeds`). `repair@1` breaks one piece of a working machine and mends it where the simulator reports the
failure: 9 machines below the record at 60 s per puzzle, omsim-checked. "omsim-checked" now includes overlap 0.

## What this is

| Part | Where | Status |
|---|---|---|
| Browser simulator + 4 classical solvers (Planner v1–3, Evolution v1–2, Hybrid, NRPA) | `src/`, `build.js` → `dist/opus-lab.html` | done |
| Width solver (`width@1`): best-first width search, Rust only | `local-sim/om-core/src/solvers/width.rs` | done, in the race; 18 of the first 40 leaderboard puzzles at 5 s (A\*: 8), see RESEARCH.md |
| Pipeline (`pipeline@1`): builds machines by construction, Rust only | `local-sim/om-core/src/solvers/pipeline.rs` | done, in the race; 162 of 176 at 8 s, plus polymers, which only it can make; Sum about 15× the record |
| Evolution v3 (`evolution@3`): MAP-Elites over working machines with arm-splitting, Rust only | `local-sim/om-core/src/solvers/evo3.rs` | done, in the race; lowest shared median Sum at 5 s (113 generated, 166 leaderboard); 17 of 17 solutions match omsim, see RESEARCH.md |
| Rust port: simulator, solvers, server with Race and Training tabs | `local-sim/om-core`, `local-sim/om-server`, `local-sim/web` | done |
| Simulator fidelity vs omsim | `opus-lab verify --repo <om-leaderboard>` | 99.0 % of 20 923 replayed leaderboard records exact, none fail, 6 differ on cycles or cost |
| RL: environment, Gumbel AlphaZero search, replay, hindsight data | `local-sim/om-core/src/rl` | done, tested |
| Python bindings | `local-sim/om-py` (PyO3, abi3, module `om`) | done |
| Trainer: imitation → self-play, Training-tab protocol, tests, ONNX export | `local-sim/trainer/oml` | runs; first GPU run under way on the user's box |
| Project-local install (toolchain, venv, caches, data, runs) | `local-sim/env.sh`, `local-sim/scripts/` | done |
| One-command start | `./start.sh` | done |

Design and reasoning: `local-sim/docs/RL_DESIGN.md`. Protocol between the server and the trainer:
`local-sim/docs/TRAINER_PROTOCOL.md`. Operating the trainer: `local-sim/trainer/README.md`.

## Daily use

```bash
./start.sh                      # (re)start web UI on 0.0.0.0:8765 + trainer; Ctrl-C stops both cleanly
./start.sh --detach             # same, in the background: survives closing the terminal
./start.sh --no-trainer         # UI and classical solvers only
./start.sh --stop               # stop everything
./start.sh --status             # what runs, and how training is going
```

Running `start.sh` again restarts: it builds first (a compile error leaves the old instance running), then
finds this checkout's processes (server by binary, trainer by module + working directory, other `start.sh`
by resolved path), lets the trainer save a checkpoint and the server save its state, and starts fresh.

- The UI is at `http://<host>:8765`, with Race and Training tabs.
- Training state lives in `local-sim/opus-lab-training.json`.
- Classical results live in `local-sim/opus-lab-results.json`. Machines found outside the race reach it through
  `POST /api/results/add` (`python -m oml.budget publish`), which re-checks each one and keeps it only if it is that
  runner's best. The trainer leaves held-out puzzles out of this file.
- Race settings (running, mode, focus, threads, solvers) live in `local-sim/opus-lab-race.json`; the race
  is off until someone starts it, and otherwise comes back the way it was left.
- Logs: `local-sim/logs/{server,trainer}.log` (previous run: `*.1.log`).
- Checkpoints, exports and candidate records live in `local-sim/runs/`.

First-time setup: `bash local-sim/scripts/setup-gpu-box.sh`. It installs everything inside `local-sim/`;
`CPU_ONLY=1` sets up a machine without a GPU.

After changing Rust code under `om-core/` or `om-py/`:
- `bash local-sim/scripts/build-om.sh` rebuilds the Python extension;
- `start.sh` rebuilds the server.

## Checking on a run

The chart's first option on the Training tab, **held-out solved**, is the number to follow: puzzles solved against
the best of four classical solvers, with a projection that says when a change is within evaluation noise. The
evaluation is a fixed test: the same 8 sampled layouts per puzzle, 64 look-aheads, and the solvers' layouts from
`runs/eval-solvers.jsonl` (delete that file to re-run them). `attempts_solved` is the finest measure of it. A run
pauses itself once that stops improving for `selfplay.plateau_steps` (`selfplay.auto_pause`). Evaluations from
before this change used fewer layouts and a Hybrid-only bar, so their numbers are not comparable. Learning curves
show how training is going, not how good the solver is.

`local-sim/tools/trainctl.py` is the quick way in, for people and agents (`./start.sh --status` calls it):

```bash
python3 local-sim/tools/trainctl.py status                     # progress, speed, where the time goes
python3 local-sim/tools/trainctl.py metrics heldout_accuracy,selfplay_solved
python3 local-sim/tools/trainctl.py set selfplay.lookaheads=32
```

Behind it: `GET /api/train/summary` (compact), `GET /api/train/metrics?keys=a,b&points=40`. The summary's
`diag` tells whether things work as intended:

- `diag.batch.learner.n` must equal the batch size;
- `data` must keep its `leaderboard` and `solver` counts;
- `diag.phase_share` is the share of wall time per phase;
- `diag.episodes` shows how self-play ends, by puzzle kind and difficulty, including why attempts fail
  and whether the value head separates solved from failed attempts.

Per-source curves: `acc_<source>`, `value_err_<source>`.

## Tests

```bash
source local-sim/env.sh && cd local-sim
cargo test --release                       # JS-vs-Rust differential test, RL environment tests (~3 min)
bash scripts/smoke-test.sh                 # bindings + network + a 90 s trainer run against a throwaway server
./target/release/opus-lab verify --repo data/om-leaderboard     # simulator vs leaderboard records
```

The differential-test fixtures come from the JS engine: `node tools/export-fixtures.js 300`, about 10 min.
Any rule change must go into both `src/engine.js` and `om-core/src/sim.rs`.

## Things learned the hard way

- **CUDA wheels.** PyTorch's index links its `nvidia-*` wheels to `pypi.nvidia.com`, which timed out on
  the user's network. The setup resolves against PyTorch's index, installs `torch` from there and every
  other package from PyPI. Never put `torch` in `requirements.txt`: it can replace the CUDA build and
  download everything again.
- **Killing processes.** `pkill -f <pattern>` / `pgrep -f` also match the shell running the command. Kill
  by PID (`ps -eo pid,args | awk ...`).
- **Signals in scripts.** Background jobs of a non-interactive script ignore SIGINT. `start.sh` uses
  `set -m` and forwards signals itself, and the trainer treats SIGTERM like Ctrl-C.
- **Learner stall (seen once on the GPU box).** The step counter froze while self-play continued. Worker
  threads now run under a guard: a crash is logged to the console and the change log and the thread
  restarts; CUDA OOM halves the micro-batch. If it happens again, the log says why.
- **Accuracy in self-play is not imitation accuracy.** The charts now separate `accuracy` (matches the
  demonstrated move) from `search_agreement` (matches the self-play search's choice).
- **Replay buffer.** Leaderboard and solver demonstrations are never evicted. It used to be plain FIFO, so
  200 000 hindsight puzzles pushed every leaderboard demonstration out while the data was still loading.
  The earlier "held-out plateau at 52 %, the model memorises" was this: it never saw a real demonstration.
- **Batch mix.** A source's share is scaled by what it holds (`FULL_SOURCE`). A 30 % share of 360 solver
  decisions silently gave batches of 18–144 samples instead of 2048, because rejection sampling gave up.
- **Don't run the race during training.** It takes every core; self-play lost about a third of its speed.
- **Check the race before timed tests.** It takes every core and `opus-lab-race.json` remembers `running: true`, so it can
  come back after a restart or be started from the page. It spoiled one `evolution@4` comparison.
- **Padding.** States average 30–70 tokens but batches contain a 160. Batches are split by length
  (`LENGTH_BUCKETS`), which with the other fixes took self-play from ~6 k to ~30 k evaluations/s.
- **Evaluation across restarts.** `solver:` layout tasks are only created by the solver runs, so a cached
  baseline dropped them. The solve rate fell from 19 % to 4 % at exactly such a restart, which looked like
  self-play damage; with the layouts back it stays at 17–19 % during self-play. The solver runs now happen
  on every start.

## Open problems and next steps (in priority order)

**Start with `local-sim/docs/RL_REVIEW.md`, section 0 (2026-11-05).** Run-5 stopped improving at about step
130 000, and short tests on saved checkpoints moved the priorities: layouts matter more than look-aheads, and
solver machines alone make the network worse. Items below that predate it are history.

`runs/solver-demos.jsonl` holds 18 155 solver machines, which load into replay at the solver share and into the
self-play tasks. Run-6 tested that together with fresh layouts (`selfplay.fresh_layouts`) and is paused at step
250 000: better Sum and solver-layout results, no gain on sampled layouts or the leaderboard (RL_REVIEW section 0).
The learned layout scorer is built (`selfplay.layout_scorer`, same section); run-7 is paused at step 264 000 after checking it in the trainer.

**Network, newest state: `docs/PARITY.md` tracks parity with the classical runners.** Episodes can design their own layout
(`rl/design.rs`), self-play length grows by itself (`auto_length`), lost attempts resign, and demonstrations reach 4,096
cycles. Stacks of a stuck trainer: `kill -USR1 <pid>`, then read `logs/trainer.log`. Never let `torch.compile` run from
several threads or see unmarked shapes: it recompiles, holds the GIL and everything stalls.

**Newest state: 192 of 224 leaderboard puzzles have an omsim-checked machine, 27 of 41 polymers among them, 119 of them
from `pipeline@1` alone.** Those machines are long: median Sum across all puzzles is about 11× the record. Polymers are
`unsupported` for every other solver and for the trainer, on purpose (`pipeline::analysis`). Still unsolved: puzzles that
forbid track or piston (pipeline needs both), products with bonds no glyph can make and no reagent brings, and disjoint
products. `python -m oml.budget run --parts unsolved,polymer --runners pipeline@1` publishes through omsim.

**Latest direction: `local-sim/reports/Opus Magnum optimization strategy.md` and `local-sim/docs/OPTIMIZATIONS.md`.** The
classical gap to the records is mostly cycles, and time alone helps a lot: `python -m oml.budget` took supported
leaderboard puzzles from 31 to 57 of 136 at 300 s. `evolution@4` (multi-gripper swaps) is not proven yet. `planner@4` and
`nrpa@2` do not solve the remaining 79 yet: staged search gets stuck on landmarks, see `staged` in their progress.

1. **The chemistry wall.** Self-play solves 85 % at difficulty 2 and ~60 % at 4, but ~1 % at 5, where Split
   pair and Project start (first use of the unbonder and of quicksilver). The ceiling bounces between 4 and 5.
   Held-out evaluation sat at 7–9 of 48 early on and at 10–13 of 48 over steps 36 000–78 000 (classical: 24, measured before `width@1` existed), and
   leaderboard puzzles are ~2 %.
   - Failed attempts do close their loops (75 % at some point, 30 % at the end) and END is predicted well
     (`end_recall` 0.98). They just make no product: progress is ~0.15. So the gap is chemistry, not END.
   - Failures relabelled into demonstrations are rare for the same reason (~100 in 45 minutes).
   - The teacher (`common.teacher`) showed no effect over 6 000 steps in its first version (run-4 vs run-3),
     but had no unbonder rule. Compare `generated_by_difficulty` at 5 before judging it.
   - Ideas: more demonstrations of those puzzle families, a curriculum per family rather than one ceiling.
2. **Held-out accuracy**: solved once demonstrations stayed in the buffer (above 80 %). Reflection
   augmentation (a↔d, q↔e) is still not implemented.
3. **Layouts are not learned.** Self-play only writes programs for layouts from samplers, records and the
   classical solvers. A layout head (pointer over placements) is designed (RL_DESIGN §2) but not built.
4. **Neural runner in the Race tab.** Load the ONNX export in `om-server` (`ort` crate), add `neural@1`
   to the runner list, and use it in Compare.
5. **Simulator gaps.** Production puzzles and conduits are not simulated. Our simulator does not check that a machine
   only uses parts the puzzle allows, so only omsim catches that.

   Any candidate record must be confirmed with omsim (`local-sim/data/omsim`) before it counts.
6. **Look-ahead tuning.** Automatic now (trainer README, *Auto look-aheads*). Population-based training
   would be the next step.

## Repository conventions

- Commits go to `main` on github.com/Sicaine/opus-magnum-puzzle-solver.
- Leaderboard puzzle data (`src/leaderboard.json`) is committed on purpose; the user asked for it.
- Everything machine-local is gitignored: `.toolchain/`, `.venv/`, `.cache/`, `data/`, `runs/`, server
  state JSON and `target/`.
