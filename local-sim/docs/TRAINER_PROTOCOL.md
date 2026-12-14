# Trainer ↔ server protocol

The Training tab never talks to the trainer directly. The server (`opus-lab serve`) holds the
**desired state** that the UI edits; the trainer **checks in** every few seconds, reports what it is
doing, and gets the desired state back. A trainer that restarts or reconnects simply resumes from the
next check-in.

The real trainer (`trainer/oml/train.py`) and `tools/fake-trainer.py` (synthetic numbers, no PyTorch)
both implement this protocol.

## Check-in

`POST /api/train/report` with JSON (every field optional except `trainer`):

```jsonc
{
  "trainer": { "name": "oml-trainer", "version": "0.1", "host": "box" },
  "run": "run-2",                    // the run it is working on (from the last answer)
  "stage": "selfplay",               // the stage it is actually executing
  "status": "running",               // running | paused | stopped | idle
  "step": 123456,                    // global training step of this run
  "stage_progress": 0.42,            // 0..1 toward the stage's finish criterion
  "stage_finished": "imitation",     // send once when a stage meets its criterion
  "restarted": true,                 // send once after applying restart-only settings
  "metrics": { "policy_loss": 1.02, "accuracy": 0.58, "heldout_accuracy": 0.55 },
  "throughput": { "evals_per_s": 71000, "attempts_per_s": 88, "train_steps_per_s": 4.1,
                  "samples_produced_per_s": 4400, "samples_consumed_per_s": 8200, "hindsight_per_s": 3100 },
  "checkpoint": { "id": "ckpt-0012", "step": 120000, "stage": "selfplay", "metrics": { } },
  "eval": { "checkpoint": "ckpt-0012", "solve_rate": 0.83, "median_gap_classical": -0.04,
            "median_gap_record": 0.31, "puzzles": [ { "pid": "lb:P009", "name": "Face Powder",
            "neural": 112, "classical": 118, "record": 105 } ] },
  "records": [ { "pid": "lb:P009", "sum": 104, "verified_by": "omsim" } ],   // new leaderboard bests
  "data": { "leaderboard": 18432, "solver": 9120, "hindsight": 12000000, "curriculum": [2, 12], "replay_fill": 0.8 },
  "sample": { "pid": "g7-10", "solution": { /* Solution JSON */ },
              "steps": [ { "top": [["a", 0.81], ["d", 0.12], ["f", 0.04]], "value": -0.12 } ] },
  "diag": { "phase_share": { "actor.infer": 0.8 }, "batch": { }, "episodes": { }, "replay": { } },  // free-form, stored as sent
  "gpus": [ { "index": 0, "name": "…", "role": "inference", "util": 93, "memUsed": 7.1e9, "memTotal": 25.7e9,
              "temp": 71, "powerW": 390, "powerLimitW": 450 } ],               // only used when the server has no NVML
  "system": { "actors": 6, "replayFill": 0.8 },
  "message": "free-text event shown in the change log"
}
```

Metrics are any numeric keys; the UI plots them as learning curves (names containing `heldout` are
drawn as the held-out line of their series). Throughput keys are also stored as `tp.<key>` series.

## Answer: the desired state

```jsonc
{
  "run": "run-2", "name": "run 1 from ckpt-0007",
  "stage": "selfplay",                       // switch stage when it differs from yours
  "status": "running",                       // running | paused | stopped
  "settings": { "imitation": { … }, "selfplay": { … }, "common": { … }, "jobs": { … } },
  "settings_version": 7,                     // apply live settings whenever this changes
  "restart_requested": 1,                    // increments: restart the current stage
  "restart_pending": ["common.model"],       // restart-only keys changed since the last restart
  "parent": { "run": "run-1", "checkpoint": "ckpt-0007" },   // branched runs start from this checkpoint
  "promoted": "ckpt-0012",                   // checkpoint chosen for the neural solver (export it)
  "tests": [ { "id": "test-3", "checkpoint": "ckpt-0012", "puzzles": "heldout",   // or "leaderboard",
               "lookaheads": 32, "layouts": 8, "status": "queued" } ]            // "generated", or [ids]
}
```

Rules:
* **Run changed** → stop the old run, load `parent.checkpoint` (if any) and continue as the new run.
* **settings_version changed** → apply every setting marked `live` in the schema (`GET /api/train/state`
  → `schema`). Settings with `"live": false` (model size, GPU roles, replay buffer, batch) only apply
  when the stage restarts: restart when `restart_pending` is non-empty or `restart_requested` increased,
  then send `"restarted": true` once.
* **Stage changed** → finish the current step, switch to the new stage from the current weights.
* **Stage criterion met** → send `"stage_finished": "<stage>"` once; the server advances automatically
  when `auto_advance` is on.
* **promoted** → export that checkpoint (ONNX) for the neural solver.
* **tests** (Test button) → run each `queued` test (or a `running` one after a trainer restart) before
  the automatic evaluation; report progress with
  `"test": { "id", "status": "running" | "done" | "stopped" | "failed", "done", "total", "message",
  "results": [ { "pid", "name", "neural", "classical", "record", "solution", "cost", "cycles", "area", "note" } ] }`.
  A test whose status becomes `stopping` must stop and report `stopped`. `GET /api/train/solution?run=&test=&pid=`
  serves a found solution as a `.solution` file.

## Other endpoints

* `GET /api/train/state` — everything the tab shows: runs (settings, metrics, checkpoints, evaluations,
  log, throughput, data, sample), the settings schema, trainer connection, GPUs (NVML or trainer-reported)
  and CPU/RAM.
* `GET /api/train/summary?run=&log=20` — a compact view for monitoring: latest metrics with their value 5 min
  and 1 h ago, evaluations per checkpoint split by puzzle kind, tests, the trainer's `diag`, GPUs, log tail.
* `GET /api/train/metrics?run=&keys=a,b&points=40` — learning curves as `[step, unix time, value]`; without
  `keys`, the list of series. `tools/trainctl.py` wraps both.
* `POST /api/train/control` — UI actions: `{ "action": "start" | "pause" | "stop" | "advance" |
  "restart_stage" | "select" | "promote" | "branch" | "settings" | "rename" | "test" | "test_stop" | "test_delete", "run": "run-1",
  "checkpoint": "ckpt-0007", "settings": { "selfplay": { "lookaheads": 32 } } }`.

Training state is saved to `opus-lab-training.json` next to the server.

## Sharing a workstation

For a loopback connection, a trainer reporting `status=running` gives Race Auto a budget of one worker per four available logical CPUs, with a minimum of one. A non-running report or 15 seconds without a running heartbeat restores all CPUs. An explicit Race thread count always wins. The server includes `raceWorkers` in local report responses, with zero when Race is paused. External connections do not change these budgets. A loopback proxy also looks local.

The trainer uses the process CPU affinity when available. Auto subtracts one logical CPU and the local race allowance, capped at half of available CPUs. The trainer's `--threads` override takes precedence. Live self-play picks up the new limit between batches without rebuilding its searches. Macro search uses up to half that limit, capped at ten. Replay, program search, background jobs and evaluation can overlap. These are per-operation limits, not CPU affinity or hard process quotas.

On 12 cores with 24 logical CPUs, leave Race on Auto and omit trainer `--threads` to start with six race workers and 17 trainer threads per main operation when both run. Pausing Race lets the trainer use 23. Compare attempts/s, training steps/s and held-out results at equal wall time before overriding these defaults.
