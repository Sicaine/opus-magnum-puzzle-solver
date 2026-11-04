require('../src/engine.js'); const S = require('../src/solvers.js'); const OM = globalThis.OM;
const approach = process.argv[2] || 'planner', ms = +(process.argv[3] || 2000), seed = +(process.argv[4] || 7), only = process.argv[5];
const ps = OM.generatePuzzles(seed, 24);
let solved = 0;
for (const p of ps) {
  if (only && !p.name.includes(only)) continue;
  const s = new S.SOLVERS[approach](p, 12345);
  const t0 = Date.now();
  let firstAt = null;
  while (Date.now() - t0 < ms) { s.iterate(50); if (s.best && firstAt == null) firstAt = Date.now() - t0; }
  if (s.best) solved++;
  const sc = s.best && s.best.score;
  console.log(p.name.padEnd(22), (OM.analyzePuzzle(p).supported ? '' : 'UNSUP ') + (sc ? `sum ${sc.sum} (g${sc.cost} c${sc.cycles} a${sc.area} i${sc.instr}) first@${firstAt}ms tape=${s.best.sol.arms.map(a=>a.type+':'+a.tape).join(' | ')}` : 'unsolved'), JSON.stringify(s.progress()));
}
console.log(approach, 'solved', solved, '/', ps.length);
