# Opus Lab — local (Rust)

The simulator and all solvers from the browser version, ported to Rust, running on every core of the
machine, with the same web UI for control and visualisation.

```
local-sim/
  om-core/     simulator (omsim rules), recipe analysis, .puzzle/.solution, puzzle generator, solvers
  om-server/   `opus-lab` binary: autoscaling worker pool + HTTP API + embedded web UI, CLI benchmarks
  web/         the UI (served by the binary; replays solutions with ../src/engine.js)
  tools/       fixture exporter for the differential test, JS throughput benchmark
  docs/        RL design for training a model that suggests solutions
```

## Run
```bash
cd local-sim
cargo run --release -- serve            # http://127.0.0.1:8080
```
Options: `--port 8080`, `--host 0.0.0.0` (reach it from another machine), `--threads N` (default: every
core this process may use), `--data opus-lab-results.json` (saved results).

**Autoscaling.** The pool sizes itself from `std::thread::available_parallelism()`, which respects CPU
affinity and cgroup CPU quotas (containers, `taskset`). The UI's *Threads* box changes the number of
active workers live (Auto = all detected cores, max 2× cores). Work is split into persistent jobs
(solver version × puzzle × replica): in *This puzzle* mode every enabled solver gets
`threads / solvers` replicas with different seeds; in *All puzzles* mode every (solver, puzzle) pair is
a job and the workers time-slice all of them. Switching solvers or thread counts never resets a job; new
replicas start from the best known result.

**Remembered settings.** The race starts paused the first time. After that, running/paused, mode, focus,
threads and solver switches are saved to `opus-lab-race.json` on every change (`--race-config` changes the
path) and restored on the next start. A race and a training run compete for the same cores.

**Saved results.** Best solution, history and search time per (solver version, puzzle) are written to
`opus-lab-results.json` every 5 s and on Ctrl-C, and handed back to the solvers on the next start
(only onto an identical puzzle). *Download .solution* gives a file the game can load.

## Training tab
The page has two tabs: **Race** (the solvers) and **Training** (the learned solver from
[docs/RL_DESIGN.md](docs/RL_DESIGN.md)). The Training tab shows:

* the **pipeline**: *Imitation* (warm start) → *Self-play* (AlphaZero-style), each with status, progress
  toward its finish criterion and key numbers, plus the background jobs (hindsight data, evaluation);
* **editable settings** per stage and for both stages — *live* ones reach the trainer at its next check-in,
  *on restart* ones (model size, GPU roles, batch, replay buffer) wait for "Restart stage";
* run controls: start / pause / stop, advance to the next stage, **branch** a new run from any checkpoint,
  and **use a checkpoint for the neural solver**;
* **hardware**: each GPU (NVML: utilisation, memory, temperature, power, 10-minute history) and CPU/RAM;
* **throughput** (network evaluations, self-play attempts, training steps, samples, hindsight examples);
* **learning curves** per run (training solid, held-out dashed) with markers for every setting or stage change;
* **results** per checkpoint on held-out puzzles (solve rate, Sum gap to the classical solvers and to the
  leaderboard record) and new records (only after omsim confirms them);
* a **live look inside**: a sample attempt replayed on the board with the network's top-3 next
  instructions and value estimate each cycle; the data mix; and a change log.

The server keeps the desired state and the trainer checks in every few seconds
([docs/TRAINER_PROTOCOL.md](docs/TRAINER_PROTOCOL.md)). Training state is saved to
`opus-lab-training.json`; `--training-data` changes the path.

The trainer is in [`trainer/`](trainer/README.md):

- imitation on leaderboard, solver and hindsight data;
- Gumbel AlphaZero self-play, with the search in Rust (`om-core/src/rl`, bindings in `om-py`);
- PyTorch on the GPUs.

Everything it needs installs inside this folder (`env.sh`: toolchain, venv, caches, data, runs):
```bash
bash scripts/setup-gpu-box.sh                       # once (CPU_ONLY=1 on a machine without GPU)
source env.sh
./target/release/opus-lab serve --port 8765 &
cd trainer && python -m oml.train --server http://localhost:8765 --profile 2x4090 --leaderboard-repo $OML_DATA/om-leaderboard
```
`tools/fake-trainer.py` still drives the tab with synthetic numbers, without PyTorch.

**Checking the simulator against the leaderboard.**
`opus-lab verify --repo <om-leaderboard clone>` replays every record and compares cycles, cost and area.
Currently 99.0 % of the 9 020 simulable records match exactly.

GPU monitoring loads NVIDIA's NVML at runtime: on a machine without NVIDIA drivers the tab says
"no GPU detected" and shows GPUs only if a trainer reports them.

## Benchmarks
```bash
cargo run --release -- simbench                                   # raw simulator speed, 1 thread vs all
cargo run --release -- bench --solver planner@3 --ms 5000         # generated mix, one puzzle per core
cargo run --release -- bench --solver nrpa@1 --set lb --limit 40  # leaderboard puzzles
node tools/js-simbench.js                                         # the JS engine on the same workload
```
Measured in the 4-vCPU development container:

| | JS (Node) | Rust |
|---|---|---|
| simulated cycles/s, 1 thread | 228 k | 987 k (4.3×) |
| simulated cycles/s, 4 threads | – | 2.5 M |
| generated mix solved, 5 s/puzzle: Planner v3 / Evolution v2 / Monte Carlo / Hybrid | 17 / 12 / 9 / 20 | 21 / 14 / 16 / 21 |

**Evolution v3** (`evolution@3`, Rust only, see `../RESEARCH.md`) starts from Planner and Width machines and splits arms into pipelines. At 5 s/puzzle, 6 threads: generated 24 / 24, shared median Sum 113; first 40 leaderboard puzzles 17, shared median 166. Its solutions have not been checked against omsim yet.

**Width** (`width@1`, Rust only, see `../RESEARCH.md`), measured on the 24-core GPU box with 6 threads, 5 s/puzzle:

| | Planner v3 | Hybrid | Width |
|---|---|---|---|
| generated mix solved | 21 / 24 | 23 / 24 | 24 / 24 |
| first 40 leaderboard puzzles solved | 8 | 8 | 18 |
| median Sum on puzzles all three solve (generated / leaderboard) | 116 / 183 | 122 / 189.5 | 118 / 198.5 |

## Same behaviour as the browser engine
`om-core/tests/diff.rs` compares the Rust engine with the JS engine on fixtures exported by
`node tools/export-fixtures.js`: the generated puzzle mix (bit-identical for three seeds), recipe
analysis for all 224 leaderboard puzzles, and 3 088 simulations (solver results plus random and mutated
machines, mostly failing) — outcome, cycles, outputs, score and error message all identical.
```bash
cargo test --release
```
