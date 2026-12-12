# Orbit

The Rust Race tab includes two single-arm solvers. Both sample existing hub layouts, start fixed arms at a pickup, combine empty turns with the next grab and use gripper symmetry to close loops. Each result must pass a full simulator replay. The search is incomplete and does not prove a layout impossible.

Orbit v2 spends 52 expansions on most layout probes, retaining the 2048-expansion attempt every thirteenth layout. It skips redundant replay for dominated states. For a new best it tries removing glyphs and exchanging fixed grippers, shortening empty rotations when the replacement has rotational symmetry. An equally short prefix can behave differently on replay, so keep v1 available for comparison.

From local-sim with the project environment active, run

```bash
cargo build --release -p om-server
python scripts/compare-orbit.py /tmp/orbit-200 200 orbit@2 orbit@1
python scripts/compare-orbit.py /tmp/orbit-500 500 orbit@2 orbit@1
```

The benchmark uses generated seeds 7, 37 and 83 and the first 48 supported leaderboard puzzles. The first solver is the reference for paired Sum comparisons. Times are approximate because the benchmark uses 50 ms slices.

## Training experiments

Rebuild the Python extension after updating Rust. From the repository root on an already configured machine, run

```bash
bash local-sim/scripts/build-om.sh
source local-sim/env.sh
export PYTHONPATH="$PWD/local-sim/trainer${PYTHONPATH:+:$PYTHONPATH}"
python local-sim/trainer/test_curriculum.py
python -m oml.pilot --teacher orbit@2 --seeds 24 --samples 32 --save /tmp/orbit.pt
python -m oml.sample /tmp/orbit.pt --seed 888 --pickup --layouts 8 --samples 16 --out /tmp/opus-888
```

The pilot measures program synthesis on teacher-solvable layouts. It excludes exact reagent/product duplicates between training and evaluation. The sampler uses fresh layouts with no teacher and exports validated solutions. Its optional pickup filter favours short fixed arms starting at an input. Both use a 32-cycle cap. Check leaderboard candidates independently with omsim.

For the full trainer, start a fresh run after rebuilding the extension.

```bash
./start.sh --profile 2x4090 --teacher orbit@2 --teacher-ms 50 --expert-share 0.75
```

The teacher budget is per generated training puzzle at startup. Set it to zero to skip teacher generation. Expert share applies separately within eligible generated and leaderboard groups when both expert and sampled layouts exist. The main trainer holds out puzzle IDs. Generated IDs may still share chemistry. Old checkpoints may have seen held-out layouts and are unsuitable for clean comparisons.
