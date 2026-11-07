# Parity between classical and ML

The rule is in `CLAUDE.md`: the goal is an ML model that beats every classical approach, whatever one side gains the
other side gets, and speed is critical. This file tracks that. A row is done when it is measured, not when it is built.

## Matrix

| Feature | Classical | ML today | Needed on the ML side |
|---|---|---|---|
| All glyphs, both wheels, halt | Yes | Environment and tokens yes, wheels only as demos | Check every part in self-play |
| Polymers | `pipeline@1-3` | Blocked | P2 |
| Programs longer than 48 cycles | Yes, up to 30,000 | Self-play 48, demos 96 | P1, P3 |
| Multi-atom reagents kept whole, fragments | Pipeline | Only if the network finds it | P3 |
| Move a molecule to a pose | Pipeline's search | One instruction at a time | P3: macro actions |
| Regrip | Pipeline, `evolution@4+` | Only by instruction | P3 |
| Relay of arms | `pipeline@2` | Fixed layouts from data | P3, P4 |
| Splits, tightening, keep-hold, copies | Evolution | None | P5: edit actions |
| Polishing | Yes | Built, never run in self-play | P1 |
| Layout design | Pipeline, Evolution, Width | Scores layouts it is given | P4 |
| Disposal for clean loops | Pipeline | Only by instruction | P3 |

| Feature | ML | Classical today | Needed on the classical side |
|---|---|---|---|
| Learned layout scorer | Yes | None | P6: scorer inside Pipeline and Evolution |
| Learned policy and value | Yes | None | P6: `neural@1` in the race, network as prior |
| Hindsight data | Yes | Not needed for search | None |
| Ranked reward | Yes | Not applicable | None |

## Steps, in order

Each step ends with the frozen held-out test, and with omsim on any new kind of machine.

- **P0 Speed.** Measure environment step, mask, observation, search and evaluation. Fix what is slow.
- **P1 Data.** Find out why 279 of 466 solver results are skipped. Raise the length limits. Add squeezed machines.
- **P2 Polymers.** Tasks, environment, tokens, trainer and evaluation.
- **P3 Macro actions.** One action moves a molecule to a pose, using Pipeline's search. Tree search then plans over
  construction steps, so every puzzle Pipeline solves becomes reachable for the network.
- **P4 Layouts.** The network picks among generated layouts, then places parts.
- **P5 Edit actions.** Evolution's operators as moves the network chooses.
- **P6 Back to classical.** Scorer and policy in the classical runners, `neural@1` in the race.

## Done means

The network, on held-out puzzles, solves at least what the best classical runner solves, at an equal or lower Sum.
