#!/usr/bin/env bash
# Start the web UI/server (0.0.0.0:8765) and the trainer together. Running it again restarts them: the
# previous instance of this checkout is found and stopped first (trainer saves a checkpoint, server
# saves its results and training state). Ctrl-C stops both the same way.
#
#   ./start.sh                         # (re)start server + trainer (profile 2x4090), logs to this terminal
#   ./start.sh --detach                # same, in the background: survives closing the terminal
#   ./start.sh --no-trainer            # only the server / web UI
#   ./start.sh --stop                  # stop whatever is running
#   ./start.sh --status                # what is running, and how training is going
#   PORT=9000 ./start.sh --profile cpu-smoke     # other arguments go to the trainer
#
# Output goes to local-sim/logs/{server,trainer}.log; the previous run's logs are kept as *.1.log.
# Everything comes from local-sim/ (see local-sim/env.sh); run local-sim/scripts/setup-gpu-box.sh once first.
set -euo pipefail
set -m   # background jobs get their own process groups, so Ctrl-C reaches this script and we forward it

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
LS="$ROOT/local-sim"
# shellcheck disable=SC1091
source "$LS/env.sh"
HOST="${HOST:-0.0.0.0}"
PORT="${PORT:-8765}"
LOGS="$LS/logs"
# messages must never stop the shutdown: the terminal or pipe we print to may already be gone
trap '' PIPE
say() { echo "$@" 2>/dev/null || true; }
TRAINER_GRACE=120   # seconds for the trainer to finish its step and write a checkpoint
SERVER_GRACE=10

