#!/usr/bin/env python3
"""Simulated trainer for the Training tab.

Speaks the same check-in protocol as the real trainer (docs/TRAINER_PROTOCOL.md) and produces
plausible behaviour, so the whole tab can be developed and tested without GPUs:

    python3 tools/fake-trainer.py --server http://127.0.0.1:8080 --speed 20

--speed multiplies simulated time (20 = twenty training seconds per real second).
Nothing here trains a model; every number it reports is synthetic and labelled as simulated.
"""
import argparse, json, math, random, time, urllib.request

ap = argparse.ArgumentParser()
ap.add_argument("--server", default="http://127.0.0.1:8080")
ap.add_argument("--speed", type=float, default=20.0)
ap.add_argument("--interval", type=float, default=2.0)
args = ap.parse_args()
rng = random.Random(7)


def call(path, body=None):
    req = urllib.request.Request(args.server + path, data=json.dumps(body).encode() if body is not None else None,
                                 headers={"content-type": "application/json"}, method="POST" if body is not None else "GET")
    with urllib.request.urlopen(req, timeout=10) as r:
        return json.loads(r.read())


class Sim:
    """State of one simulated run."""
    def __init__(self, run, stage="imitation", step=0.0, sp_step=0.0, ck=0):
        self.run, self.stage, self.step, self.sp_step, self.ck = run, stage, step, sp_step, ck
        self.settings, self.version, self.restarts_seen = {}, 0, 0
        self.finished_imitation = False
        self.next_ckpt = 0.0
        self.data = {"leaderboard": 18432, "solver": 9120, "hindsight": 250000}

    def snapshot(self):
        return {"stage": self.stage, "step": self.step, "sp_step": self.sp_step, "ck": self.ck, "data": dict(self.data), "fin": self.finished_imitation}


snapshots = {}   # (run, checkpoint) -> Sim snapshot, so branches resume from the right point
sim = None
puzzles = []     # (id, name, record) of supported leaderboard puzzles, for evaluations
last_sample = 0.0
status = "idle"


def S(group, key, default):
    return float(sim.settings.get(group, {}).get(key, default)) if isinstance(sim.settings.get(group, {}).get(key, default), (int, float)) else sim.settings.get(group, {}).get(key, default)


def gpu_list(running):
    inf = [int(x) for x in str(S("common", "inference_gpus", "0")).replace(" ", "").split(",") if x.isdigit()]
    out = []
    for i in range(2):
        role = "inference" if i in inf else "training"
        busy = running and (sim.stage == "selfplay" or role == "training")
        util = (rng.uniform(88, 97) if role == "inference" else rng.uniform(70, 85)) if busy else rng.uniform(0, 3)
        out.append({"index": i, "name": "NVIDIA GeForce RTX 4090 (simulated)", "role": role, "util": round(util, 1),
                    "memUsed": (rng.uniform(6, 9) if busy else 1.1) * 2**30, "memTotal": 24 * 2**30,
                    "temp": round(38 + util * 0.4 + rng.uniform(-1, 1), 1), "powerW": round(30 + util * 3.9, 0), "powerLimitW": 450})
    return out


