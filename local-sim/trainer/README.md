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
source local-sim/env.sh                                          # every shell, before anything else
cd local-sim && ./target/release/opus-lab serve --port 8765 &    # open http://<host>:8765/#training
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

## New records

A self-play solution that beats a puzzle's leaderboard Sum is written to
`runs/solutions/` (with the puzzle file next to it) and listed under **New records** in the tab as
unverified. Check it with omsim before submitting it:

```bash
cd $OML_RUNS/solutions
$OML_DATA/omsim/omsim -p lb_P009.puzzle -m cost -m cycles -m area lb_P009-104.solution
```

Our simulator matches omsim on 99 % of leaderboard records, but RL is good at finding the other 1 %.
