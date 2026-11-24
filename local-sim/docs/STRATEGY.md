# Strategy from 24 Nov 2026: repair working machines

This replaces the plan in `FOUNDRY.md` as the direction of work. It follows the review document "Opus Magnum Solver –
Optimization Strategy" (24 Nov 2026), checked against what this project has built and measured. Numbers are measured
unless marked *estimate*.

## Two scoreboards

Every leaderboard puzzle now exists twice in the race.

| Set | Puzzle id | What a runner starts from | What a result means |
|---|---|---|---|
| Leaderboard | `lb:<id>` | Nothing | Solved from scratch. This is the set for held-out tests and for the network |
| Leaderboard, seeded | `seed:<id>` | The six lowest-Sum leaderboard machines our simulator reproduces | Improved from the leaderboard. A Sum below the record is a candidate record |

The two never mix: a seeded result is stored under its own id, is never handed to a runner on the plain puzzle, and
the trainer does not load it. The seed file is machine-local (`data/record-seeds.json`, made by `opus-lab seeds` from
`data/om-leaderboard`); without it the seeded set does not appear.

Every result carries one of these labels, and they are never mixed in one number:

| Label | Meaning |
|---|---|
| Our simulator | Passed `evaluate` from the empty board. Not a result yet |
| omsim-checked | omsim agrees on cost, cycles and area, **and reports overlap 0** |
| Below record | omsim-checked on the seeded set, Sum below the record in our snapshot (`src/leaderboard.json`) |
| Bound matched, optimal | Not available: we have no audited lower bounds |

## What the review changes, and what it does not

| Review says | Here | Decision |
|---|---|---|
| Warm-start from leaderboard solutions | 25,747 files were local and only fed the network | Done: the seeded set |
| Core loop: destroy a piece of a verified machine, repair it, accept only verified results, credit operators per CPU-second | Evolution mutated and checked; Foundry's destroy-and-rebuild was designed, not built | Done: `repair@1` |
| Solution to event graph, change one region | The retimer's graph covers timing only, order fixed. It shortened 0 of 224 record machines | The repair step works on the failing cycle and hex instead. An order-free window solver is the next operator |
| Structural archive, operator bandit | In Evolution since v3 | Kept |
| 2 cycles per input is a pattern, not a limit | `evolution@6` stops adding arms there | Open, small |
| Exact cost enumeration | Our cost is already 0.75 × the record where search solves; 86 % of the gap is cycles | Not built |
| GPU simulator | Rejected on evidence earlier | Not built |
| AI last, as learned operator selection | Instruction-level AlphaZero stalled at 25 of 48 held-out (Pipeline: 45 of 48) | See "The network's part" |
| Sigmar's Garden, production puzzles | Outside the Sum set | Not built |

## `repair@1`

`om-core/src/solvers/repair.rs`. It builds nothing. It takes machines that work and repeats one step:

1. **Destroy.** One edit of one of 14 kinds: delete, insert, replace or swap an instruction; shift an arm's start; cut
   one cycle from every arm; move or turn a part; move or turn an arm; change an arm's length or kind; drop an arm or a
   glyph.
2. **Run.** If the machine works and its Sum is lower, keep it. An equal Sum is sometimes kept as a sideways step.
3. **Repair.** If it fails, the simulator says at which cycle and on which hex. Repair edits are aimed there: the
   instructions of the arms next to that hex in the three slots before the failure, their starts, a cut at that cycle,
   and the parts within two hexes. The edit that gets furthest (more products, then a later failure) is kept and the
   repair repeats once more. A broken machine fails early, so a repair try costs far less than a full run.
4. **Credit.** Each kind of destroy is credited with Sum gained per millisecond used, and a bandit picks the next
   kind by that rate. It starts from rates measured over the seeded set.

Evolution v6 runs inside as one more operator, with 15–60 % of the time by what it gains, so splits, regrips and
copies stay available. On a puzzle with no machine to start from, Evolution's own seed search gets all the time.

## Measured (24 Nov 2026)

Seeded set, 224 puzzles, one seed, 24 threads. `repair@1` counts are omsim-checked with overlap 0; `foundry@1` counts
are from our simulator only.

