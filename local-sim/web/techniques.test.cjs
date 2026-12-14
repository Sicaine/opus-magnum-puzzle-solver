const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const source = fs.readFileSync(__dirname + '/app.js', 'utf8');
const elements = {};
const found = { seq: 1, kind: 'restored', moves: 'a', title: 'Swing', source: '<unsafe>', runner: 'orbit@12', time: 100, discovered: 1, transfers: 0 };
const win = { ...found, seq: 2, kind: 'transfer', target: 'B', before: 80, after: 71, transfers: 1 };
let calls = 0;
const book = { count: 1, limit: 4096, seq: 2, firsts: 0, transfers: 1, saved: 9, events: [found, win] };
const ctx = {
  S: { tab: "race" },
  $: id => elements[id] ||= {},
  api: async () => { calls++; return book; },
};
const functions = source.slice(source.indexOf('let motionRevision'), source.indexOf('let polling'));
const helpers = source.split('\n').filter(line => /^(function esc\(|const tapeGlyph |const TAPE_GLYPH )/.test(line));
vm.runInNewContext(helpers.join('\n') + '\n' + functions, ctx);
(async () => {
  await ctx.refreshMotions({ motionRevision: 2, motionTrials: 15 });
  assert.equal(elements.motions.hidden, false);
  assert.match(elements["motion-count"].innerHTML, /1\/4096 active/);
  assert.match(elements['motion-latest'].innerHTML, /80 → 71/);
  assert.match(elements['motion-log'].innerHTML, /Restored/);
  assert.doesNotMatch(elements['motion-log'].innerHTML, /<unsafe>/);
  assert.equal(elements['motion-plot'].innerHTML.match(/<path/g).length, 2);
  assert.doesNotMatch(ctx.motionPlot([{ ...win, seq: 162 }]), /NaN|Infinity/);
  assert.match(ctx.motionEvent({ ...win, before: null }), /first solve/);
  await ctx.refreshMotions({ motionRevision: 2, motionTrials: 16 });
  assert.equal(calls, 1);
  assert.match(elements['motion-trials'].textContent, /16/);
  Object.assign(book, { count: 0, seq: 0, events: [], transfers: 0 });
  await ctx.refreshMotions({ motionRevision: 0 });
  assert.equal(elements['motion-plot'].innerHTML, '');
  assert.match(elements['motion-latest'].innerHTML, /Waiting/);
})();
const child = { ...found, kind: 'found', moves: 'a|2|d', lineage: { generation: 2, method: 'pair', parents: ['a','d'] }, wins: 3 };
assert.match(ctx.motionPlot([child]), /<circle/);
assert.match(ctx.motionEvent(child), /Evolved.*G2.*pair.*\+2 ticks/);
assert.match(ctx.motionFamilies([child]), /G2.*pair.*→.*3 wins/);
assert.doesNotMatch(ctx.motionGlyph('a|<unsafe>|d'), /<unsafe>/);
assert.equal(ctx.motionFamilies(Array(4096).fill(child)).match(/<div>/g).length, 100);
