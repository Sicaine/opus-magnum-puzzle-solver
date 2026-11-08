# Results

The project's progress, kept in git. Written by `python3 tools/save_progress.py` (add `--training` for the training
history); run it again after the race or a budget run has found better machines.

| File | What |
|---|---|
| `best.json` | The best machine per puzzle over all runners: runner, Sum, cost, cycles, area |
| `best/*.solution` | Those machines as game files, re-checked by our simulator when written. Open them in Opus Magnum |
| `opus-lab-results.json.gz` | Every runner's best machine on every puzzle, as the server stores it. `--restore` puts it back as `opus-lab-results.json` |
| `runs/*.gz` | Result logs from `runs/`: budget runs, solver demonstrations, A/B tests |
| `opus-lab-training.json.gz` | The training runs: settings, charts, evaluations per checkpoint |

Network checkpoints and self-play history are not here: a checkpoint is 28 MB and every version would stay in the
history. They live in `runs/checkpoints/` and belong in a GitHub Release if they need to leave this machine.
