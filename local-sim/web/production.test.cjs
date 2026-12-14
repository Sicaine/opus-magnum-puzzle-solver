const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const OM = require('../../src/engine.js');

// Two independent shuttles. The second starts after Race's old replay limit.
// An extra backward command at the track end issues an instruction but moves nothing.
const salt = { atoms: [{ u: 0, v: 0, el: 1 }], bonds: [] };
const puzzle = { reagents: [salt], products: [salt, salt] };
const sol = {
  inputs: [0, 5].map(u => ({ idx: 0, u: u + 1, v: 0, rot: 0 })),
  outputs: [0, 5].map((u, idx) => ({ idx, u: u + 1, v: 2, rot: 0 })),
  arms: [0, 5].map(u => ({
    type: 'arm1', u, v: 0, rot: 0, len: 1, start: u ? 3070 : 0,
    track: { hexes: [[u, 0], [u, 1], [u, 2]] }, tape: 'fggrttt',
  })),
  glyphs: [],
};
const opts = { maxCycles: 30000 };
const full = OM.evaluate(puzzle, sol, { ...opts, record: true });
const ev = OM.evaluate(puzzle, sol, { ...opts, indexReplay: true });
assert.ok(ev.ok, ev.err);
assert.deepEqual(ev.score, full.score);
assert.equal(ev.rec, null);
assert.equal(ev.index.length, ev.cycles + 1);
assert.deepEqual(ev.index.deliveries[0], [4, 11, 18, 25, 32, 39]);
assert.deepEqual(ev.index.deliveries[1], [3074, 3081, 3088, 3095, 3102, 3109]);
assert.deepEqual(ev.index.arms[1], { active: 39, loaded: 12, empty: 10, longest: 2, start: 3074 });
for (const i of [3072, 127, 128, 3108, 3071, 0, 3099]) assert.deepEqual(ev.index.at(i), full.rec[i]);
assert.equal(ev.index.at(ev.cycles).out[1], 6);

const elements = {};
const ctx = { $: id => elements[id] ||= {}, S: { play: { frames: ev.index } }, draw() {} };
const src = fs.readFileSync(__dirname + '/app.js', 'utf8');
vm.runInNewContext(src.slice(src.indexOf('function showProduction'), src.indexOf('function renderMetrics')), ctx);
ctx.showProduction(ev);
assert.match(elements['production-summary'].textContent, /3074 .*35 more/);
assert.match(elements['delivery-list'].innerHTML, /every 7 cycles/);
elements.seek.oninput({ target: { value: '3109' } });
assert.equal(ctx.S.play.t, 3109);
assert.equal(ctx.S.play.playing, false);
ctx.showProduction(OM.evaluate(puzzle, sol, { indexReplay: true }));
assert.match(elements['production-summary'].textContent, /Partial replay/);
ctx.showProduction(null);
assert.equal(elements.production.hidden, true);
