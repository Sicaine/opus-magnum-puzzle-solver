# oml: the learned-solver trainer

Imitation warm start, then AlphaZero-style self-play, controlled from the **Training** tab of
`opus-lab serve`. The design is in [`../docs/RL_DESIGN.md`](../docs/RL_DESIGN.md); the check-in protocol
is in [`../docs/TRAINER_PROTOCOL.md`](../docs/TRAINER_PROTOCOL.md).

```
local-sim/
  om-core/src/rl/   environment, featurisation, demonstrations, hindsight, replay store, Gumbel search
  om-py/            PyO3 bindings: module `om` (Library, Replay, SelfPlay)
  trainer/oml/      model.py (network), train.py (stages, threads, protocol), data.py, client.py
  scripts/          setup-gpu-box.sh, smoke-test.sh
```

## Setup on the GPU machine

Everything is installed **inside `local-sim/`**, so the project can live on its own partition. The
layout is defined in [`../env.sh`](../env.sh):

| What | Where |
|---|---|
| Rust (rustup, cargo, crate registry) | `.toolchain/rustup`, `.toolchain/cargo` |
| uv and a standalone Python | `.toolchain/bin`, `.toolchain/python` |
| venv: CUDA PyTorch, numpy, maturin, the `om` extension | `.venv/` |
| caches: pip, uv, torch, triton, inductor, CUDA kernels, tmp | `.cache/` |
| leaderboard clone, omsim | `data/` |
| checkpoints, ONNX exports, candidate records | `runs/` |
| server state (`opus-lab-results.json`, `opus-lab-training.json`), build output | `local-sim/`, `target/` |

Only the NVIDIA driver and `build-essential git curl` come from the system.

```bash
bash local-sim/scripts/setup-gpu-box.sh          # CUDA=cu126 / PYVER=3.11 to change versions
```

The setup script does the following:

- Checks the driver and GPUs.
- Installs Rust, uv, Python and CUDA PyTorch into the project.
- Builds the server and the `om` extension (`scripts/build-om.sh`).
- Clones the community leaderboard (the demonstrations) and omsim (the record verifier) into `data/`.
- Replays every leaderboard record through our simulator.
- Runs `scripts/smoke-test.sh`.

`CPU_ONLY=1` sets up a machine without a GPU.

## Running

```bash
./start.sh                          # from the repository root: server on 0.0.0.0:8765 + trainer
```

`start.sh` sources `env.sh`, rebuilds what changed, stops any running instance of this checkout, starts the
server, waits for it and starts the trainer (profile `2x4090`, leaderboard data from `local-sim/data`).
**Ctrl-C stops both**: the trainer saves a checkpoint, then the server saves its state. Output goes to
`local-sim/logs/`. Variants:

- `./start.sh --detach` runs in the background; `./start.sh --stop` and `./start.sh --status` go with it.
- `./start.sh --no-trainer` starts the web UI only.
- `PORT=9000 ./start.sh --profile cpu-smoke` changes the port; other arguments go to the trainer.

By hand:

```bash
source local-sim/env.sh                                          # every shell, before anything else
cd local-sim && ./target/release/opus-lab serve --host 0.0.0.0 --port 8765 &
cd trainer && python -m oml.train --server http://localhost:8765 \
    --profile 2x4090 --leaderboard-repo $OML_DATA/om-leaderboard
```

After changing Rust code under `om-core/` or `om-py/`, rebuild the extension with
`bash scripts/build-om.sh`.

Press **Start** in the tab. The trainer follows whatever the tab says:

- run and stage;
- pause and stop;
- live settings;
- restart-only settings, applied on **Restart stage**;
- branching from a checkpoint;
- promoting a checkpoint, which exports ONNX to `runs/exports/`.

Without `--server` it trains offline from the command line:

```bash
python -m oml.train --profile cpu-smoke --duration 300            # tiny model, CPU, ~minutes
python -m oml.train --stage selfplay --set selfplay.lookaheads=32 --size "small (7M)"
```

## What runs where

