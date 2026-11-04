#!/usr/bin/env bash
# Start the web UI/server (0.0.0.0:8765) and the trainer together. Ctrl-C stops both cleanly:
# the trainer saves a checkpoint, the server saves its results and training state.
#
#   ./start.sh                         # server + trainer (profile 2x4090)
#   ./start.sh --no-trainer            # only the server / web UI
#   PORT=9000 ./start.sh --profile cpu-smoke     # other arguments go to the trainer
#
# Everything comes from local-sim/ (see local-sim/env.sh); run local-sim/scripts/setup-gpu-box.sh once first.
set -euo pipefail
set -m   # background jobs get their own process groups, so Ctrl-C reaches this script and we forward it

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LS="$ROOT/local-sim"
# shellcheck disable=SC1091
source "$LS/env.sh"
HOST="${HOST:-0.0.0.0}"
PORT="${PORT:-8765}"

TRAINER=1
ARGS=()
for a in "$@"; do
  if [ "$a" = "--no-trainer" ]; then TRAINER=0; else ARGS+=("$a"); fi
done
# default trainer arguments unless given
[[ " ${ARGS[*]-} " == *" --profile "* ]] || ARGS+=(--profile 2x4090)
[[ " ${ARGS[*]-} " == *" --leaderboard-repo "* ]] || { [ -d "$OML_DATA/om-leaderboard" ] && ARGS+=(--leaderboard-repo "$OML_DATA/om-leaderboard"); }

command -v cargo >/dev/null || { echo "Rust toolchain not found in $CARGO_HOME: run local-sim/scripts/setup-gpu-box.sh first"; exit 1; }
echo "== building (only what changed)"
(cd "$LS" && cargo build --release -q)
if [ "$TRAINER" = 1 ] && ! python -c "import om" 2>/dev/null; then bash "$LS/scripts/build-om.sh"; fi

SERVER_PID="" TRAINER_PID=""
stopping=0
stop_all() {
  [ "$stopping" = 1 ] && return; stopping=1
  echo; echo "== stopping (trainer saves a checkpoint first)…"
  if [ -n "$TRAINER_PID" ] && kill -0 "$TRAINER_PID" 2>/dev/null; then
    kill -INT "$TRAINER_PID" 2>/dev/null || true
    for _ in $(seq 120); do kill -0 "$TRAINER_PID" 2>/dev/null || break; sleep 0.5; done
    kill -TERM "$TRAINER_PID" 2>/dev/null || true
  fi
  if [ -n "$SERVER_PID" ] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill -INT "$SERVER_PID" 2>/dev/null || true
    for _ in $(seq 40); do kill -0 "$SERVER_PID" 2>/dev/null || break; sleep 0.25; done
    kill -KILL "$SERVER_PID" 2>/dev/null || true
  fi
  echo "== stopped"
}
trap 'stop_all; exit 130' INT TERM
trap 'stop_all' EXIT

echo "== server on $HOST:$PORT"
(cd "$LS" && exec ./target/release/opus-lab serve --host "$HOST" --port "$PORT") &
SERVER_PID=$!
for _ in $(seq 120); do curl -sf "http://127.0.0.1:$PORT/api/train/state" >/dev/null 2>&1 && break; kill -0 "$SERVER_PID" 2>/dev/null || { echo "server failed to start"; exit 1; }; sleep 0.5; done
IP="$(hostname -I 2>/dev/null | awk '{print $1}')"
echo "== web UI: http://${IP:-localhost}:$PORT  (training: http://${IP:-localhost}:$PORT/#training)"

if [ "$TRAINER" = 1 ]; then
  echo "== trainer: python -m oml.train --server http://127.0.0.1:$PORT ${ARGS[*]}"
  (cd "$LS/trainer" && exec python -m oml.train --server "http://127.0.0.1:$PORT" "${ARGS[@]}") &
  TRAINER_PID=$!
fi
echo "== running; press Ctrl-C to stop everything"
# if either process ends on its own, stop the other one too
while true; do
  kill -0 "$SERVER_PID" 2>/dev/null || { echo "server exited"; break; }
  if [ -n "$TRAINER_PID" ] && ! kill -0 "$TRAINER_PID" 2>/dev/null; then echo "trainer exited"; break; fi
  sleep 1
done
