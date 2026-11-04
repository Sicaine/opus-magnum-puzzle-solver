const OM = require('../src/engine.js');
const assert = require('assert');
const E = OM.EL;
const single = (el) => ({ atoms: [{ el, u: 0, v: 0 }], bonds: [] });
// 1) carry one atom half way round
let p = { id: 't1', name: 't1', reagents: [single(E.FIRE)], products: [single(E.FIRE)], outputScale: 1 };
let sol = { arms: [{ type: 'arm1', u: 0, v: 0, rot: 0, len: 1, start: 0, tape: 'faaarX' }], glyphs: [],
  inputs: [{ idx: 0, u: 1, v: 0, rot: 0 }], outputs: [{ idx: 0, u: -1, v: 0, rot: 0 }] };
let r = OM.evaluate(p, sol);
console.log('carry:', r.ok, r.err, r.score);
assert(r.ok);
// 2) the same with an atom parked in the swing path -> collision
let p2 = { ...p, reagents: [single(E.FIRE), single(E.WATER)] };
let sol2 = JSON.parse(JSON.stringify(sol)); sol2.inputs.push({ idx: 1, u: 0, v: 1, rot: 0 });
r = OM.evaluate(p2, sol2); console.log('blocked:', r.ok, r.err); assert(!r.ok && /collision/.test(r.err));
// 3) bond two fire atoms: input at d0, bonder on d1-d2, output for the pair
const pair = { atoms: [{ el: E.FIRE, u: 0, v: 0 }, { el: E.FIRE, u: 1, v: 0 }], bonds: [[0, 1]] };
let p3 = { id: 't3', name: 't3', reagents: [single(E.FIRE)], products: [pair], outputScale: 1 };
// d1=(0,1) d2=(-1,1): bonder at (0,1) rot 2 covers (0,1),(-1,1)
// grab A at d0, rotate to d2 (aa), drop; back (dd); grab B, rotate to d1 (a) -> bonded with A at d2;
// molecule (B at d1, A at d2). rotate again 2x: B->d3 (-1,0), A->d4 (0,-1). output pair placed there
let sol3 = { arms: [{ type: 'arm1', u: 0, v: 0, rot: 0, len: 1, start: 0, tape: 'faardd' + 'faaarX' }],
  glyphs: [{ type: 'bonder', u: 0, v: 1, rot: 3 }],
  inputs: [{ idx: 0, u: 1, v: 0, rot: 0 }], outputs: [] };
// B ends at d3=(-1,0), A at d4=(0,-1): pair atom0 at (-1,0), atom1 at (0,-1): offset (1,-1)= direction 5
sol3.outputs.push({ idx: 0, u: -1, v: 0, rot: 5 });
r = OM.evaluate(p3, sol3); console.log('bond:', r.ok, r.err, r.score, 'cycles', r.cycles);
assert(r.ok);
console.log('analysis', JSON.stringify(OM.analyzePuzzle(p3).needs));
const gen = OM.generatePuzzles(7, 24);
console.log(gen.map(g => g.name + ' [' + g.category + '] ' + JSON.stringify(OM.analyzePuzzle(g).needs)).join('\n'));
