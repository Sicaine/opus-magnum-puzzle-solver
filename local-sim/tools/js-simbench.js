// JS counterpart of `opus-lab simbench`: full evaluations/s of planner-found solutions, one thread.
const path = require('path');
const OM = require(path.resolve(__dirname, '../../src/engine.js'));
const S = require(path.resolve(__dirname, '../../src/solvers.js'));
const ps = OM.generatePuzzles(7, 24).slice(0, 14);
const sols = [];
for (const p of ps) { const s = new S.SOLVERS['planner@2'](p, 1); const t0 = Date.now(); while (!s.best && Date.now() - t0 < 3000) s.iterate(50); if (s.best) sols.push([p, s.best.sol]); }
console.log(`js simbench: ${sols.length} solved puzzles as workload`);
let cycles = 0; const t0 = process.hrtime.bigint();
for (let k = 0; k < 20; k++) for (const [p, sol] of sols) cycles += OM.evaluate(p, sol).cycles;
const dt = Number(process.hrtime.bigint() - t0) / 1e9;
console.log(`1 thread : ${(20 * sols.length / dt).toFixed(0).padStart(9)} evaluations/s, ${(cycles / dt).toFixed(0).padStart(10)} simulated cycles/s`);
