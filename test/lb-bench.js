require('../src/engine.js'); const S = require('../src/solvers.js'); const OM = globalThis.OM;
const approach = process.argv[2], ms = +(process.argv[3] || 8000);
const lb = require('../src/leaderboard.json');
const out = [];
for (const x of lb) {
  const b = Buffer.from(x.file, 'base64');
  const p = OM.parsePuzzleFile(b.buffer.slice(b.byteOffset, b.byteOffset + b.length), x.id); p.id = x.id;
  if (!OM.analyzePuzzle(p).supported) continue;
  const s = new S.SOLVERS[approach](p, 4242); const t0 = Date.now();
  while (Date.now() - t0 < ms) s.iterate(100);
  const sc = s.best && s.best.score;
  out.push([x.date, x.name, x.record.sum, sc ? sc.sum : null]);
  console.log(x.date, x.name.padEnd(28), 'record', String(x.record.sum).padEnd(4), approach, sc ? `${sc.sum} (${sc.cost}g ${sc.cycles}c ${sc.area}a)` : 'unsolved');
}
console.log(approach, 'solved', out.filter(r => r[3]).length, '/', out.length);