# This checkout's processes, found by what they are, not by a name pattern: the server by its binary,
# the trainer by module and working directory, other start.sh instances by the resolved script path.
# Runs in the main shell (no forks during the /proc walk), so it never sees itself.
find_ours() {
  SUPERVISORS=() TRAINERS=() SERVERS=()
  local d p cwd exe argv
  for d in /proc/[0-9]*; do
    p="${d#/proc/}"
    [ "$p" != "$$" ] || continue
    mapfile -d '' -t argv 2>/dev/null <"$d/cmdline" || continue
    case "${argv[*]:-}" in
      *oml.train*)
        [ "${argv[1]:-}" = "-m" ] && [ "${argv[2]:-}" = "oml.train" ] || continue
        cwd="$(readlink "$d/cwd" 2>/dev/null)" || continue
        [ "$cwd" = "$LS/trainer" ] && TRAINERS+=("$p") ;;
      *opus-lab*serve*)
        exe="$(readlink "$d/exe" 2>/dev/null)" || continue
        [ "${exe% (deleted)}" = "$LS/target/release/opus-lab" ] && [ "${argv[1]:-}" = "serve" ] && SERVERS+=("$p") ;;
      *start.sh*)
        [ "${argv[0]##*/}" = "bash" ] || continue
        cwd="$(readlink "$d/cwd" 2>/dev/null)" || continue
        case "${argv[1]:-}" in /*) exe="${argv[1]}" ;; *) exe="$cwd/${argv[1]:-}" ;; esac
        [ "$(realpath -m "$exe")" = "$ROOT/start.sh" ] && SUPERVISORS+=("$p") ;;
    esac
  done
  return 0
}

alive() { local p; for p in "$@"; do [ -d "/proc/$p" ] && [ "$(awk '{print $3}' "/proc/$p/stat" 2>/dev/null || echo Z)" != "Z" ] && return 0; done; return 1; }
# wait_gone SECONDS PID... -> 0 when all are gone
wait_gone() { local n=$(($1 * 4)); shift; while [ "$n" -gt 0 ]; do alive "$@" || return 0; sleep 0.25; n=$((n - 1)); done; ! alive "$@"; }

stop_trainer() {
  [ "$#" -gt 0 ] && alive "$@" || return 0
  say "== stopping trainer ($*): it saves a checkpoint first"
  kill -INT "$@" 2>/dev/null || true
  wait_gone "$TRAINER_GRACE" "$@" && return 0
  say "== trainer still running after ${TRAINER_GRACE}s: SIGTERM"
  kill -TERM "$@" 2>/dev/null || true
  wait_gone 15 "$@" && return 0
  say "== trainer did not stop: SIGKILL (last checkpoint is the most recent periodic one)"
  kill -KILL "$@" 2>/dev/null || true
  wait_gone 5 "$@" || true
}
stop_server() {
  [ "$#" -gt 0 ] && alive "$@" || return 0
  say "== stopping server ($*)"
  kill -INT "$@" 2>/dev/null || true   # SIGINT is the one that saves; open browser tabs can delay its exit
  wait_gone "$SERVER_GRACE" "$@" && return 0
  kill -KILL "$@" 2>/dev/null || true
  wait_gone 5 "$@" || true
}
stop_previous() {
  find_ours
  if [ "${#SUPERVISORS[@]}" -gt 0 ]; then
    say "== stopping previous start.sh (${SUPERVISORS[*]})"
    kill -TERM "${SUPERVISORS[@]}" 2>/dev/null || true
    wait_gone $((TRAINER_GRACE + 45)) "${SUPERVISORS[@]}" || kill -KILL "${SUPERVISORS[@]}" 2>/dev/null || true
    find_ours
  fi
  # orphans: started by hand, or their start.sh was killed. The trainer goes first so its last check-in lands.
  stop_trainer ${TRAINERS[@]+"${TRAINERS[@]}"}
  stop_server ${SERVERS[@]+"${SERVERS[@]}"}
}

TRAINER=1 DETACH=0 ACTION=start
ARGS=()
for a in "$@"; do
  case "$a" in
    --no-trainer) TRAINER=0 ;;
    --detach) DETACH=1 ;;
    --stop) ACTION=stop ;;
    --status) ACTION=status ;;
    --supervise) ACTION=supervise ;;   # internal: the detached instance, after the restart was prepared
    *) ARGS+=("$a") ;;
  esac
done

case "$ACTION" in
  stop) stop_previous; say "== stopped"; exit 0 ;;
  status)
    find_ours
    echo "start.sh: ${SUPERVISORS[*]:-none}   trainer: ${TRAINERS[*]:-none}   server: ${SERVERS[*]:-none}"
    python3 "$LS/tools/trainctl.py" --server "http://127.0.0.1:$PORT" status 2>/dev/null || echo "server not answering on port $PORT"
    exit 0 ;;
esac

if [ "$ACTION" = start ]; then
  command -v cargo >/dev/null || { echo "Rust toolchain not found in $CARGO_HOME: run local-sim/scripts/setup-gpu-box.sh first"; exit 1; }
  # build before stopping: a compile error must not take down what is running
  say "== building (only what changed)"
  (cd "$LS" && cargo build --release -q)
  if [ "$TRAINER" = 1 ] && ! python -c 'import json, om; assert json.loads(om.constants()).get("trainer_flow") == 10' 2>/dev/null; then bash "$LS/scripts/build-om.sh"; fi
  stop_previous
  if curl -sf -m 2 "http://127.0.0.1:$PORT/api/info" >/dev/null 2>&1; then
    echo "port $PORT is answering but no opus-lab server of this checkout was found: is another copy running?"; exit 1
  fi
  mkdir -p "$LOGS"
  for f in server trainer; do [ -s "$LOGS/$f.log" ] && mv -f "$LOGS/$f.log" "$LOGS/$f.1.log"; : >"$LOGS/$f.log"; done
  if [ "$DETACH" = 1 ]; then
    keep=(); [ "$TRAINER" = 1 ] || keep+=(--no-trainer)
    setsid nohup bash "$ROOT/start.sh" --supervise ${keep[@]+"${keep[@]}"} ${ARGS[@]+"${ARGS[@]}"} </dev/null >>"$LOGS/start.log" 2>&1 &
    for _ in $(seq 120); do curl -sf -m 2 "http://127.0.0.1:$PORT/api/info" >/dev/null 2>&1 && break; sleep 0.5; done
    say "== detached. web UI: http://$(hostname -I 2>/dev/null | awk '{print $1}'):$PORT   logs: $LOGS   stop: ./start.sh --stop"
    exit 0
  fi
fi

# default trainer arguments unless given
[[ " ${ARGS[*]-} " == *" --profile "* ]] || ARGS+=(--profile 2x4090)
[[ " ${ARGS[*]-} " == *" --leaderboard-repo "* ]] || { [ -d "$OML_DATA/om-leaderboard" ] && ARGS+=(--leaderboard-repo "$OML_DATA/om-leaderboard"); }
export PYTHONUNBUFFERED=1

SERVER_PID="" TRAINER_PID="" TAIL_PID=""
stopping=0
stop_all() {
  [ "$stopping" = 1 ] && return; stopping=1
  say; say "== stopping (trainer saves a checkpoint first)…"
  [ -n "$TRAINER_PID" ] && stop_trainer "$TRAINER_PID"
  [ -n "$SERVER_PID" ] && stop_server "$SERVER_PID"
  [ -n "$TAIL_PID" ] && kill "$TAIL_PID" 2>/dev/null
  say "== stopped"
}
trap 'stop_all; exit 130' INT TERM HUP
trap 'stop_all' EXIT

# the processes write to files, never to this terminal: closing it cannot break them mid-checkpoint
if [ "$ACTION" = start ]; then tail -q -n0 -F "$LOGS/server.log" "$LOGS/trainer.log" 2>/dev/null & TAIL_PID=$!; fi

say "== server on $HOST:$PORT"
(cd "$LS" && exec ./target/release/opus-lab serve --host "$HOST" --port "$PORT" >>"$LOGS/server.log" 2>&1) &
SERVER_PID=$!
for _ in $(seq 120); do curl -sf -m 2 "http://127.0.0.1:$PORT/api/train/state" >/dev/null 2>&1 && break; kill -0 "$SERVER_PID" 2>/dev/null || { echo "server failed to start (see $LOGS/server.log)"; exit 1; }; sleep 0.5; done
IP="$(hostname -I 2>/dev/null | awk '{print $1}')"
say "== web UI: http://${IP:-localhost}:$PORT  (training: http://${IP:-localhost}:$PORT/#training)"

start_trainer() {
  say "== trainer: python -m oml.train --server http://127.0.0.1:$PORT ${ARGS[*]}"
  (cd "$LS/trainer" && exec python -m oml.train --server "http://127.0.0.1:$PORT" "${ARGS[@]}" >>"$LOGS/trainer.log" 2>&1) &
  TRAINER_PID=$!
}
if [ "$TRAINER" = 1 ]; then
  start_trainer
fi
say "== running; press Ctrl-C to stop everything"
# if the server ends, or the trainer stops for good, stop the other one too
RESTARTS=0
while true; do
  kill -0 "$SERVER_PID" 2>/dev/null || { echo "server exited"; break; }
  if [ -n "$TRAINER_PID" ] && ! kill -0 "$TRAINER_PID" 2>/dev/null; then
    code=0; wait "$TRAINER_PID" || code=$?
    RESTARTS=$((RESTARTS + 1))
    # a crash or the trainer's watchdog: the server and web UI stay up, and training resumes from its last checkpoint
    if [ "$code" != 0 ] && [ "$RESTARTS" -le 5 ]; then say "== trainer exited with $code, restart $RESTARTS of 5"; sleep 10; start_trainer; continue; fi
    echo "trainer exited"; break
  fi
  sleep 1
done
