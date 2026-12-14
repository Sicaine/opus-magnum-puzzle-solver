# Shortening straight tracks and their schedules together

Start the next solver experiment with a sweep over individual track edges.
The three fixtures under scripts/track-cases are frozen Evolution 7 outputs
from the P279, P042 and P072 investigation (seed 12345, 1750 ms each).
The original search is time dependent. The benchmark reuses the saved machines
so every variant starts from exactly the same tape.

| Puzzle | Original Sum | Sweep at 32 trials | Final Sum | Cycles before → after | Cuts |
| --- | ---: | ---: | ---: | ---: | ---: |
| Gilding Wax | 7771 | 5690 | 5571 | 7055 → 5094 | 23 |
| Timing Crystal | 5840 | 4992 | 4992 | 5298 → 4572 | 12 |
| Universal Compound | 4113 | 3840 | 3840 | 3514 → 3340 | 10 |

All four strategies reached the same final scores here. The independent omsim
check agreed on cost, cycles and area with zero overlap for each final machine.

| Candidate evaluations to convergence | P279 | P042 | P072 | Total |
| --- | ---: | ---: | ---: | ---: |
| Best improvement each round | 900 | 325 | 242 | 1467 |
| First improvement, restart | 346 | 147 | 137 | 630 |
| Most removable phases first | 443 | 183 | 184 | 810 |
| Resume sweep at last accepted edge | 74 | 49 | 44 | 167 |

These are candidate counts, not a wall-clock speedup. This small, selected
sample measures polishing a known solution. It cannot establish an improvement
over running Foundry or Evolution longer for the same total time.

## Reproduce

From local-sim with the existing Python om extension importable, run

```sh
python scripts/bench-track.py --strategy sweep --limit 32
for strategy in sweep ranked first best; do
  python scripts/bench-track.py --strategy "$strategy" --omsim /path/to/omsim
done
```

The optional external verifier prints independent metrics for manual comparison.
Each Python row gives puzzle, strategy, trials, cuts, starting Sum and final score.

## Why this worked

Foundry already cuts maximal empty stretches in compact.rs, preserves timing
and queues retiming separately. Its topology.rs also tries offloading a carry
to a new arm. Reuse those components. The experiment tests a different move.

1. Contract a single edge of a horizontal track. Translate every part anchor
   beyond it by one hex. A cut can fail even when the arm only travels there.
2. Collect every crossing in one period using the arm's start offset.
   Delete that phase from all tapes when every other arm waits. Otherwise
   substitute a wait for the crossing on the moving arm only. Adjust each
   start by the number of deleted phases before it.
3. Accept only a lower Sum after complete replay. Try the same position again
   on success. Continue downstream and wrap around once all later cuts fail.
   Stop after a full pass with no gain or at the trial limit.

Gilding Wax still takes 5094 cycles against the bundled record's 212.
Its delivery intervals change from 1130 then 1185 to 819 then 855.
The recurring improvement accounts for 1650 of the 1961 cycles saved.
The next structural question is which repeated long carries can become
local feeder jobs. Empty return trips alone cannot explain this gap.

## Next implementation window

1. Port the move beside Foundry compact.rs. First support only these fixture
   assumptions. Reject shared or looped tracks, clipped moves, unequal or
   unexpanded tapes, halts, non-returning paths and starts outside the period.
   Check legal geometry and use stored replay limits. Test staggered starts,
   occupied phases, broken glyph placement and exact agreement on all fixtures.
2. Preserve the sweep cursor across slices. Start with a 32-trial total per
   incumbent, yield at the worker deadline and invalidate on an unrelated
   replacement. Measure full replay latency before scheduling on many workers.
3. Compare existing Foundry retiming alone, sweep alone and their combination
   at equal elapsed time on separate unseen puzzles and multiple seeds.
   Report solved count, median paired Sum and time to first solution.
4. Only after that comparison, expose the shared move to Evolution and Orbit
   polishing. Keep these fixtures out of training and exams. For ML, measure
   how many improved machines fit existing demonstration limits before
   proposing longer replay samples or changing any GPU settings.
