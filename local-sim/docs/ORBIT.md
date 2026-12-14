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

## Orbit v5

Choose `orbit@5` in Race. The native solver includes two trained neural networks and needs no GPU or Python process. From local-sim, run

```bash
mkdir -p .cache/orbit
cargo build --release -p om-server -p om-core --bin opus-lab --example export_orbit
python scripts/compare-orbit.py .cache/orbit/v5 200 orbit@5 orbit@4 foundry@1 pipeline@3
target/release/examples/export_orbit .cache/orbit/exports 250 orbit@5 'Alcohol Separation' 'Invisible Ink' 'Armor Filament'
python scripts/verify-orbit.py .cache/orbit/exports --omsim /path/to/omsim
```

The benchmark uses a common supported set. Use the export command for polymers too. Pick a new export directory for each run. A 200 ms target is a soft budget. A factory attempt can finish well after its slice, especially for polymers. Compare wall time alongside solves and Sum.

### How it works

1. A small network estimates when a compact loop is likely to beat a factory. It sees reagent and product counts, sizes, bonds, cycles and required glyphs. Both routes get time on ordinary puzzles. The compact route gains a dedicated quicksilver feeder for single-metal projection. On a single ring it can reserve a bond for a second socket on the exit arc.
2. Foundry and Pipeline handle balanced recipes, finite waste, disassembly, intermediate reactions, cyclic products, multiple outputs and polymers. A second network scores station layouts before expensive motion planning. The proposals vary piston spacing, relay handoffs, board geometry and the first product. Every fourth attempt keeps a single draw for exploration.
3. Verified compact machines enter Foundry’s evolution archive and retiming queue immediately. Evolution tries structural changes including multi-grippers. The scheduler minimises period subject to a fixed resource and instruction order, with size caps. Replay and part permissions gate acceptance. No global optimum is guaranteed.

See `compactPrior`, `compactMs`, `compact`, `construction`, `evolution` and `retime` in the runner's progress. The two neural models guide construction. The larger PyTorch action policy runs separately in training and sampling.

### Training and sampling

On the configured dual-GPU box, use `./start.sh --detach` from the repository root. Start a fresh imitation run in Training for a clean comparison. The 2x4090 profile preserves short v4 demonstrations and automatically tries v8 on missed generated puzzles. Long factory programs can exceed the imitation length cap. The log reports the number of replayable additions. Use `--no-factory-backfill` for a v4 comparison, or `--teacher orbit@5` to replace the first pass. The latter can take much longer on leaderboard puzzles.

To use a trained action checkpoint, activate the environment and set PYTHONPATH as above. From the repository root, run

```bash
python -m oml.sample "$CHECKPOINT" --orbit --seed 71 --layouts 4 --samples 4 --out local-sim/.cache/orbit/actions
```

Use a checkpoint trained with macro demonstrations for this mode. The router divides layout slots between blank compact boards and ranked factory boards. The policy writes low-level instructions on compact layouts and selects construction moves on factory layouts. The simulator checks the result and the scheduler tries to improve it. Optional `--refine-ms 200` hands each successful solution to the native v8 solver as a seed. It cannot turn a failed policy attempt into a reported solve. The scores file keeps the original `sampled_sum`. Macro searches can be CPU intensive, so start small.

### Refit the native networks

From local-sim in the project environment, run

```bash
mkdir -p .cache/orbit
cargo run --release -p om-core --example orbit_data -- 18 5 > .cache/orbit/trials.jsonl
PYTHONPATH=trainer python -m oml.factory .cache/orbit/trials.jsonl .cache/orbit/candidate.json
```

The arguments are generated seed count and worker count. Each puzzle gets a timed v4 trial and up to 12 independent factory layouts. Exact chemistry from generated seeds 7, 37, 83, 71, 10007 and 20007 is excluded. A stable puzzle-ID split holds out whole puzzles. The route label is one if the compact trial wins or ties the best successful factory. A successful layout scores best factory Sum divided by its own Sum. Failed builds score zero. Empty layout proposals are skipped. The validation report compares the predicted first choice with the expected score of a uniform draw on puzzles with multiple proposals and at least one success.

The included weights used the first 300 completed puzzle rows from an 18-seed, five-worker run. Parallel completion order and timed search vary. Keep the JSONL to reproduce an exact fit. To deploy a replacement, copy the candidate JSON to `om-core/src/solvers/factory.json`, rebuild the server and Python extension, and repeat the paired benchmarks.

