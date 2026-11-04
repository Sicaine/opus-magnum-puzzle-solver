#!/usr/bin/env python3
"""Build src/leaderboard.json from the community leaderboard (zlbb.faendir.com).

For every puzzle with a Sum (cost + cycles + area) record:
  - the record itself (/om/category/SUM/records)
  - the puzzle definition (/om/puzzle/<id>/file)
  - an estimate of when the record was set: the Last-Modified date of the record's GIF/video on
    files.mors.technology. The leaderboard's own git history was restarted on 2026-10-18 and its API
    has no timestamps. Files show a bulk re-upload around 2022-08-18/19, so older records read as
    "on or before" that date.
Output is sorted oldest record first.
"""
import base64, concurrent.futures as cf, email.utils, json, subprocess, sys, pathlib

API = 'https://zlbb.faendir.com'

def curl(args):
    return subprocess.run(['curl', '-sS', '-m', '40'] + args, capture_output=True, check=False)

def main(out):
    recs = json.loads(curl([f'{API}/om/category/SUM/records']).stdout)

    def one(r):
        pid = r['puzzle']['id']
        blob = curl([f'{API}/om/puzzle/{pid}/file']).stdout
        date = None
        if r.get('gif'):
            for line in curl(['-I', r['gif']]).stdout.decode(errors='replace').splitlines():
                if line.lower().startswith('last-modified:'):
                    date = email.utils.parsedate_to_datetime(line.split(':', 1)[1].strip()).date().isoformat()
        s = r['score']
        return {
            'id': pid, 'name': r['puzzle']['displayName'], 'group': r['puzzle']['group']['displayName'],
            'collection': r['puzzle']['group']['collection']['displayName'], 'type': r['puzzle']['type'],
            'date': date,
            'record': {'sum': s['cost'] + s['cycles'] + s['area'], 'cost': s['cost'], 'cycles': s['cycles'], 'area': s['area'],
                       'instructions': s.get('instructions'), 'text': r.get('smartFormattedScore'), 'gif': r.get('gif')},
            'file': base64.b64encode(blob).decode(),
        }

    with cf.ThreadPoolExecutor(12) as ex:
        rows = list(ex.map(one, recs))
    rows.sort(key=lambda x: (x['date'] or '9999', x['id']))
    pathlib.Path(out).write_text(json.dumps(rows, separators=(',', ':')))
    print(f'wrote {len(rows)} puzzles to {out}', file=sys.stderr)

if __name__ == '__main__':
    main(sys.argv[1] if len(sys.argv) > 1 else 'src/leaderboard.json')
