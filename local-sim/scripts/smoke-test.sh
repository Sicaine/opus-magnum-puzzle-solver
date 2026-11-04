#!/usr/bin/env bash
# Quick end-to-end check of the training stack (about 2 minutes): imports, the Rust environment,
# one imitation + self-play cycle with a tiny model on every available device, and a check-in
# against a throwaway server. Exits non-zero on failure.
set -euo pipefail
LS="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck disable=SC1091
source "$LS/env.sh"
PYB="$OML_VENV/bin/python"
DATA="$OML_DATA"
OUT="$(mktemp -d "$OML_ROOT/.cache/smoke.XXXXXX")"
trap 'kill ${SRV:-0} 2>/dev/null || true; rm -rf "$OUT"' EXIT

echo "-- om extension and network"
(cd "$LS/trainer" && "$PYB" - <<'PY'
import json, time, numpy as np, torch, om
from oml.model import Net, n_params
C = json.loads(om.constants())
lib = om.Library(); lib.add_generated(1, 24)
rep = om.Replay(100000)
print("hindsight", rep.add_hindsight(lib, 100, 1, 4, 64, []))
s = rep.sample(256, 160, 1, True, 4)
for dev in ["cpu"] + [f"cuda:{i}" for i in range(torch.cuda.device_count())]:
    for size in ["tiny", "small (7M)"]:
        net = Net(C["slot_vocab"], C["n_act"], size).to(dev)
        from oml.data import batch_tensors
        from oml.model import losses
        b = batch_tensors(s, 160, C["n_slots"], C["n_act"], torch.device(dev))
        opt = torch.optim.AdamW(net.parameters(), 1e-3)
        t = time.time()
        for _ in range(5):
            with torch.autocast(torch.device(dev).type, dtype=torch.bfloat16, enabled=dev.startswith("cuda")):
                lg, v = net(b["toks"], b["pos"], b["ntok"], b["mask"])
            loss = losses(lg, v, b["policy"], b["value"])[0]
            opt.zero_grad(); loss.backward(); opt.step()
        if dev.startswith("cuda"): torch.cuda.synchronize()
        print(f"{dev:7s} {size:12s} {n_params(net)/1e6:5.2f}M params  loss {loss.item():.3f}  {(time.time()-t)/5*1000:.0f} ms/step (batch 256)")
PY
)

echo "-- server check-in + training loop (tiny model, 90 s)"
PORT=$((20000 + RANDOM % 20000))
(cd "$OUT" && exec "$LS/target/release/opus-lab" serve --port "$PORT" >"$OUT/server.log" 2>&1) & SRV=$!
for _ in $(seq 60); do curl -sf "localhost:$PORT/api/train/state" >/dev/null && break; sleep 0.5; done
# the Race tab's classical solvers would compete for the CPU: pause them
curl -sf -XPOST "localhost:$PORT/api/control" -H 'content-type: application/json' -d '{"running":false}' >/dev/null || true
curl -sf -XPOST "localhost:$PORT/api/train/control" -H 'content-type: application/json' \
  -d '{"action":"settings","run":"run-1","settings":{"common":{"model":"tiny (CPU test)"},"imitation":{"batch":128,"max_steps":1000},"selfplay":{"checkpoint_every":100,"lookaheads":8}}}' >/dev/null
curl -sf -XPOST "localhost:$PORT/api/train/control" -H 'content-type: application/json' -d '{"action":"start","run":"run-1"}' >/dev/null
LB=()
[ -d "$DATA/om-leaderboard" ] && LB=(--leaderboard-repo "$DATA/om-leaderboard")
(cd "$LS/trainer" && "$PYB" -m oml.train --server "http://localhost:$PORT" --profile cpu-smoke "${LB[@]}" --out "$OUT/runs" --duration 90 --report-every 1) | tail -8
curl -sf "localhost:$PORT/api/train/state" | "$PYB" -c '
import json, sys
d = json.load(sys.stdin); r = d["runs"][0]
print("server sees: trainer", d["trainer"].get("connected"), "| step", r["step"], "| stage", r["stage"], "| checkpoints", len(r["checkpoints"]), "| metrics", len(r["metrics"]))
assert r["step"] > 0 and r["checkpoints"], "trainer did not report progress"
print("SMOKE TEST PASSED")'
