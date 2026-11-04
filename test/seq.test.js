require('../src/engine.js'); const S = require('../src/solvers.js'); const OM = globalThis.OM;
const ps = OM.generatePuzzles(7, 24);
for (const name of ['Bond 3', 'Mix', 'Split']) {
  const p = ps.find(q => q.name.includes(name));
  const pl = new S.PlannerSolver(p, 3); while (!pl.best) pl.iterate(200);
  const n = new S.NRPASolver(p, 5);
  const seq = n.seqFor(pl.best.sol);
  console.log(p.name, 'planner sum', pl.best.score.sum, 'tape', pl.best.sol.arms[0].tape, 'seq', seq ? seq.length + ' decisions' : 'FAILED');
}
