// Exports fixtures from the JS engine for the Rust differential test (om-core/tests/diff.rs).
// usage: node tools/export-fixtures.js [ms-per-puzzle]
const path = require('path'), fs = require('fs');
const root = path.resolve(__dirname, '../..');
const OM = require(path.join(root, 'src/engine.js'));
const S = require(path.join(root, 'src/solvers.js'));
const ms = +(process.argv[2] || 600);
const out = path.join(__dirname, '../om-core/tests/fixtures');
const strip = (p) => ({ id: p.id, name: p.name, fileId: p.fileId, reagents: p.reagents, products: p.products, outputScale: p.outputScale || 1, partsAvailable: p.partsAvailable, production: !!p.production, unsupportedFeature: p.unsupportedFeature, category: p.category, title: p.title, difficulty: p.difficulty });
const MAXC = 400; // per-case cycle limit (the Rust test uses the same)
const evalRec = (p, sol) => { const e = OM.evaluate(p, sol, { maxCycles: MAXC }); return { ok: !!e.ok, compileError: !!e.compileError, err: e.err || null, cycles: e.cycles || 0, outputs: e.outputs || 0, score: e.score || null, maxCycles: MAXC }; };

// 1) generated mixes
const gens = {}; for (const seed of [7, 11, 2024]) gens[seed] = OM.generatePuzzles(seed, 24).map(strip);
fs.writeFileSync(path.join(out, 'generated.json'), JSON.stringify(gens));

// 2) leaderboard analysis
const lb = require(path.join(root, 'src/leaderboard.json'));
const lbOut = [];
for (const x of lb) {
  const b = Buffer.from(x.file, 'base64');
  const p = OM.parsePuzzleFile(b.buffer.slice(b.byteOffset, b.byteOffset + b.length), x.id);
  const an = OM.analyzePuzzle(p);
  lbOut.push({ id: x.id, file: x.file, puzzle: strip(p), supported: an.supported, reason: an.reason, needs: Object.keys(an.needs || {}).filter((k) => an.needs[k]).sort(), reagentsUsed: an.reagentsUsed || [] });
}
fs.writeFileSync(path.join(out, 'leaderboard.json'), JSON.stringify(lbOut));

// 3) simulation cases: solver results + random/mutated solutions (mostly failing)
const cases = [];
const puzzles = OM.generatePuzzles(7, 24).concat(OM.generatePuzzles(11, 24));
const lbSup = lbOut.filter((x) => x.supported).slice(0, 16).map((x) => { const b = Buffer.from(x.file, 'base64'); const p = OM.parsePuzzleFile(b.buffer.slice(b.byteOffset, b.byteOffset + b.length), x.id); p.id = 'lb:' + x.id; return p; });
for (const p of puzzles.concat(lbSup)) {
  const sols = [];
  for (const key of ['planner@2', 'evolution@2']) {
    const s = new S.SOLVERS[key](p, 99); const t0 = Date.now();
    while (Date.now() - t0 < ms) s.iterate(30);
    if (s.best) sols.push(s.best.sol);
    if (s.pop) for (const ind of s.pop.slice(0, 12)) sols.push(ind.sol);
    if (s.islands) for (const I of s.islands) for (const ind of I.pop.slice(0, 4)) sols.push(ind.sol);
  }
  const evo = new S.EvoSolverV2(p, 5);
  for (let i = 0; i < 20; i++) { const r = evo.randomSolution(); if (r) sols.push(r); }
  for (const sol of sols) cases.push({ pid: p.id, puzzle: strip(p), sol, expect: evalRec(p, sol) });
}
fs.writeFileSync(path.join(out, 'sim-cases.json'), JSON.stringify(cases));
const ok = cases.filter((c) => c.expect.ok).length;
console.log(`fixtures: ${Object.keys(gens).length} generated mixes, ${lbOut.length} leaderboard analyses, ${cases.length} simulation cases (${ok} succeed)`);
