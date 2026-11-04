require('../src/engine.js'); const S = require('../src/solvers.js'); const OM = globalThis.OM;
const ps = OM.generatePuzzles(+(process.argv[3]||7), 24); const ms = +(process.argv[2] || 15000);
for (const p of ps.slice(0, +(process.argv[4]||24))) {
  const s = new S.EvoSolver(p, 999);
  const t0 = Date.now(); let last = '';
  try {
    while (Date.now() - t0 < ms) { s.iterate(60); }
    console.log(p.name.padEnd(22), 'ok', JSON.stringify(s.progress()), s.best ? s.best.score.sum : '-');
  } catch (e) { console.log(p.name.padEnd(22), 'CRASH after', Date.now() - t0, 'ms', JSON.stringify(s.progress()), '\n', e.stack.split('\n').slice(0, 5).join('\n')); }
}
