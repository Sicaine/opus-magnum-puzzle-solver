"""Recheck every export_orbit winner with an independent omsim binary."""
import argparse
import json
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("directory", type=Path)
parser.add_argument("--omsim", default="omsim")
args = parser.parse_args()
rows = json.loads((args.directory / "results.json").read_text())
if not rows:
    parser.error("no winners to verify")
for row in rows:
    stem = args.directory / row["stem"]
    metrics = ["cost", "cycles", "area"]
    output = subprocess.check_output(
        [args.omsim, "-p", str(stem) + ".puzzle",
         *[x for metric in metrics for x in ("-m", metric)], str(stem) + ".solution"], text=True)
    actual = dict(line.split(": ", 1) for line in output.splitlines())
    for metric in metrics:
        if int(actual[metric]) != row["score"][metric]:
            raise ValueError(f"{stem} {metric} mismatch: {actual} vs {row['score']}")
    print(row["puzzle"], actual)
print(f"Verified {len(rows)} winners")
