const OM = require('../src/engine.js'); const assert = require('assert'); const E = OM.EL;
const P = { reagents: [], products: [], outputScale: 1 };
function run(glyph, atoms) {
  const sol = { arms: [{ type: 'arm1', u: -5, v: -5, rot: 0, len: 1, start: 0, tape: '' }], glyphs: [glyph], inputs: [], outputs: [] };
  const rt = OM.compileSolution(P, sol, { allowEmpty: true, partial: true }); assert(!rt.err, rt.err);
  const st = OM.initState(rt, { events: true });
  for (const [u, v, el, b, t] of atoms) st.atoms.set(OM.hexKey(u, v), { id: st.nextId++, u, v, el, b: b || 0, t: t || 0, g: 0 });
  OM.step(rt, st, ['O']);
  assert(!st.err, st.err);
  const out = {}; for (const a of st.atoms.values()) out[`${a.u},${a.v}`] = OM.EL_INFO[a.el].sym + (a.t ? '/t' + a.t : '') + (a.b ? '/b' + a.b : '');
  return { out, ev: st.ev };
}
let r = run({ type: 'purif', u: 0, v: 0, rot: 0 }, [[0, 0, E.LEAD], [1, 0, E.LEAD]]);
console.log('purification', r.out); assert.deepStrictEqual(r.out, { '0,1': 'Sn' });
r = run({ type: 'anim', u: 0, v: 0, rot: 0 }, [[0, 0, E.SALT], [1, 0, E.SALT]]);
console.log('animismus', r.out); assert.deepStrictEqual(r.out, { '0,1': 'Vi', '1,-1': 'Mo' });
r = run({ type: 'disp', u: 0, v: 0, rot: 0 }, [[0, 0, E.QUINT]]);
console.log('dispersion', r.out); assert.strictEqual(Object.keys(r.out).length, 4);
r = run({ type: 'unif', u: 0, v: 0, rot: 0 }, [[0, 1, E.AIR], [-1, 1, E.EARTH], [0, -1, E.FIRE], [1, -1, E.WATER]]);
console.log('unification', r.out); assert.deepStrictEqual(r.out, { '0,0': 'Qn' });
r = run({ type: 'dup', u: 0, v: 0, rot: 0 }, [[0, 0, E.FIRE], [1, 0, E.SALT]]);
console.log('duplication', r.out); assert.deepStrictEqual(r.out, { '0,0': 'Fi', '1,0': 'Fi' });
r = run({ type: 'triplex', u: 0, v: 0, rot: 0 }, [[0, 0, E.FIRE], [0, 1, E.FIRE], [1, 0, E.FIRE]]);
console.log('triplex', r.out, r.ev);
r = run({ type: 'purif', u: 0, v: 0, rot: 0 }, [[0, 0, E.LEAD], [1, 0, E.LEAD, 1]]);
console.log('purification ignores bonded input', r.out); assert.strictEqual(Object.keys(r.out).length, 2);
// full triplex molecule from a puzzle file shape
const mol = { atoms: [{ el: E.FIRE, u: 0, v: 0 }, { el: E.FIRE, u: 1, v: 0 }], bonds: [[0, 1, 't']] };
const pl = OM.placeMolecule(mol, 0, 0, 1); console.log('placed triplex rot1', pl.map(c => c.t)); assert.strictEqual(pl[0].t, 7 << 3);
console.log('ALL GLYPH TESTS PASSED');