## Orbit v6

Select `orbit@6` in Race. It runs the v5 planner and tries to shorten several arms together. For example, when two arms both turn through 180 degrees after dropping their atoms, replacing only one return leaves the other arm setting the period. V6 tries a common period and chooses allowed grippers for all the arms. It also tests shifts of downstream arms, coordinated wait removal and redundant parts. The local simulator must confirm a lower Sum before the solver accepts an edit. The joint search resumes across slices and restarts on a better incumbent.

From local-sim, compare fresh solves and then test polishing on the same saved v5 machines across builds. The second command requires the native Python module. Keep the corpus file when switching builds. The scores depend on wall time, so repeat comparisons on an idle machine.

```bash
python scripts/compare-orbit.py .cache/orbit/v6 200 orbit@6 orbit@5
python scripts/bench-polish.py .cache/orbit/v5-seeds.json --ms 50
```

### Continuing a training run

Use `./start.sh --detach` from the repository root after switching branches. This restarts the services and rebuilds the native module when required. Save a checkpoint first. Existing model and replay formats are unchanged. Replay workers now write directly into the final batch, the learner groups rows before transferring them to the GPU, and single-bucket inference avoids sorting. Background polishing spends up to a fifth of its time budget trying joint edits before the usual local search. New teacher backfills and optional sample refinement use v8.

**Finish high-confidence program moves at half budget** is a live self-play experiment, off by default. It requires at least 16 look-aheads. At halfway, every shortlisted action must have a visit. The selected non-END move needs at least 98% network probability and 95% improved policy probability. Greedy exams, design and macro decisions keep their original budgets. The learner status reports the share of moves shortened over the last 512 completed program attempts when nonzero.

For a comparison, branch from the same checkpoint and change only this switch. Compare fresh decisions per second, replay reuse and fixed held-out solves at equal wall time. A confident model can still be wrong, so check several exams before keeping the change.

## Orbit v7

Choose `orbit@7` in Race. V7 looks for a straight track shared by one or more arms. It removes one, two or four edges at a time, shifts arms and stations along either adjacent hex direction, and deletes the corresponding travel instructions on every crossing in both directions. Each proposal must obey the puzzle's parts restrictions, solve the puzzle in the simulator and lower Sum. The pass iterates on successful edits. It skips bent or independent tracks, tracks outside 3–128 hexes, and tapes containing B or C. The v6 edits remain available. V7 also tries folding exact repetitions of the whole program.

The same optimisation runs in the training polisher. Existing checkpoints and replay files work without conversion. Save a checkpoint and restart with `./start.sh --detach` to rebuild the native module. The fixed exam and the default search budget are unchanged.

### Measuring packed batches

The trainer packs observations by length in Rust, transfers tokens and coordinates once and gives the network a view of each group. Each group uses its own longest row. The original slot order is restored before the actor receives predictions. The Training tab shows the token and position bytes saved in the latest batch compared with padding every observation to the batch maximum. A single inference group saves 0% by this measure. Other tensors and model compute are excluded.

From local-sim with the trainer environment active, set `REPLAY` to a saved selfplay.bin. Use the same file for each measurement. The GPU benchmark synchronises once per sample to measure preparation, including transfer and dtype conversion. It excludes forward and backward passes.

```bash
python scripts/compare-orbit.py .cache/orbit/v7 200 orbit@7 orbit@6
python scripts/bench-polish.py .cache/orbit/v5-seeds.json --ms 50
PYTHONPATH=trainer python scripts/bench-packed.py "$REPLAY" --device cuda:1 --runs 60
```

The Python extension still returns dense buffers by default. With a positive `bucket` width, `Replay.sample` and `SelfPlay.pending` append the packed-to-original row permutation as int32 bytes. Only token and position buffers change layout. Use `oml.data.packed_tensors` with that same width to align the other fields.

## Orbit v8

Select `orbit@8` in Race. The solver retains multi-arm assembly, learned routing between compact and factory construction, exact retiming, coordinated returns, period folding and straight-track compression. V8 also tests the following changes to a working machine.

- Move the initial arm pose to the first pickup and move the empty travel to the end of the loop. For multiple arms, try both keeping the pickup time and starting earlier.
- Trim unused ends of a private, open track and rotate an input around a stationary base to shorten a pickup.
- Replace a detour with its net motion or remove opposite movements separated by useful work.
- Try repeating an earlier delivery when several trips were written out differently.

