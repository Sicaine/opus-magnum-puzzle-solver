#!/usr/bin/env python3
"""Look at a running training from a terminal (or give an agent easy access). Standard library only.

    tools/trainctl.py status                     one screen: progress, speed, where the time goes
    tools/trainctl.py json                       the same data as raw JSON (GET /api/train/summary)
    tools/trainctl.py metrics KEY[,KEY] [POINTS] a learning curve (no KEY: list the series)
    tools/trainctl.py log [N]                    end of the change log
    tools/trainctl.py control '{"action":"start"}'   POST /api/train/control
    tools/trainctl.py set selfplay.lookaheads=32 change a setting
"""
import argparse
import json
import sys
import time
import urllib.parse
import urllib.request


def call(base, path, body=None):
    req = urllib.request.Request(base + path, data=None if body is None else json.dumps(body).encode(), headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=10) as r:
        return json.loads(r.read())


def num(x):
    return "-" if x is None else f"{x:.4g}"


def status(s):
    tr = s["trainer"]
    print(f"{s['run']} ({s['name']})  stage {s['stage']}  desired {s['status']}  trainer {tr['status']} ({'connected' if tr['connected'] else 'NOT CONNECTED'})  step {int(s['step'])}")
    tp = s.get("throughput") or {}
    print("speed   " + "  ".join(f"{k.replace('_per_s', '')} {v:,.1f}/s" for k, v in tp.items() if v))
    print("replay  " + "  ".join(f"{k} {v:,}" if isinstance(v, int) else f"{k} {v}" for k, v in (s.get("data") or {}).items()))
    for g in s.get("gpus") or []:
        print(f"gpu {g.get('index')}   util {g.get('util')} %  mem {g.get('memUsed', 0) / 2**30:.1f} GiB  {g.get('temp')} C  {g.get('powerW')} W")
    d = s.get("diag") or {}
    if d:
        print(f"learner {d.get('learner_state')}  {d.get('seconds_since_step')} s since last step  crashes {d.get('crashes') or 'none'}  batch {d.get('batch')}  RSS {d.get('rss_gb')} GB")
        print("time    " + "  ".join(f"{k} {v:.0%}" for k, v in (d.get("phase_share") or {}).items()))
        e = d.get("episodes") or {}
        for k in ("generated", "leaderboard"):
            if e.get(k):
                print(f"{k:11s} {json.dumps({a: b for a, b in e[k].items() if a != 'failures'})}")
                for why, n in e[k]["failures"]:
                    print(f"            {n:5d} × {why}")
        if e.get("generated_by_difficulty"):
            print("difficulty  " + "  ".join(f"{k}:{v['solved']:.0%}({v['n']})" for k, v in e["generated_by_difficulty"].items()))
        if e.get("generated_by_family"):
            print("family      " + "  ".join(f"{k}:{v['solved']:.0%}({v['n']})" for k, v in e["generated_by_family"].items()))
    print(f"{'metric':26s}{'now':>12s}{'5 min ago':>12s}{'1 h ago':>12s}")
    for k, v in sorted(s["metrics"].items()):
        print(f"{k:26s}{num(v['last']):>12s}{num(v['5m_ago']):>12s}{num(v['1h_ago']):>12s}")
    if s["evals"]:
        print(f"{'checkpoint':12s}{'step':>8s} {'stage':10s}{'generated':>10s}{'leaderb.':>10s}{'classical':>10s}{'sampled':>8s}{'solver l.':>10s}{'scored':>8s}{'attempts':>10s}{'scored at.':>11s}{'gap class.':>11s}{'gap record':>11s}")
        for e in s["evals"]:
            g, l = e["solved_generated"], e["solved_leaderboard"]
            att = f"{e['attempts_solved']}/{e['attempts']}" if e.get("attempts") else "-"
            att_s = f"{e['scored_attempts_solved']}/{e['scored_attempts']}" if e.get("scored_attempts") else "-"
            print(f"{e['checkpoint']:12s}{int(e['step']):>8d} {e['stage']:10s}{f'{g[0]}/{g[1]}':>10s}{f'{l[0]}/{l[1]}':>10s}{e['classical_solved']:>10d}{str(e.get('solved_sampled', '-')):>8s}{str(e.get('solved_solver_layouts', '-')):>10s}{str(e.get('solved_scored') or '-'):>8s}{att:>10s}{att_s:>11s}{num(e['median_gap_classical']):>11s}{num(e['median_gap_record']):>11s}")
    for t in s["tests"][-5:]:
        print(f"{t['id']}: {t['checkpoint']} on {t['label']}: {t['status']} {t['done']}/{t['total']} {t['message']}")
    if s["restart_pending"]:
        print("restart pending:", ", ".join(s["restart_pending"]))
    for l in s["log"][-6:]:
        print(time.strftime("%H:%M:%S", time.localtime(l["t"])), l["kind"], l["msg"][:150])


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--server", default="http://127.0.0.1:8765")
    p.add_argument("--run", default=None)
    p.add_argument("cmd", nargs="?", default="status")
    p.add_argument("args", nargs="*")
    a = p.parse_args()
    run = "&run=" + urllib.parse.quote(a.run) if a.run else ""
    if a.cmd == "status":
        status(call(a.server, f"/api/train/summary?log=20{run}"))
    elif a.cmd == "json":
        print(json.dumps(call(a.server, f"/api/train/summary?log=50{run}"), indent=1))
    elif a.cmd == "metrics":
        if not a.args:
            print("\n".join(call(a.server, f"/api/train/metrics?x=1{run}")["keys"]))
            return
        pts = a.args[1] if len(a.args) > 1 else "20"
        for k, v in call(a.server, f"/api/train/metrics?keys={a.args[0]}&points={pts}{run}")["series"].items():
            print(k)
            print("  " + "  ".join(f"{int(s)}:{x:.3g}" for s, _, x in v))
    elif a.cmd == "log":
        n = a.args[0] if a.args else "40"
        for l in call(a.server, f"/api/train/summary?log={n}{run}")["log"]:
            print(time.strftime("%H:%M:%S", time.localtime(l["t"])), l["kind"], l["msg"])
    elif a.cmd == "control":
        print(call(a.server, "/api/train/control", json.loads(a.args[0])))
    elif a.cmd == "set":
        ch = {}
        for kv in a.args:
            k, v = kv.split("=", 1)
            g, key = k.split(".", 1)
            try:
                v = json.loads(v)
            except ValueError:
                pass
            ch.setdefault(g, {})[key] = v
        print(call(a.server, "/api/train/control", {"action": "settings", "settings": ch, **({"run": a.run} if a.run else {})}))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
