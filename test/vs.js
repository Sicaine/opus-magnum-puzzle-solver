// usage: node test/vs.js <solverKey> <puzzleIndex(1-based)> <ms> [seed]
require('../src/engine.js'); const S = require('../src/solvers.js'); const OM = globalThis.OM;
const [key, idx, ms, seed] = [process.argv[2], +process.argv[3], +process.argv[4], +(process.argv[5] || 1)];
const p = OM.generatePuzzles(7, 24)[idx - 1];
const s = new S.SOLVERS[key](p, seed); const t0 = Date.now(); let first = null;
while (Date.now() - t0 < ms) { s.iterate(100); if (s.best && first == null) first = Date.now() - t0; }
console.log(key.padEnd(12), p.name.padEnd(20), 'seed', seed, s.best ? `sum ${s.best.score.sum} first@${first}ms` : 'unsolved', JSON.stringify(s.progress()));
