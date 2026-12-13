# Opus Lab: an Opus Magnum puzzle solver lab

An experiment in solving [Opus Magnum](https://www.zachtronics.com/opus-magnum/) puzzles automatically, scored by
**Sum = cost + cycles + area**, the Sum category of the community leaderboard (zlbb.faendir.com).

It has two sides, and the question is whether the second can beat the first:

- **Classical solvers** search for machines on the CPU cores. Several families race each other on the same puzzle.
- **A neural network** is trained on the GPUs, first by copying known machines and then by self-play, and is
  examined on puzzles it never trained on.

Both use the same simulator, a Rust port of the rules of [omsim](https://github.com/ianh/omsim), and one web page
with two tabs shows what each side is doing.

## What you see when you run it

```bash
bash local-sim/scripts/setup-gpu-box.sh   # once; installs everything inside local-sim/ (CPU_ONLY=1 without a GPU)
./start.sh                                # web page on http://<host>:8765, plus the trainer
./start.sh --no-trainer                   # web page and classical solvers only
```

The race is paused on first start: press **Resume**. `./start.sh --stop` stops everything and saves its state;
`./start.sh --status` says what is running. A race and a training run share the CPU cores, so each slows the other.

### Race tab

![Race tab: nine solver families racing on the leaderboard puzzle Airship Fuel](docs/screenshots/race.png)

The screenshot shows the solvers running on one leaderboard puzzle, Airship Fuel.

- **Top bar.** Run or pause, one puzzle or all of them, and the puzzle set: the leaderboard puzzles, the same
  puzzles started from the leaderboard's own machines ("seeded"), or a generated mix. Below it, one switch per
  solver family and the number of threads.
- **Left: puzzles.** Each puzzle with its leaderboard record and the best Sum every solver has reached so far, one
  coloured dot per solver. Bold marks the lowest.
- **Middle: the machine.** The selected solver's best machine, replayed on the board, with its cost, cycles, area
  and Sum, and each arm's instructions underneath.
- **Right: the race.** Sum over search time for every solver, with the leaderboard record as the dashed line, and
  one card per solver with its current Sum, its distance to the record and what it is doing.

Results are saved per solver and puzzle and restored on the next start. A machine can be downloaded as a
`.solution` file that the game loads.

### Training tab

![Training tab: a self-play run with its settings, held-out exam, GPU load and run history](docs/screenshots/training.png)

The screenshot shows a self-play run on two RTX 4090s, one for inference and one for training.

- **Stages.** *Imitation* copies known working machines so the network does not start from nothing. *Self-play*
  then lets it attempt puzzles with look-ahead search and learns from the attempts. Each card shows status,
  progress and its key numbers.
- **Background jobs.** The exam on held-out puzzles, which runs alongside training, and hindsight data.
- **Settings.** Every setting of the run. Those marked *live* reach the trainer within seconds; the others apply
  when the stage restarts.
- **Learning curves.** "Held-out solved" is the number to watch: puzzles the network never trained on, the same
  exam each time, compared with the classical solvers.
- **Hardware and throughput.** Load, memory and temperature per GPU, CPU load, and evaluations, attempts and
  training steps per second.
- **Run history.** Every run and branch, and why it was made.

Runs can be paused, stopped, restarted from any checkpoint, or branched with different settings.

## Where things are

| Part | Where |
|---|---|
| Simulator, puzzle generator, classical solvers, search for the network | `local-sim/om-core` |
| Server, race worker pool, command line (`opus-lab`) | `local-sim/om-server` |
| The web page | `local-sim/web` |
| Trainer (PyTorch) and Python bindings | `local-sim/trainer`, `local-sim/om-py` |
| Current direction of work | [local-sim/docs/STRATEGY.md](local-sim/docs/STRATEGY.md) |
| State of the project and daily use | [HANDOVER.md](HANDOVER.md) |
| Research and design notes | [RESEARCH.md](RESEARCH.md), [local-sim/docs/RL_DESIGN.md](local-sim/docs/RL_DESIGN.md) |

More on running and operating it: [local-sim/README.md](local-sim/README.md) and
[local-sim/trainer/README.md](local-sim/trainer/README.md).

A machine counts as a result only after omsim agrees on cost, cycles and area and reports no overlap.

## The browser version

The project started as a single browser page with its own JavaScript simulator (`src/engine.js`) and the first
solvers (Planner v1–v3, Evolution v1–v2, Hybrid, Monte Carlo). It still works without any setup: open
`dist/opus-lab.html`. The newer solvers and all of the training exist only in `local-sim/`.

### Build
```bash
node build.js
```
This inlines `src/engine.js`, `src/solvers.js`, `src/app.js` and `src/leaderboard.json` into `dist/opus-lab.html`.

Refresh the leaderboard puzzles and records (needs network access to zlbb.faendir.com and files.mors.technology):
```bash
python3 scripts/fetch-leaderboard.py src/leaderboard.json
```

### Tests and benchmarks
```bash
npm test
```
runs the simulator and glyph unit tests. Benchmarks (Node):
```bash
node test/bench.js planner@3 5000 7
```
(solver key, ms per puzzle, generated-mix seed) and `node test/lb-bench.js evolution@2 8000` for the leaderboard set.
Browser checks use Playwright (`npm run test:browser`, after `node build.js`).

### Data
`src/leaderboard.json` holds the leaderboard's Sum records and the puzzle definitions served by zlbb. Record dates
are the upload dates of the records' GIFs, because the leaderboard's own history was reset in October 2026.
