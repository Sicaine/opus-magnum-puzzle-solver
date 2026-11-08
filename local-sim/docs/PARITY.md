# Parity between classical and ML

The rule is in `CLAUDE.md`: the goal is an ML model that beats every classical approach, whatever one side gains the
other side gets, and speed is critical. This file tracks that. A row is done when it is measured, not when it is built.

## Matrix

| Feature | Classical | ML today | Needed on the ML side |
|---|---|---|---|
| All glyphs, both wheels, halt | Yes | Environment and tokens yes, wheels only as demos | Check every part in self-play |
| Polymers | `pipeline@1-3` | In demos and self-play, design tasks included. 8 in the rich held-out test | Measure |
| Puzzle mix | Solves the same puzzles | `generate_rich`: 2,400 for training, 48 held out, shaped like the leaderboard. Pipeline solves 45 of the 48, polymers 7 of 8 | Beat that bar. Adversary aimed at weak spots is not built |
| Long programs | Up to 30,000 cycles | Demos 96 cycles: at 4,096 the network lost about 15 of 55 solved exam attempts. Self-play 96, grows by itself to 4,096, known machines up to 256 | Bring long demos back with a small share |
| Multi-atom reagents kept whole, fragments | Pipeline | Only if the network finds it | P3 |
| Move a molecule to a pose | Pipeline's search | One instruction at a time | P3: macro actions |
| Regrip | Pipeline, `evolution@4+` | Only by instruction | P3 |
| Relay of arms | `pipeline@2` | Fixed layouts from data | P3, P4 |
| Splits, tightening, keep-hold, copies | Evolution | None | P5: edit actions |
| Polishing | Yes | Built, never run in self-play | P1 |
| Layout design | Pipeline, Evolution, Width | Built: episodes place their own parts, a quarter of self-play. Until 8 Nov these episodes were stored with the designed layout's task, so training replayed their design choices as instructions: everything measured on design before then trained on broken samples | Measure again, then offers from Pipeline's layouts, relays included |
| Disposal for clean loops | Pipeline | Only by instruction | P3 |

| Feature | ML | Classical today | Needed on the classical side |
|---|---|---|---|
| Learned layout scorer | Yes | None | P6: scorer inside Pipeline and Evolution |
| Learned policy and value | Yes | None | P6: `neural@1` in the race, network as prior |
| Hindsight data | Yes | Not needed for search | None |
| Ranked reward | Yes | Not applicable | None |

## Steps, in order

Each step ends with the frozen held-out test, and with omsim on any new kind of machine.

- **P0 Speed. Done.** The CPU side costs microseconds per decision, the GPU is the limit. Compiled inference with bf16
  weights: about 32,000 evaluations per second in real self-play, 1,024 searches. Compiling under autocast looked faster
  (31,700 to 43,000) but gave wrong answers on padded batches from 7 Nov 11:02 to 19:50, so numbers and self-play from
  those hours are not trustworthy. The trainer now compares compiled and plain output and refuses to run if they differ.
  Snapshots: 15,000 to 60,000 samples per second. Resignation stops lost attempts.
- **P1 Data. Done.** Demonstrations up to 4,096 cycles: 7.1 M expert and 820 k solver decisions. Automatic episode length.
- **P2 Polymers. Built.** They reach demos, self-play and a held-out test, through the rich generator. 667 of 2,274 rich demos were skipped, 439 of them for being over 4,096 cycles.
- **P4 Layouts. Built, moved up.** Layout moves come first: layouts matter more than look-aheads.
- **P3 Macro actions.** One action moves a molecule to a pose, using Pipeline's search. Tree search then plans over
  construction steps, so every puzzle Pipeline solves becomes reachable for the network.
- **P5 Edit actions.** Evolution's operators as moves the network chooses.
- **P6 Back to classical.** Scorer and policy in the classical runners, `neural@1` in the race.

## Measuring

The fixed test is the exam's 384 sampled layouts: 64 look-aheads, 256 cycles, solved attempts counted
(`.cache/bench/old_exam.py <run>/<ckpt>`, about 6 minutes). Healthy run-6 and run-7 checkpoints solve 53 to 60.
Every restart costs a lot: from R7·6 (55), 2,000 steps later the code of 7 Nov 02:28 solves 43, current code 35,
current code with 4,096-cycle demos 20. It recovers with training (R12: 27, 32, then 41 at 16,000 steps). Replay is
rebuilt at every start and self-play history is lost, so for a while batches are nearly all demos. The learner now
waits until self-play holds 200,000 decisions again.

Look-aheads at test time, R10 at step 316,000 on the fixed test: 64 solve 48 attempts (12 puzzles) in 195 s, 256
solve 62 (16 puzzles) in 726 s. A quarter of the speed buys 30 % more.

## Done means

The network, on held-out puzzles, solves at least what the best classical runner solves, at an equal or lower Sum.
