// Replays machines from a budget run in the JS engine and compares with the Rust simulator.
// usage: node tools/check-polymers.js runs/pipe-poly.jsonl
const path = require('path'), fs = require('fs');
const root = path.resolve(__dirname, '../..');
const OM = require(path.join(root, 'src/engine.js'));
const lb = Object.fromEntries(require(path.join(root, 'src/leaderboard.json')).map((x) => ['lb:' + x.id, x]));
let same = 0, differ = 0;
for (const line of fs.readFileSync(process.argv[2], 'utf8').split('\n')) {
  if (!line.trim().endsWith('}')) continue;
  const r = JSON.parse(line);
  if (!r.solution) continue;
  const b = Buffer.from(lb[r.pid].file, 'base64');
  const p = OM.parsePuzzleFile(b.buffer.slice(b.byteOffset, b.byteOffset + b.length), lb[r.pid].id);
  const e = OM.evaluate(p, r.solution, { maxCycles: 30000 });
  if (e.ok && e.score.sum === r.sum) same++;
  else { differ++; console.log(r.pid, 'rust', r.sum, 'js', e.score ? e.score.sum : e.err, e.score || ''); }
}
console.log(`${same} same, ${differ} differ`);
