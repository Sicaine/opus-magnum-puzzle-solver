"""Interleave stock bench calls, retaining raw outputs for paired comparisons."""
from pathlib import Path
import random, re, subprocess, sys
root = Path(__file__).resolve().parents[1]
out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
ms = int(sys.argv[2]) if len(sys.argv)>2 else 200
solvers = sys.argv[3:] or ['orbit@12', 'evolution@7', 'evolution@6', 'orbit@11', 'orbit@10', 'orbit@9', 'orbit@8', 'orbit@7', 'orbit@6', 'orbit@5', 'orbit@4', 'orbit@3', 'orbit@2', 'orbit@1', 'planner@3', 'evolution@2', 'hybrid@1', 'nrpa@1']
rng = random.Random(42)
rows = {s:[] for s in solvers}
def summary():
    for s, vals in rows.items():
        pairs = [(a,b) for a,b in zip(rows[solvers[0]], vals) if a and b]
        print(s, sum(bool(v) for v in vals), '/', len(vals), solvers[0], 'wins/ties/losses',
              [sum((a>b)-(a<b)==i for a,b in pairs) for i in (-1,0,1)], flush=True)
for seed in [7, 37, 83, 'lb']:
    if seed == 'lb':
        summary()
        rows = {s:[] for s in solvers}
    for s in rng.sample(solvers,len(solvers)):
        cmd = [root/'target/release/opus-lab','bench','--solver',s,'--ms',str(ms),'--threads','3']
        cmd += ['--set','lb','--limit','48'] if seed == 'lb' else ['--seed',str(seed)]
        raw = subprocess.check_output(cmd,cwd=root,text=True)
        (out/f'{seed}-{s}.txt').write_text(raw)
        for line in raw.splitlines()[1:-1]:
            m = re.search(r' sum +([0-9]+)',line)
            rows[s].append(int(m[1]) if m else None)
        print(seed,raw.splitlines()[-1],flush=True)
summary()