All of these edits can change intermediate collisions and chemistry. Each candidate must satisfy the parts restrictions and lower Sum under local replay. Inspect `progress.routing` for attempted and accepted v8 edits. It is a subset of `progress.joint`. Select v7 to compare on the same puzzles. Search results can vary with CPU scheduling.

### Trainer

The launcher rebuilds the native module. Save a checkpoint before restarting with `./start.sh --detach`. Existing checkpoints, replay files, packed batches, search switches, default v4 first-pass teacher and fixed exams remain compatible.

**Teach arm instructions from verified macro wins** is a live self-play switch enabled by default. A new best construction on a training puzzle can now enter the background polishing queue. The worker tries v8, then the original solution if the improvement cannot be taught. The arm controller must be able to issue the complete program within the existing demonstration cap and reproduce its Sum at END using permitted parts. These examples enter the existing solver share and give no fresh self-play credit. The dashboard counts accepted examples and rejected macro candidates for this session. The queue is bounded so busy workers can skip wins. Compare fixed exams with the switch on and off before attributing a learning benefit to it.

Weighted replay now updates decision indexes on insertion and eviction. Uniform sampling still uses global insertion order. Snapshots are spaced over the whole episode, with the initial board reconstructed on demand. The snapshot count stays within the old limit. Index entries retain references and intermediate snapshots can hold longer instruction histories, so RAM use can change.

From local-sim with the Python extension installed, use the same fixed corpus and saved replay on both revisions. Use a small replay for the repeated-file test and choose the copy count to fit available memory. The sampling digest should match for the same file and arguments. Timings exclude inserting the eviction fixtures.

```bash
python scripts/compare-orbit.py .cache/orbit/v8 200 orbit@8 orbit@7
python scripts/bench-polish.py .cache/orbit/v5-seeds.json --ms 50
python scripts/bench-replay.py "$REPLAY" --runs 30 --copies 1
```

## Orbit v9

Select `orbit@9` in Race. This version keeps v8 and adds two construction families inspired by the community machines for Refined Gold and Airship Fuel. The code uses reagent and product chemistry. It does not read solution files, puzzle names or record scores.

* Projection tries a shared intake, one or two alternating feeders, and carriers with one, two, three or six grippers. The metal difference sets the beat. The carrier can advance the first exchange and move fresh material in as the finished product leaves.
* Bonding tries two or three matching inputs, a shared bonder, optional calcification, a folding stroke and a second grip on the intermediate. A partial simulation locates an unoccupied output matching all atoms and bonds. The finite run can prime the rotor once or change its final discharge.
* Hardware queues at 50, 60, 70, 80 and 90 gold take turns independently of the winner. Some price points have no candidates for a given recipe. Progress reports attempts and best Sum in each queue. Paired phase and gripper edits also work on other incumbents with up to eight arms and 512 instructions per arm. Machines above 90 gold get their initial 500 ms for the existing search.

These are bounded geometry and schedule searches. They do not cover every way to route a product. Constructors currently require one product and output scale at most eight. Every accepted machine must pass the parts check and finish all deliveries. The final discharge optimises finite Sum, with no promise of perpetual throughput.

### Training

Run `./start.sh --detach` from the repository root to restart and rebuild. Old checkpoints load with a fresh handling head. The existing policy and value inference interface and replay file format stay the same.

* Training puzzles get blank production boards and, when they fit the length limit, solver demonstrations. The standalone sampler includes these boards with `--orbit`. The native polisher runs v8 refinement first, then v9 construction and paired edits, then local descent.
* On startup up to 4,096 community and 4,096 solver demonstrations with an exact loop are replayed. At 32 verified examples two CPU ridge regressions predict arm counts by kind from chemistry and estimate period, productive grabs per arm and Sum from chemistry plus layout. A bounded preference for these predictions supplements the normal scorer during training layout refreshes. The fixed exam and random exploration slots are unchanged. Check the trainer log for `verified pattern examples` and `prior active`.
* A four-class auxiliary loss teaches the shared network to distinguish carrying, pivoting, releasing and handing off held matter. A handoff requires another arm to hold an atom of the released component within the release cycle or two following cycles. Only training demonstrations supply labels. Other rows contribute zero. This adds no inference pass.

### Reproduce

From local-sim with a release build and matching Python extension, run