def advance(dt):
    """Advance the simulated training by dt seconds (already multiplied by --speed)."""
    global last_sample
    rep = {"metrics": {}}
    lr = S(sim.stage, "lr", 3e-4)
    if sim.stage == "imitation":
        batch = S("imitation", "batch", 2048)
        sps = 9.0 * math.sqrt(2048.0 / batch)
        sim.step += sps * dt
        k = 40000.0 * (3e-4 / lr) ** 0.7
        unstable = max(0.0, math.log10(lr / 2e-3)) if lr > 2e-3 else 0.0
        mix = [S("imitation", "mix_leaderboard", .4), S("imitation", "mix_solver", .3), S("imitation", "mix_hindsight", .3)]
        tot = sum(mix) or 1.0
        acc_max = 0.52 + 0.16 * mix[0] / tot + 0.08 * mix[2] / tot
        x = 1 - math.exp(-sim.step / k)
        noise = lambda a: rng.gauss(0, a * (1 + 4 * unstable))
        acc = max(0.05, min(0.97, acc_max * x - 0.05 * unstable + noise(0.004)))
        rep["metrics"] = {"policy_loss": 0.9 + 1.4 * (1 - x) + abs(noise(0.02)) + unstable * 0.4, "value_loss": 0.08 + 0.35 * (1 - x) + abs(noise(0.005)),
                          "accuracy": acc, "heldout_accuracy": max(0.05, acc - 0.04 - 0.03 * (mix[2] / tot) + noise(0.004)),
                          "value_error": 0.12 + 0.25 * (1 - x) + abs(noise(0.004))}
        target = S("imitation", "target_accuracy", 0.6)
        rep["stage_progress"] = min(1.0, max(sim.step / S("imitation", "max_steps", 200000), acc / target))
        if acc >= target and not sim.finished_imitation:
            sim.finished_imitation = True
            rep["stage_finished"] = "imitation"
            rep["message"] = f"imitation reached accuracy {acc:.3f} ≥ {target}"
        tp = {"train_steps_per_s": sps, "samples_consumed_per_s": sps * batch}
        every = 20000.0
    else:
        look = S("selfplay", "lookaheads", 16)
        n_inf = len([x for x in str(S("common", "inference_gpus", "0")).split(",") if x.strip().isdigit()]) or 1
        evals = 70000.0 * n_inf * (1.0 if "small" in str(S("common", "model", "small")) else 0.3)
        attempts = evals / (50.0 * look)
        sps = 4.0
        sim.step += sps * dt
        sim.sp_step += sps * dt
        k = 60000.0 * (2e-4 / lr) ** 0.6 / math.sqrt(look / 16.0)
        x = 1 - math.exp(-sim.sp_step / k)
        rep["metrics"] = {"policy_loss": 0.8 + 0.4 * (1 - x) + abs(rng.gauss(0, .02)), "value_loss": 0.06 + 0.1 * (1 - x) + abs(rng.gauss(0, .004)),
                          "gap_vs_classical": 0.25 - 0.33 * x + rng.gauss(0, .006), "solve_rate": 0.55 + 0.35 * x + rng.gauss(0, .006),
                          "mean_reward": -0.5 + 0.8 * x + rng.gauss(0, .03)}
        rep["stage_progress"] = min(1.0, sim.sp_step / 400000.0)
        tp = {"evals_per_s": evals * rng.uniform(.95, 1.03), "attempts_per_s": attempts, "train_steps_per_s": sps,
              "samples_produced_per_s": attempts * 50, "samples_consumed_per_s": sps * 2048}
        every = S("selfplay", "checkpoint_every", 2000)
    if S("jobs", "hindsight_job", True):
        tp["hindsight_per_s"] = 3200.0 * rng.uniform(.9, 1.1)
        sim.data["hindsight"] += int(tp["hindsight_per_s"] * dt)
    if sim.stage == "selfplay":
        sim.data["solver"] += int(tp["attempts_per_s"] * dt * 0.05)
    rep["throughput"] = tp
    rep["data"] = dict(sim.data, curriculum=[S("selfplay", "difficulty_min", 2), S("selfplay", "difficulty_max", 12)], replay_fill=min(1.0, sim.step / 50000.0))
    # checkpoints and evaluations
    if sim.step >= sim.next_ckpt + every:
        sim.next_ckpt = sim.step
        sim.ck += 1
        cid = f"ckpt-{sim.ck:04d}"
        snapshots[(sim.run, cid)] = sim.snapshot()
        rep["checkpoint"] = {"id": cid, "step": sim.step, "stage": sim.stage, "metrics": {k: round(v, 4) for k, v in rep["metrics"].items()}}
        if S("jobs", "eval_job", True) and puzzles:
            q = (rep["metrics"].get("accuracy", 0.6) - 0.3) if sim.stage == "imitation" else (0.3 - rep["metrics"]["gap_vs_classical"])
            rows = []
            for pid, name, record in puzzles[:12]:
                classical = round(record * rng.uniform(1.15, 1.6))
                solved = rng.random() < min(0.95, 0.35 + q)
                neural = round(classical * (1.25 - q + rng.gauss(0, 0.05))) if solved else None
                rows.append({"pid": pid, "name": name, "neural": neural, "classical": classical, "record": record})
            got = [r for r in rows if r["neural"]]
            gaps_c = sorted((r["neural"] - r["classical"]) / r["classical"] for r in got)
            gaps_r = sorted((r["neural"] - r["record"]) / r["record"] for r in got)
            med = lambda v: v[len(v) // 2] if v else None
            rep["eval"] = {"checkpoint": cid, "solve_rate": len(got) / len(rows), "median_gap_classical": med(gaps_c), "median_gap_record": med(gaps_r), "puzzles": rows, "simulated": True}
    # a sample episode: a real solution from the Race tab, annotated with simulated predictions
    if time.time() - last_sample > 20:
        last_sample = time.time()
        try:
            st = call("/api/state")
            for rid, r in st.get("runners", {}).items():
                if r.get("best"):
                    sol = r["best"]["sol"]
                    conf = min(0.95, 0.35 + (rep["metrics"].get("accuracy") or (0.6 + 0.2 * (1 - rep["metrics"].get("gap_vs_classical", 0.2)))))
                    steps = []
                    for c in sol["arms"][0]["tape"]:
                        others = rng.sample([x for x in "adqefrws" if x != c], 2)
                        p1 = max(0.2, min(0.97, rng.gauss(conf, 0.12)))
                        p2 = (1 - p1) * rng.uniform(0.5, 0.8)
                        steps.append({"top": [[c, p1], [others[0], p2], [others[1], (1 - p1 - p2) * 0.7]], "value": rng.gauss(-0.1, 0.2)})
                    rep["sample"] = {"pid": st["pid"], "runner": rid, "solution": sol, "steps": steps, "note": "simulated predictions on a real solution"}
                    break
        except Exception as e:
            print("sample:", e)
    return rep


def main():
    global sim, puzzles, status
    try:
        info = call("/api/info")
        puzzles = [(p["id"], p["name"], p["lb"]["record"]["sum"]) for p in info["sets"].get("lb", []) if p.get("supported") and p.get("lb") and p["lb"].get("record")]
    except Exception as e:
        print("could not read puzzles:", e)
    desired = {}
    last = time.time()
    print(f"fake trainer → {args.server} (speed ×{args.speed}); Ctrl-C to stop")
    while True:
        now = time.time(); dt = (now - last) * args.speed; last = now
        rep = {"trainer": {"name": "fake-trainer (simulated)", "version": "0", "host": "localhost"}, "status": status}
        if sim:
            sim.settings = desired.get("settings", sim.settings)
            running = desired.get("status") == "running"
            status = "running" if running else desired.get("status", "paused")
            rep.update({"run": sim.run, "stage": sim.stage, "status": status, "step": sim.step})
            if running:
                rep.update(advance(dt))
            # restart handling: apply restart-only settings now
            if desired.get("restart_pending") or desired.get("restart_requested", 0) > sim.restarts_seen:
                sim.restarts_seen = desired.get("restart_requested", 0)
                rep["restarted"] = True
                rep["message"] = f"stage {sim.stage} restarted with the new settings"
            rep["gpus"] = gpu_list(running)
            rep["system"] = {"actors": 6, "replayFill": min(1.0, sim.step / 50000.0), "simulated": True}
        try:
            desired = call("/api/train/report", rep)
        except Exception as e:
            print("server unreachable:", e); time.sleep(args.interval); continue
        run = desired.get("run")
        if run and (sim is None or sim.run != run):
            parent = desired.get("parent")
            snap = snapshots.get((parent["run"], parent["checkpoint"])) if parent else None
            sim = Sim(run)
            if snap:
                sim.stage, sim.step, sim.sp_step, sim.ck, sim.data, sim.finished_imitation = snap["stage"], snap["step"], snap["sp_step"], 0, snap["data"], snap["fin"]
                sim.next_ckpt = sim.step
            sim.settings = desired.get("settings", {})
            sim.restarts_seen = desired.get("restart_requested", 0)
            print("now on", run, "(branched from %s)" % parent if parent else "")
        if sim and desired.get("stage") and desired["stage"] != sim.stage:
            print("stage", sim.stage, "→", desired["stage"])
            sim.stage = desired["stage"]
        time.sleep(args.interval)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
