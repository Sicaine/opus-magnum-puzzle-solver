# Handover

State of the project and how to continue. Written for whoever picks this up next, including Claude
running locally on the GPU machine.

## What this is

| Part | Where | Status |
|---|---|---|
| Browser simulator + 4 classical solvers (Planner v1–3, Evolution v1–2, Hybrid, NRPA) | `src/`, `build.js` → `dist/opus-lab.html` | done |
| Rust port: simulator, solvers, server with Race and Training tabs | `local-sim/om-core`, `local-sim/om-server`, `local-sim/web` | done |
| Simulator fidelity vs omsim | `opus-lab verify --repo <om-leaderboard>` | 99.0 % of 9 020 simulable leaderboard records exact |
| RL: environment, Gumbel AlphaZero search, replay, hindsight data | `local-sim/om-core/src/rl` | done, tested |
| Python bindings | `local-sim/om-py` (PyO3, abi3, module `om`) | done |
| Trainer: imitation → self-play, Training-tab protocol, tests, ONNX export | `local-sim/trainer/oml` | runs; first GPU run under way on the user's box |
| Project-local install (toolchain, venv, caches, data, runs) | `local-sim/env.sh`, `local-sim/scripts/` | done |
| One-command start | `./start.sh` | done |

Design and reasoning: `local-sim/docs/RL_DESIGN.md`. Protocol between the server and the trainer:
`local-sim/docs/TRAINER_PROTOCOL.md`. Operating the trainer: `local-sim/trainer/README.md`.

## Daily use

```bash
./start.sh                      # web UI on 0.0.0.0:8765 + trainer; Ctrl-C stops both cleanly
./start.sh --no-trainer         # UI and classical solvers only
```

- The UI is at `http://<host>:8765`, with Race and Training tabs.
- Training state lives in `local-sim/opus-lab-training.json`.
- Classical results live in `local-sim/opus-lab-results.json`.
- Checkpoints, exports and candidate records live in `local-sim/runs/`.

First-time setup: `bash local-sim/scripts/setup-gpu-box.sh`. It installs everything inside `local-sim/`;
`CPU_ONLY=1` sets up a machine without a GPU.

After changing Rust code under `om-core/` or `om-py/`:
- `bash local-sim/scripts/build-om.sh` rebuilds the Python extension;
- `start.sh` rebuilds the server.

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
- **Replay buffer.** Self-play evicts its own oldest episodes once it holds 70 %, so demonstrations stay.

## Open problems and next steps (in priority order)

1. **Self-play success rate.** It was 2–8 % on the first GPU run, so the network learns little.
   - The auto curriculum, just added, moves the difficulty ceiling to keep 20–50 % solved.
   - Watch the `selfplay_solved` / `curriculum_ceiling` curves and the per-checkpoint solve rate in Results.
   - If the solve rate stays low:
     - more demonstrations in the mix;
     - lower `leaderboard_share`;
     - a higher `max_len`, so more leaderboard records keep an END label;
     - start self-play only once held-out accuracy is higher.
2. **Held-out accuracy plateau (~50–55 %)** while training accuracy reaches 85–90 %: the model memorises
   the training puzzles. Try:
   - the reflection augmentation (not implemented; it swaps a↔d and q↔e);
   - more hindsight data (`hindsight_init` / chunk);
   - dropout or weight decay;
   - the medium model once the data is larger.
3. **Layouts are not learned.** Self-play only writes programs for layouts from samplers, records and the
   classical solvers. A layout head (pointer over placements) is designed (RL_DESIGN §2) but not built.
4. **Neural runner in the Race tab.** Load the ONNX export in `om-server` (`ort` crate), add `neural@1`
   to the runner list, and use it in Compare.
5. **Simulator gaps.** Not simulated:
   - polymers, production puzzles;
   - the equilibrium glyph;
   - Van Berlo and other baron parts;
   - halt instructions;
   - the PASS_THROUGH_ALLOY tournament puzzle, whose rules we don't reproduce.

   Any candidate record must be confirmed with omsim (`local-sim/data/omsim`) before it counts.
6. **Look-ahead tuning.** Auto look-aheads (periodic greedy probes at S/2, S, 2S on curriculum tasks; see the
   trainer README) is implemented. It was tested on CPU only, with a tiny model, so it has not yet been
   seen moving the value on a strong network. Check the probe lines in the change log on the GPU box. If
   the probes are too noisy, raise `--probe-tasks` (default 48). The next step would be population-based
   training over lr, reward percentile and look-aheads.

## Repository conventions

- Commits go to `main` on github.com/Sicaine/opus-magnum-puzzle-solver.
- Leaderboard puzzle data (`src/leaderboard.json`) is committed on purpose; the user asked for it.
- Everything machine-local is gitignored: `.toolchain/`, `.venv/`, `.cache/`, `data/`, `runs/`, server
  state JSON and `target/`.
