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

**Saved results.** Best solution, history and search time per (solver version, puzzle) are written to
`opus-lab-results.json` every 5 s and on Ctrl-C, and handed back to the solvers on the next start
(only onto an identical puzzle). *Download .solution* gives a file the game can load.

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

## Same behaviour as the browser engine
`om-core/tests/diff.rs` compares the Rust engine with the JS engine on fixtures exported by
`node tools/export-fixtures.js`: the generated puzzle mix (bit-identical for three seeds), recipe
analysis for all 224 leaderboard puzzles, and 3 088 simulations (solver results plus random and mutated
machines, mostly failing) — outcome, cycles, outputs, score and error message all identical.
```bash
cargo test --release
```
