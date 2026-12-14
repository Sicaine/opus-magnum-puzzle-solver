const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const els = {};
const document = {
  addEventListener() {},
  getElementById(id) { return els[id] ||= { dataset: {} }; },
};
const window = { OL: { esc: String, css: String } };
const source = fs.readFileSync(__dirname + '/train.js', 'utf8');
vm.runInNewContext(source.replace('window.OLTrain = {', 'window.latestMotion = latestMotion; window.render = renderProgress; window.state = T; window.OLTrain = {'), { document, window });
const run = { id: 'run-15', step: 23000, settings: { jobs: { eval_job: true }, selfplay: {} },
  tests: [{ id: 'test-1', puzzles: 'heldout', status: 'running', total: 76, done: 48, results: [{ neural: 7 }] }],
  checkpoints: [{ id: 'ckpt-0023', step: 22000, stage: 'selfplay' }], jobs: { queued_exam: 'ckpt-0023' } };
window.state.st = { runs: [run], now: 100 };
window.render(run);
assert.match(els['t-curves'].innerHTML, /queued behind test-1/);
assert.match(els['t-curves'].innerHTML, /1 solved among 48/);
assert.doesNotMatch(els['t-curves'].innerHTML, /<svg/);
run.jobs.eval = { state: 'running', checkpoint: 'ckpt-0023', done: 42, total: 384, puzzles_total: 48, puzzles_solved: 5 };
window.render(run);
assert.match(els['t-curves'].innerHTML, /5 \/ 48/);
assert.match(els['t-curves'].innerHTML, /42\/384/);
run.checkpoints[0].eval = { puzzles: [{ pid: 'p', classical: 44, neural: 30 }], extras_pending: true };
run.jobs.eval.score_ready = true;
window.render(run);
assert.match(els['t-curves'].innerHTML, /<svg/);
assert.doesNotMatch(els['t-curves'].innerHTML, /NaN|undefined/);
assert.match(els['t-legend'].innerHTML, /score recorded/);
assert.match(els['t-legend'].innerHTML, /Solved <b>1 \/ 1/);

assert.equal(window.latestMotion(undefined), '');
assert.match(window.latestMotion({ moves: 'aaa', target: 'Calcify', before: 84, after: 80,
  lineage: { generation: 2, method: 'mutation', parents: ['aa'] } }), /G2 mutation · aa → aaa · Calcify · sum 84 → 80/);
