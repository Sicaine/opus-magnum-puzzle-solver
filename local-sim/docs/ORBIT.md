# Orbit

The Rust Race tab includes three single-arm Orbit versions and a multi-arm version. The single-arm solvers sample existing hub layouts, start fixed arms at a pickup, combine empty turns with the next grab and use gripper symmetry to close loops. Each result must pass a full simulator replay. The search is incomplete and does not prove a layout impossible.

Orbit v2 spends 52 expansions on most layout probes, retaining the 2048-expansion attempt every thirteenth layout. It skips redundant replay for dominated states. For a new best it tries removing glyphs and exchanging fixed grippers, shortening empty rotations when the replacement has rotational symmetry. An equally short prefix can behave differently on replay, so keep v1 available for comparison.

From local-sim with the project environment active, run

```bash
cargo build --release -p om-server
python scripts/compare-orbit.py local-sim/.cache/orbit/orbit-200 200 orbit@3 orbit@2 orbit@1
python scripts/compare-orbit.py local-sim/.cache/orbit/orbit-500 500 orbit@3 orbit@2 orbit@1
```

The benchmark uses generated seeds 7, 37 and 83 and the first 48 supported leaderboard puzzles. The first solver is the reference for paired Sum comparisons. Times are approximate because the benchmark uses 50 ms slices.

## Training experiments

Rebuild the Python extension after updating Rust. From the repository root on an already configured machine, run

```bash
bash local-sim/scripts/build-om.sh
source local-sim/env.sh
export PYTHONPATH="$PWD/local-sim/trainer${PYTHONPATH:+:$PYTHONPATH}"
python local-sim/trainer/test_curriculum.py
python -m oml.pilot --teacher orbit@2 --seeds 24 --samples 32 --save local-sim/.cache/orbit/orbit.pt
python -m oml.sample local-sim/.cache/orbit/orbit.pt --seed 888 --pickup --layouts 8 --samples 16 --out local-sim/.cache/orbit/opus-888
```

The pilot measures program synthesis on teacher-solvable layouts. It excludes exact reagent/product duplicates between training and evaluation. The sampler uses fresh layouts with no teacher and exports validated solutions. Its optional pickup filter favours short fixed arms starting at an input. Both use a 32-cycle cap. Check leaderboard candidates independently with omsim.

The 2x4090 trainer profile adds Orbit demonstrations automatically. See the v4 instructions below.

## Orbit v3 and layout selection

Orbit v3 starts from v2. After a drop with one output missing, it checks for a finished molecule at another legal position. Atom types, bonds and triplex colours must match one of the six rotations. The search conservatively reserves the old output footprint. A trial relocation must pass a complete replay from cycle zero, since an earlier molecule might activate the new output. The progress field `relocated` counts valid replays involving a moved output.

A separate experimental CPU model ranks pickup layouts for the Python sampler. It uses arm length, grip count and counts of reachable or initially covered cells by station type. Training labels come from a fixed-layout Planner search capped at 180 expansions and 32 instructions, followed by full replay. A miss means the search failed within that budget. The ranker does not call the planner at inference. The Rust Race runners do not depend on PyTorch.

From the repository root with the rebuilt extension and environment above, run

```bash
python local-sim/trainer/test_layout_rank.py
python -m oml.layout_rank --save local-sim/.cache/orbit/rank.pt
python -m oml.pilot --teacher orbit@3 --seeds 24 --samples 16 --save local-sim/.cache/orbit/v3.pt
python -m oml.sample local-sim/.cache/orbit/v3.pt --pickup --ranker local-sim/.cache/orbit/rank.pt --pool 24 --layouts 8 --samples 16 --seed 71 --out local-sim/.cache/orbit/learned71
python -m oml.sample local-sim/.cache/orbit/v3.pt --pickup --pool 24 --layouts 8 --samples 16 --seed 71 --out local-sim/.cache/orbit/base71
```

Keep the pool size fixed for paired comparisons. Each invocation generates up to 12 times the pool size before geometric filtering. The ranker test reserves exact reagent/product signatures from seeds 71, 888, 771, 1001 and 1907 before generating the training set. Different seeds can still share puzzle templates. The program policy has its own data split. Use a fresh policy checkpoint for independent studies and report its teacher and budget. Teacher traces vary with CPU throughput.

## Orbit v4

V4 interleaves v3 search with up to 12,000 assembly proposals. For a single tree product with a root within two bonds of every atom, it tries carrier orientations, feeder routes, shared inputs, calcification and projection. A separate construction takes apart and reshapes three-atom chains. The carrier and feeders can move in parallel. Only full simulator replays can update the best score. Unsupported shapes still get v3 search. The extra search can cost some v3 wins on a fixed clock.

Run from local-sim with a fresh export directory and an independent omsim binary.

```bash
cargo build --release -p om-server -p om-core --bin opus-lab --example export_orbit
python scripts/compare-orbit.py /tmp/paired 200 orbit@4 orbit@3
target/release/examples/export_orbit /tmp/winners 400 orbit@4
python scripts/verify-orbit.py /tmp/winners --omsim /path/to/omsim
```

## Training on two 4090s

From the repository root on a configured box, run `./start.sh --detach`. This restarts the server and trainer. Select a fresh imitation run in Training to measure from scratch. Existing checkpoints retain prior training history. Check the trainer log for the number of programs and multi-arm examples. GPU 0 serves inference and GPU 1 learns under the default settings.

The default 2x4090 profile spends 50 ms per eligible generated and leaderboard training puzzle on Orbit v4 each time the replay data is built. Solver examples share the existing solver budget with demonstrations from files. The Training tab's teacher setting controls observation hints separately. The design and macro tasks stay enabled. Use `--teacher-ms 0` to skip online demonstrations or `--teacher orbit@3` for comparison. Optional `--expert-share 0.6` gives known layouts 60% of eligible program weight within each family that also has sampled layouts. Omit it for the original weighting. Generated examples with identical reagent and product JSON to seed 7 are excluded from training, including solver files. Different chemistry can still share a template.

### Paired CPU pilot

After building the extension and setting PYTHONPATH as above, create one exam and reuse it across teachers. Use a new exam filename to regenerate the test. This is a tiny model and a fixed-layout program-writing test. The pilot excludes exact test chemistry from its training set and reports the multi-arm subset. Compare full simulator successes at equal sample counts.

```bash
mkdir -p local-sim/.cache/orbit
for v in 3 4; do
  python -m oml.pilot --device cpu --teacher orbit@$v --seeds 40 --steps 1200 --samples 16 \
    --exam local-sim/.cache/orbit/exam.jsonl --save local-sim/.cache/orbit/pilot$v.pt
done
python -m oml.sample local-sim/.cache/orbit/pilot4.pt --assembly --pickup --seed 71 \
  --layouts 8 --samples 16 --out local-sim/.cache/orbit/fresh71
```

The exam is selected by v4 by default, so results are conditional on what it solves and can replay within 32 cycles. The separate sampler draws new boards. With `--assembly`, the geometry comes from the assembly constructor without checking the candidate program. Task creation clears all tapes and offsets before the policy sees it. The sampler fills remaining slots using its regular layout options. Seed 71 can overlap training chemistry. Use the fixed exam for the stricter split.
