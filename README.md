# Opus Lab — an Opus Magnum puzzle solver lab

A browser page where several solvers race on Opus Magnum–style puzzles and try to minimise
**Sum = cost + cycles + area** (the community leaderboard's Sum category).

- **Simulator** (`src/engine.js`) follows the rules of [omsim](https://github.com/ianh/omsim): two half-cycles per
  cycle, continuous collision checks, arms (arm, bi-, tri-, hexa-arm, piston), tracks, and the glyphs bonder,
  unbonder, triplex bonder, multi-bonder, calcification, duplication, projection, purification, animismus,
  dispersion, unification and disposal. Not simulated: polymers, production puzzles, Van Berlo / Ravari wheels.
  Area is an approximation of omsim's.
- **Solvers** (`src/solvers.js`), versioned: Planner v1–v3, Evolution v1–v2, Hybrid, Monte Carlo (NRPA).
  The Rust version in `local-sim/` adds Width (`width@1`) and Evolution v3 (`evolution@3`), which are not in the browser page.
  See [RESEARCH.md](RESEARCH.md) for the research and design notes.
- **Puzzles**: the 224 puzzles with a Sum record on the community leaderboard (zlbb.faendir.com), oldest record
  first (136 can be simulated), or a generated mix. `.puzzle` files can be imported; solutions export as
  `.solution` (base64).
- **Page** (`src/index.html`, `src/app.js`): worker pools (threads per solver), version comparison, solver
  switches, sweep mode, and results saved per solver and puzzle (page database or browser storage).

## Use
Open `dist/opus-lab.html` in a browser. The solvers start immediately.

## Build
```bash
node build.js
```
This inlines `src/engine.js`, `src/solvers.js`, `src/app.js` and `src/leaderboard.json` into `dist/opus-lab.html`.

Refresh the leaderboard puzzles and records (needs network access to zlbb.faendir.com and files.mors.technology):
```bash
python3 scripts/fetch-leaderboard.py src/leaderboard.json
```

## Tests and benchmarks
```bash
npm test
```
runs the simulator and glyph unit tests. Benchmarks (Node):
```bash
node test/bench.js planner@3 5000 7
```
(solver key, ms per puzzle, generated-mix seed) and `node test/lb-bench.js evolution@2 8000` for the leaderboard set.
Browser checks use Playwright (`npm run test:browser`, after `node build.js`).

## Data
`src/leaderboard.json` holds the leaderboard's Sum records and the puzzle definitions served by zlbb. Record dates
are the upload dates of the records' GIFs, because the leaderboard's own history was reset in October 2026.