| Thread | Work | Device |
|---|---|---|
| learner | `Replay.sample` rebuilds observations by replaying episodes in Rust, in parallel; one AdamW step per batch | `learner_gpus` (GPU 1) |
| actor | `SelfPlay.advance` runs N Gumbel searches in Rust until each needs a network evaluation; one batched forward pass; `feed` | `inference_gpus` (GPU 0) |
| data | hindsight relabelling: random machine → the molecule it makes → a new puzzle with a known solution | CPU |
| eval | after every N checkpoints: greedy one-pass over held-out puzzles, compared with the classical Hybrid solver and the leaderboard record | GPU 0 |
| main | check-in every 2 s: report metrics, receive the desired state | – |

Data sources:

- **leaderboard**: every community record our simulator reproduces exactly.
- **solver**: classical solutions from `opus-lab-results.json`, or `Replay.add_solver_runs`.
- **hindsight**: produced continuously by the data thread.
- **selfplay**: the search's improved policies, with the episode's ranked reward as the value target.

Held out from all training:

- every 5th leaderboard puzzle (stable split by id);
- the generated set with seed 7, the one shown in the Race tab.

## Solver demonstrations

`python -m oml.demos --threads 12` (from `trainer/`, after `source ../env.sh`) runs Width, Planner, Hybrid and
Evolution on every training puzzle and appends each machine to `runs/solver-demos.jsonl`. Stopping is safe:
the next run skips finished work. Held-out puzzles are never solved. The trainer loads the file when it
starts, ranks each puzzle's machines by Sum for the value target, and adds every layout as a self-play task.

## Profiles

| | `cpu-smoke` | `2x4090` |
|---|---|---|
| model | tiny (0.16 M) | from the tab, default small (7 M) |
| batch | 64 | from the tab, default 2048 |
| parallel searches | 16 | 1024 |
| generated puzzles | 6 seeds | 200 seeds |
| initial hindsight puzzles | 400 | 200 000 |

On this repository's 4-core CI box, `cpu-smoke` gets through imitation (60 % held-out instruction
accuracy) in about 40 s. It is in self-play a minute later, and its greedy search solves a few
held-out puzzles within 3 minutes.

## Using a trained checkpoint

- **Test button** (Results table, every checkpoint). Runs that checkpoint on puzzles you pick: the
  held-out set, the generated set, all leaderboard puzzles, or one puzzle. You choose the look-aheads and
  the number of layouts per puzzle.
  - Manual tests share the exam worker. The trainer resumes completed groups of 16 puzzles when the
    requested settings and puzzle order still match. **Stop** ends a test early. Manual results stay in
    Tests because the puzzle list, layouts and search budget can differ from the automatic exam.
  - Each solved puzzle gets **Replay** (on the board, with cost, cycles and area) and a **.solution**
    download that the game can load.
  - More look-aheads and more layouts give better results, but take proportionally longer.
- **Use for solver** promotes a checkpoint and exports it to `runs/exports/<run>-<ckpt>.onnx`, with a
  `.json` describing the inputs. A neural runner in the Race tab that loads this export is the planned
  next step and does not exist yet.
- Checkpoints are plain PyTorch files in `runs/checkpoints/<run>/ckpt-NNNN.pt`, containing `model`,
  `size`, `constants` and `step`. Load one with `oml.model.Net(constants["slot_vocab"], constants["n_act"], size)`.

## Self-play throughput and recovery

Run `./start.sh --detach` from the repository root to upgrade an existing installation. Keep
the same output directory and launcher arguments. The launcher rebuilds the native extension
and asks the running trainer to save before restarting. The active run resumes its latest
weights and replay. Optimizer moments and the learning-rate warmup restart as before.

- Fresh self-play starts learning at 10,000 ordinary decisions. Its target share within
  non-macro draws rises linearly through 10%, 20%, 35%, 50% and 70% at 10k, 25k,
  50k, 100k and 200k decisions. A self-play checkpoint with missing replay waits for 200k.
- `reuse_limit` defaults to eight ordinary draws per new ordinary decision. A small reserve
  handles bursty episode completions. Zero disables pacing. The displayed ratio uses the last
  20 seconds, so it can exceed the long-run limit. It excludes macro and demonstration data.