```bash
cargo test --release -p om-core -p om-server
python -m unittest discover -s trainer
python scripts/compare-orbit.py .cache/orbit/v9 200 orbit@9 orbit@8
```

The two focal puzzles are development cases. Independent omsim replay of the unseeded v9 outputs gave 70 gold, 61 cycles, 17 area for Airship Fuel and 90 gold, 62 cycles, 11 area for Refined Gold, both with zero overlap. Use the fixed held-out exam to judge any training benefit.

## Orbit v10

Select `orbit@10` in Race. This runner keeps v9 and searches additional station designs. Ordinary bonding and a multi-bonder can now compete on recipes with at least two product bonds. The multi-bonder pass uses a separate copy of the recipe analysis, leaving the original solver and older runners intact.

The designs were developed by studying five [community leaderboard machines](https://github.com/zachtronics-leaderboards/om-leaderboard/tree/91b38e095f442a07e49f3de4eed163dfa2f4db56). The solver uses relative sockets and motion sequences derived from those designs. It selects them by chemistry and searches parameters, including start offsets and output poses. It reads no record files at solve time.

| Development case | Construction | Gold | Cycles | Area | Sum |
| --- | --- | ---: | ---: | ---: | ---: |
| Health Tonic | Grip an intact reagent and pivot it between two donations | 50 | 49 | 18 | 117 |
| Hair Product | Two different grippers take turns on the same input | 60 | 60 | 14 | 134 |
| Seal Solvent | A rotating salt chain meets a projected metal | 100 | 87 | 23 | 210 |
| Warming Tonic | A rotor loads a multi-bonder while a short track carries the intermediate | 100 | 74 | 24 | 198 |
| Invisible Ink | Two half-turn copies of one station share Animismus | 160 | 92 | 32 | 284 |

A partial replay locates matching free products. Full replay must deliver every copy. The search covers a bounded set of geometries and offsets, with no promise of perpetual throughput. For supplied machines with 2–8 arms and a period of up to 128, the separate phase repair pass tries offsets for individual arms and equal synchronised tapes. It does not enumerate every combination of independent offsets.

### Learning from delayed programs

The trainer stores the start and length of each compiled demonstration tape as optional replay metadata. These labels stay out of the model's input tokens. A loop that fits the demonstration limit may use up to 32 additional startup cycles, capped at the configured limit. For example, Invisible Ink's 91-cycle loop and 11-cycle offset fit a 96-cycle limit. Its expanded 102-cycle demonstration still has no artificial END. The pattern learner reconstructs the original per-arm loops and checks all deliveries before using them. Older snapshots remain readable. Previously skipped records become available when demonstrations are reloaded from source.

Training layout refreshes also try multi-bonders. The CPU scorer learns counts of local arrangements such as shared inputs, bonding and conversion stations reachable by multiple arms, multi-atom inputs and long arms on tracks. It predicts startup delay from the layout before estimating period, reuse and Sum. The fixed exam sampler keeps its previous settings. The five development cases are useful regression tests and cannot independently establish ML generalisation.

Restart from the repository root with `./start.sh --detach` to rebuild the native module. Existing model weights can be resumed. To reproduce the comparison, run from local-sim after building the release binaries and matching extension.

```bash
cargo test --release -p om-core -p om-server
python -m unittest discover -s trainer
python scripts/compare-orbit.py .cache/orbit/v10 200 orbit@10 orbit@9
```

## Orbit v11

Use `orbit@11` to try the discovery search alongside the v10 stations. Each eligible slice starts with a 12% time allowance for discovery, or 10% before the first solution on eligible two-atom tasks. These are soft budgets. A replay already underway can overrun one. Other work goes to v10.

- Two arms approach a bonder together. The generator samples inputs and motions before looking at the product. A single input can feed both arms on successive pickups. The second arm can swing or pivot the pair away. This first generator needs single-atom reagents and searches for one two-atom product.
- For the last delivery, work backwards from the required pose through up to three swings or pivots and a release. Join that suffix to the forward simulation within the last twelve cycles. Chemistry and spawning still run forwards.
- Enumerate two-instruction windows on single-arm tapes up to 32 characters. Also try random cuts across arms on both loops and complete unrolled runs, where the final batch can have its own timing.
- Keep the lowest Sum per architecture in up to 48 cells defined by arm, multi-gripper, piston, tracked arm and glyph counts. Up to 12 separate damaged machines survive hardware removal and subsequent repair attempts. Deliveries and concurrent reaction events with held atoms guide partial repairs. Only successful forward replays compete.
- A small online logistic model ranks six edit types using the machine and damage context. It learns from improvements, valid alternatives, partial repairs and failures. Random exploration stays enabled. Race instances start fresh. The background training worker carries the model across training puzzles and saves it with checkpoints. Older checkpoints start with empty edit statistics. Hindsight tries the new generator on one seed class in four, falling back to the existing random generator. This path requires hindsight to be enabled.

Inspect `progress.discovery` in the solve result for proposals per operator, unique trials, labels, repairs, reversed finishes and inventions. Counts for reverse and invented candidates measure trials. Only the improved count measures wins over the current best.

### Measuring discovery

From local-sim with the rebuilt extension and server, run

```bash
python scripts/blind-orbit.py --out .cache/orbit/check > .cache/blind.jsonl
python scripts/compare-orbit.py .cache/orbit/v11 200 orbit@11 orbit@10
```

The first command alternates solver order on the trainer's leaderboard holdout IDs excluding P016, inspected during v10 development. It passes no seed machines, checks each returned Sum by replay, and exports v11 ties and wins against the bundled record for independent verification. Null means unsolved. The split is a development benchmark. Prior solver code includes record-inspired techniques, and the bundled targets can become stale. Repeat across seeds and longer time allowances before drawing conclusions about small differences.

Calls run in isolated processes. The default hard timeout includes process startup and is the greater of 10 seconds or ten times the requested budget. Use `--timeout` to override it. A timeout is marked separately in the JSON and counts as unsolved. This guard applies to the benchmark only. In the first unguarded 200 ms run, Voltaic Coil overran the budget in both versions. Both solved the same 32 of 51 puzzles. v11 had two lower Sums, 28 ties and two higher Sums. Neither reached a bundled record on this split.

## Orbit v12 and Evolution v7

Both runners add a search over incomplete machines. Orbit retains the v11 portfolio. Evolution retains the v6 archive of working machines and its adaptive operator selection. Evolution can also take a station or production line as a parent, run v11 repair, and ask Pipeline for a first machine on large products. Its Pipeline attempts check a soft deadline during routing. The first attempt has up to one second and retries have 100–500 ms. These can overrun a short slice. A very long build can now be abandoned before it produces anything.

### Rotating products

The generic spoke search identifies a centre connected to every other atom with identical single-atom tips. It omits the largest gap, converts the other angular gaps to pivots, and tries arm positions, lengths and turn directions around one bonding edge. Simulation finds a free output after release. The tests generate two through six spokes.

The separate two-ring construction implements the principle studied on Pattern Metal. It is specialised to a 19-atom, 24-bond geometry. A carrier changes pivot position on a short rail while the same two bonding edges attach the spokes and close the outer triangles. The metal order comes from the requested product in each orientation. The code computes the wheel rotations and searches for a compatible feeder. There is no puzzle ID check or solution file lookup. This is a record-inspired template and counts as a development case.

The capacity estimate assumes one four-tick supply stroke per manufactured metal or spoke. Pattern Metal requires 13 metals, giving 52 ticks per product under that assumption. The constructed period is 53. When mean completion time is within two ticks of this estimate, Orbit spends the slice on variations of the assembly and fresh candidates. A verified two-ring layout skips construction of the general Orbit portfolio. This fast path uses the Evolution archive to store the machine and checks external seeds immediately. This estimate is specific to the mechanism. Other machines can use parallel feeders.

### Independent exploration

The partial archive holds up to 96 distinct combinations of assembly progress, deliveries, reaction counts, unbonding and arm count. Travel and cost break close competitions. The sampler mixes fresh machines, the incumbent and archive parents. It can transfer an entire pickup-to-release motion, edit repeated strokes, remove hardware, change the phase, and cut multiple idle slots. One mutation adds a temporary bond at an observed contact, replays the changed trajectory and places an unbonder where the same two atoms actually travel. The regression test checks that a passenger moves and detaches.

The extra search accepts tapes up to 2048 characters and checks up to 12000 cycles with an early stop after 1600 cycles without output. Long programs skip the expensive partial assembly scoring. This leaves limits on long startup and unusually large machines. A partial candidate never becomes a race result until full replay succeeds. Inspect progress.exploration for the capacity estimate, archive occupancy, proposed bridges, motion exchanges, cut attempts and verified gains. A gain includes the first solution and may subsequently be superseded.

### Training

The production teacher also supplies radial layouts with the instructions removed and verified demonstrations with their original offsets. The CPU layout prior learns from product symmetry, centre degree, metal demand and machine geometry. Replay supplies additional targets for simultaneous handling, maximum degree held, busiest carrier length, unbonding, transport and delivery cadence. Predictions feed the training layout ranking. They are estimates of process properties, not exact predictions of individual bonds.

During policy training, demonstrated handling of a highly connected atom or simultaneous handling by multiple arms gets a 1.25 multiplier on the policy loss. The low three bits of each native handling label retain its action class. Bit 3 marks the emphasis. No label enters the observation. Model dimensions, inference and the fixed exam sampler are unchanged. The online training polisher also tries radial reconstruction and the partial archive. These changes do not require a new model or a larger self-play horizon.

Restart with `./start.sh --detach` from the repository root to rebuild the native extension. Select the new runners in an existing saved race lineup. Run the following in local-sim with the matching Python environment.

```bash
cargo test --release -p om-core -p om-server
python -m unittest discover -s trainer
python scripts/large-orbit.py --ms 500 --timeout 8
```

The benchmark uses Pattern Metal and eleven other large cases, alternating runner order. Every run starts in its own process with no imported machine. The soft budget excludes setup and can overrun. The hard timeout includes process startup. A missing score means no verified result. An explicit timeout flag distinguishes interrupted calls. The eleven cases test transfer of the search changes and are not an independent neural evaluation.

## Learning arm motions across puzzles

Open **Race → Technique discoveries** and try **Sweep** with Orbit 12 or Evolution 7 enabled. The green line counts admissions to the collection, including restored and replacement entries. A retired motion can be counted again if rediscovered. Dots mark new evolved entries. The gold line counts verified first solves and strict improvements over the best sum across the field on another puzzle ID. A transfer can tie a score an independent run achieves later. The graph measures reuse, not a speedup over a control run.

Open History to see the motion, source, receiving puzzle and score change. Hover a motion for the instruction letters. The horizontal axis advances once per event. Restored motions are labelled separately. The last 160 events and up to 4,096 motions persist in the existing results file. Delete saved results also clears this history. Old files are replayed once to build the initial collection.

- All unseeded race runners can contribute. Seeded leaderboard copies neither teach nor receive motions. Standalone benchmarks have no shared state.
- The extractor inspects at most 2,048 ticks, 32 arms and 32 patterns per solution. It ignores waits, empty returns and reagent wheels, folds reflected swings and pivots together and keeps strokes with 1–16 motion instructions. Different puzzle IDs can have similar chemistry.
- Replica zero considers a proposal every fourth slice. It alternates direct reuse with evolutionary proposals and periodically favours prior successes. It tries new single-arm layouts or replaces a loaded segment in an existing tape, preserving multi-arm timing with waits. Each trial has a soft deadline of 10% of a slice up to 3 ms, with at most 20 candidate replays. An individual simulation can exceed the deadline. The changed grab must actually carry the motion. Normal search continues from a win.
- Training uses a separate checkpointed collection. The polishing worker can spend the first 10% of its budget trying up to eight motions from other training puzzles. Training shows improvements over the incoming candidate, which can still be rejected by the demonstration filter. Only the existing verified demo path feeds the policy. The collection starts empty on older checkpoints and resets if the training ID set changes. No change to network dimensions or optimizer state is required.

### Evolving techniques

Open **Race → Technique discoveries → Active family lines**. Each row gives the generation, operation, parents, resulting movement and verified wins. Hover for the tape letters. Generation zero comes from observing machines. A child has one more generation than its oldest parent. The family list shows active children and their immediate parents, even when a parent has retired. The event history shows the receiving puzzle and the improvement.

- **Mutation** deletes, duplicates, swaps or substitutes instructions in a loaded stroke. **Splice** joins a prefix and suffix, avoiding immediate reversals at the join and collapsing a shared boundary instruction. Both operate independently of a particular board.
- **Pair** coordinates two strokes. The extractor also records up to eight overlapping pairs within its 32-pattern limit. For example, `aa|1|d` means the second arm grabs one tick later. Internal waits and relative handedness matter for pairs. **Retime** changes the pickup delay and **reflect** mirrors the second stroke. Pair replay needs an existing multi-arm solution. It tries replacing two loaded intervals, shortening the tapes or preserving drop positions. The simulator must confirm the new score and both changed pickup sites must carry the proposed motion.
- Failed proposals never enter the collection. A child that improves a machine can immediately become a parent. Once all 4,096 slots are filled, admission favours replacing tested, low-win entries with many attempts. A less successful newcomer cannot evict a higher-win motion.
- The last 4,096 rejected experiments are remembered by a hash of the target puzzle, incumbent machine, score and motion. The solver can retry after the incumbent changes or the deadline interrupts a trial. The cache and active families persist with the results or training checkpoint.
- Race counts strict field improvements and first solves. Training counts individual polishing improvements. Several steps can improve the same candidate before one demonstration is accepted. Neither graph nor count measures generalisation to the held-out exam.


### Scaling the collection

Race and Training each have a separate 4,096-entry limit. Selection rotates through the collection and uses small tournaments for successful motions. Crossover scans overlapping windows of 32 entries. This bounds the work of choosing parents while race workers share the collection. Active family lines displays up to 100 rows, sorted by generation and wins.

The trainer keeps its collection in Rust. It sends counts and the latest evolved win back to Python after polishing. Checkpoints retain the previous JSON format and the training split check. To compare the JSON and native interfaces, source `env.sh` in `local-sim` and run `python scripts/bench-techniques.py`. The benchmark uses a zero search budget to isolate call overhead. It does not measure GPU throughput or solve quality.

### Techniques tab

Select **Techniques** or open `/#techniques`. Switch the source between Race and the current Training run. The two collections, predictors and histories stay separate. Click a metric to plot its values over the current and preceding UTC intervals (24 hourly, 7 daily or 90 daily buckets). Hover a bar for its timestamp and exact value. History starts when this version first records activity. Older race machines are checked once for station recovery, without fabricating historical scores.

The contribution table ranks up to 100 techniques per interval by sum saved, first solves and score improvements. It includes retired entries. A first solve adds no saved points. Race compares with the best score across workers under the publication lock. Training counts each step that improves a polishing candidate. Several gains may precede a single accepted demo. These are replayed improvements and do not establish an advantage over an equal-time control.

The independent 160-event Race log remains available. The new history persists in race results and training checkpoints. Deleting race results clears the race history. Resuming a checkpoint restores its training history when the training IDs match. The trainer sends a snapshot on a new collection and about every 30 seconds. The tab polls every ten seconds while visible.

#### Station extraction and reuse

1. Trace the first loop and offsets of verified finite machines, recording resting atom contacts, grabs and releases. Group arms through common cells, input parts and processing glyphs. Isolate components with one product. A single-product component can cover the entire machine.
2. Also try up to four cuts where an arm releases an unbonded atom onto a free hex and another arm picks up that same atom ID. Treat the handoff as a temporary output and replay the feeder on its own.
3. Normalise position, orientation and initial delay relative to the output. Preserve tapes, tracks, input geometry and glyphs. Reject a component if it cannot produce its product independently in the simulator.
4. Bind ports to target reagents, preferring matching elements then atom counts. For multiple products, combine up to four lines from other puzzle IDs. Try rotations and different spacing. Only a permitted, fully replayed machine can win. The primary station receives credit once per improvement. The station table shows up to 24 active entries with lifetime counters.

The extractor skips production boards, polymers, wheels, more than eight arms, more than twelve inputs or glyphs, programs or delays above 128 ticks, and traces over 65,536 contacts. Shared components that cannot run independently are discarded. The current binding heuristic can miss compatible reagent permutations and does not synthesise arbitrary multi-atom interfaces.

#### Technique predictor

An online logistic model learns separately in Race and in the ML polishing worker. It uses 22 features including product size, bonding, number of inputs and outputs, cargo, motion family, previous performance and their interactions. It makes no GPU calls. A training example represents a proposal that replayed at least one candidate. A positive means the proposal beat the incumbent at trial start or solved an unsolved puzzle. A competing worker can still win the publication race. Interrupted failures and excluded puzzles do not train the model.

The model and a smoothed historical hit rate predict the outcome before the update. The graph samples mean squared probability error every 16 examples, using a cumulative average up to 256 examples and exponential smoothing afterwards. Lower is better. Only after 32 examples, two successes and lower error than the baseline can the model rank a small tournament every fifth direct pick. Otherwise the tournament uses prior transfer performance. Rotation, mutation and independent simulator verification continue. The error curve measures predictions along the evolving search stream. Use the fixed exam in Training for generalisation.
