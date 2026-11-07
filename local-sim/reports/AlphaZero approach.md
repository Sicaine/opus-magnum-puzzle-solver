# The AlphaZero approach

## In one paragraph

We use **Gumbel AlphaZero with a warm start**: a transformer learns from record solutions first, then improves by
playing against itself, with a search that runs the real simulator. Given a fixed layout, it writes the program one
instruction at a time. Search tries the most promising instructions, the network judges each resulting state, and the
network is trained to match what the search found better.

## How it works

1. **Warm start.** The network imitates 7.1 M decisions from leaderboard records, 3.5 M from classical solvers and
   2.3 M from hindsight data: random machines relabelled as solutions to whatever they happened to build.
2. **Episode.** The layout is fixed, or in a quarter of attempts built by the episode itself. Each cycle, every arm in turn picks one of 11 instructions, and the first
   decision of a cycle may be END, which closes the loop. Illegal moves are masked by simulating them.
3. **Search.** Gumbel sampling picks up to 8 candidates at the root, and sequential halving shares the look-aheads
   among them (64 in run-7). Forced moves skip the network.
4. **Learning.** The policy target is the search's improved policy. The value target is a ranked reward: did this
   attempt beat the 75th percentile of recent attempts on the puzzle? That makes puzzles with very different Sums
   comparable, and Sum is the objective.
5. **Layouts.** A separate head scores starting layouts, so effort goes to layouts the network is likely to solve.

## What it is built with

| Part | Technology |
|---|---|
| Simulator, environment, search, replay | Rust (`om-core`), multi-threaded on the CPU cores |
| Bindings | PyO3 (`om` module) |
| Network, training | PyTorch, bf16 on GPU |
| Hardware | 2 RTX 4090: GPU 0 for inference, GPU 1 for training |
| Check | omsim confirms every candidate record |

## Architecture and size

| | |
|---|---|
| Type | Pre-LN transformer over a set of hex-grid tokens |
| Size in run-7 | **6,962,447 parameters**: d 256, 8 layers, 8 heads, feed-forward ×4 |
| Larger option | 40,034,831 parameters: d 512, 12 layers. Available, not used by run-7 |
| Input | Up to 160 tokens, each with 16 categorical features summed as embeddings: atoms, arms, grippers, track, glyphs, inputs, outputs |
| Positions | 2-D rotary embeddings on the hex coordinates |
| Heads | Policy (12 actions), value, two layout-scorer heads |

## Why these choices

- **AlphaZero, not MuZero.** The game is deterministic and fully observed, and we have a perfect fast simulator, so
  there is nothing to gain from learning the dynamics.
- **Gumbel search.** It still improves the policy at few look-aheads, and every look-ahead costs a network call.
- **Warm start.** Solutions are so sparse that pure self-play from nothing would rarely see one succeed, and 10,000+
  expert solutions exist.
- **Ranked reward.** Raw Sum means different things on different puzzles.
- **Transformer on tokens, not a CNN on an image.** Boards are sparse and unbounded, and the machine is a set of
  parts. Rotary positions make it translation-invariant by construction and allow fast fused attention kernels.
- **7 M parameters.** Speed decides how much search we can afford. It reaches about 30,000 evaluations per second.
- **Masks.** One collision makes a machine worthless, so the network never gets to propose an illegal move.

## Where it stands

- Latest fixed test: **25 of 48 held-out puzzles** (22 generated, 3 leaderboard). The classical bar on the same test
  is 31 of 48, measured before Pipeline, so that bar is now higher. It equals or beats classical Sum on 17.
- 13 of 13 network machines on leaderboard puzzles match omsim.

## What limits it

- **Length.** Self-play grows its limit by itself from 96 cycles to at most 4,096, and demonstrations reach 4,096.
  Pipeline machines run to about 30,000 cycles.
- **Layouts are early.** Episodes can now place their own parts, in a quarter of self-play, but the candidates are
  random and no result is measured yet.
- **Puzzles.** The old generator stopped at 4-atom products. A second one now matches the leaderboard's chemistry,
  with polymers, and Pipeline solves 45 of its 48 held-out puzzles, which is the new bar.
- **One instruction at a time.** A long fetch-and-carry is dozens of decisions, each with its own search. That is why
  the plan in `docs/PARITY.md` adds actions that move a whole molecule to a pose.
- **Chemistry wall.** First use of unbonding and quicksilver is where self-play success falls away.