- `success_priority` reserves part of ordinary draws for successful episodes. It defaults to
  zero because preferential sampling can bias the value target. The remaining draws still
  include successes. `macro_lookaheads` caps training searches for construction moves at
  eight by default. Both settings apply live.
- Automatic exams include an imitation baseline. While an exam runs the latest periodic
  request replaces older queued requests. When restarting a self-play run with no results,
  the trainer requests a score for its latest checkpoint unless there is already an exam to resume.
  The live count deduplicates puzzles across sampled, classical and learned layout searches.
  After these finish the chart gets its point. Own layouts, rich puzzles and macro moves fill in
  extra columns on that same checkpoint. Only the completed exam drives the plateau rule.
- The trainer keeps one `exam-progress.json` per run beside the checkpoints. It reuses whole
  sections of an interrupted exam when the checkpoint, settings and ordered layouts match.
  The interrupted section starts again. Older builds did not save sections.
- Program and macro attempts share GPU time with automatic exams and manual tests. If the
  program worker stays in one phase for 60 seconds the trainer writes thread stacks to
  `local-sim/logs/trainer.log` under the launcher. Optional solution polishing has its own
  bounded queue. Excess polish requests are skipped so search can continue.
- The hindsight switch only controls extra generation. Existing hindsight examples remain
  eligible for sampling and do not earn ordinary self-play replay credit.
- Auto-pause counts steps at the evaluated checkpoints. Optional `rollback` branches from an
  earlier, better self-play checkpoint with matching exam settings and attempt count. The
  parent stays paused. The child uses the latest saved replay and has rollback disabled.
  Without a better qualifying checkpoint the run pauses normally.

Compare fixed exam attempts solved and median Sum over equal wall time. Check program,
macro and exam rates separately. The training summary includes batch shapes and time
spent on search, preparing observations, waiting for inference and running the model.

## Self-play settings: what to tune

- **Look-aheads per move** (search simulations). Every look-ahead costs one network evaluation, so time
  per move grows about linearly with it. More look-aheads give better training targets.
  - 16 is a good default with Gumbel search; 8 is still a policy improvement.
  - Raise it (32–64) once self-play solves a fair share of its attempts and progress flattens.
  - The Test button usually wants more look-aheads than training, since there speed matters less.
- **Layouts.** Sampled layouts must pass `reachable_parts`, and each puzzle gets up to 8 (`--layouts-per-puzzle`).
  Expert and classical layouts are not filtered: the check rejects 16 % of real leaderboard machines.
- **Teacher** (`common.teacher`, off by default, applies on restart or in a new branch). A rule-based reader
  of the puzzle: each observation gets a direction token on the hex the decided arm should head for: an input
  while it is empty, then the unbonder, a transmutation glyph, a bonding glyph or the output, depending on what it holds
  compared with the product (`Env::direction`). Checkpoints stay compatible with it on or off.
- **Auto look-aheads** (on by default). Every 4000 training steps, progress is the difficulty ceiling plus
  the solve rate of the last 2000 attempts on generated puzzles. If it rose by less than 0.03 over its best, look-aheads go up about
  1.5×, up to `lookaheads_max`. They never go down, and the setting is the floor. `lookaheads` is plotted.
- **Auto curriculum** (on by default). Every 1500 self-play attempts on generated puzzles, the difficulty
  ceiling moves one step to keep 20–50 % of attempts solved, within your difficulty min/max.
  - Too hard: almost every episode ends at −1, and the network learns little.
  - Too easy: nothing to improve.
  - The data panel shows the current range, and the ceiling is plotted as `curriculum_ceiling`.
- **Reward percentile**: how hard it is to earn +1, relative to the puzzle's recent attempts. **Leaderboard
  share**: the real puzzles are hard, so keep the share low until generated puzzles go well.

## New records

A self-play solution that beats a puzzle's leaderboard Sum is written to
`runs/solutions/` (with the puzzle file next to it) and listed under **New records** in the tab as
unverified. Check it with omsim before submitting it:

```bash
cd $OML_RUNS/solutions
$OML_DATA/omsim/omsim -p lb_P009.puzzle -m cost -m cycles -m area lb_P009-104.solution
```

Our simulator matches omsim on 99 % of leaderboard records, but RL is good at finding the other 1 %.