| Runner | 20 s: below record | 20 s: Sum taken off | 60 s: below record | 60 s: Sum taken off |
|---|---|---|---|---|
| `foundry@1` | 1 | 1 | 2 | 6 |
| `repair@1` | 5 | 16 | 9 | 21 |

At 60 s our simulator also put Inductive Foil one below its record (640), but omsim counts one cycle more there, so it
is not counted. That puzzle is one of the six known cycle differences.

The review's gate for this stage is "beats random mutation at the same CPU budget". `repair@1` passes it against
`foundry@1`, which is Evolution's mutation with exact retiming.

Where the gains came from at 60 s: cutting a cycle (68 improvements, 49 of them only after a repair), a cheaper arm
kind (19, 9 after repair), shifting an arm's start (25, 14 after repair). Insert and start-shift are the repair edits
that mend most often. The embedded Evolution contributed 17 of 539 Sum gained across all lines.

**Records are tight.** The gains are 1 to 12 Sum on records of 250 to 650. Nothing here suggests large gains from
single edits plus two repair steps.

**The search is saturated at this radius.** At 60 s the cut was tried about 9,000 times per puzzle on machines with
periods under 200. More time on the same edits will find little more. The next gain needs larger destroys, not better
selection.

## A correction to our simulator

The first seeded runs reported 12 to 13 machines below the record. omsim agreed on cost, cycles and area for all of
them, but reported overlap 3 to 6 for eight: they had parts on the chain of a polymer output, and an overlap machine is
not legal for Sum. Our `compile` treated those cells as free. They now block parts, as in omsim's `initial_setup`.
All 20,923 record replays are unchanged, and none of our 827 stored leaderboard machines is affected.

Rule from this: **"omsim-checked" includes `-m overlap` equal to 0.** `oml.budget`'s gate now requires it.

## The network's part

The parity rule in `CLAUDE.md` stands: what one side gets, the other gets.

- **Today the data supports a table, not a network.** A 60 s run over 224 puzzles yields about 120 improvements. That
  fits the 14 starting rates in `repair.rs` (`PRIOR`), which are measured, and nothing finer.
- **Selection is not the bottleneck yet** (see "saturated" above), so a learned selector would not change results now.
- **Where learning starts to pay:** once destroys are large (a time window, an arm with its transfers), the choices
  are too many to enumerate, and each attempt gives an exact, immediate label: did the repaired machine work, and what
  did it gain per second. That is the opposite of the end-of-episode reward that stalled AlphaZero here.
- **Owed on the ML side:** a log of attempts from long seeded race runs, then a selector trained on it and used in
  place of `PRIOR`. Not built.

## Next steps, in order

Each has a gate, measured on the seeded set at equal time against the version before it.

| # | Step | Gate |
|---:|---|---|
| 1 | No repeated attempts: remember (machine, edit) pairs, so time moves to edits not yet tried | More puzzles below record at 60 s |
| 2 | Window destroy: free one arm's instructions over a stretch of cycles and search them again with the simulator, the other arms fixed | Improves a puzzle that single edits do not |
| 3 | Order-free retiming inside a window (the review's modulo scheduling), as a repair step | Shortens the period of at least 5 seeded machines |
| 4 | Attempt log and learned selector for steps 2 and 3 | Same Sum in a third of the time |
| 5 | Refresh `src/leaderboard.json` and the seed file, then submit what is still below the record | The leaderboard accepts them |
| 6 | The same loop on our own machines on the plain set (Pipeline's are 8 × the record) | Median gap falls at equal time |

Step 6 is the open question for the from-scratch scoreboard. Single edits will not turn an atom-at-a-time machine
into a record-like one; whether window destroys do is not known.

## How to run it

```bash
source local-sim/env.sh && cd local-sim
./target/release/opus-lab seeds                                   # once: data/record-seeds.json
./target/release/opus-lab bench --solver repair@1 --set seed --ms 60000 --stats --export .cache/out
```

In the web UI: Race tab, puzzle set "Leaderboard, seeded". `examples/recordseed.rs` is the first measurement that led
here; it predates the overlap correction, so its counts are too high.
