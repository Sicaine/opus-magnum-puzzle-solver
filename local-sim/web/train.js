// Training tab: pipeline with editable stages, trainer status and controls, GPUs, throughput,
// learning curves, the real-progress panel (held-out evaluations, projection), a replayed sample attempt and
// the change log.
// Polls GET /api/train/state; every action goes through POST /api/train/control.
(function () {
'use strict';
const $ = (id) => document.getElementById(id);
const OL = () => window.OL;
const esc = (s) => OL().esc(s);
const css = (v) => OL().css(v);
const T = { st: null, visible: false, timer: null, group: null, edits: {}, formKey: '', selCkpt: null, series: null, showRuns: {}, gpuHist: {}, charts: {}, hover: null, range: 0, showDetail: false, play: null, playKey: null, raf: 0, last: 0 };
const RUN_COLORS = ['--c-planner-3', '--c-evolution-2', '--c-nrpa-1', '--c-hybrid-1', '--c-planner-2', '--c-evolution-1'];
const STAGE = {
  imitation: { label: 'Imitation', sub: 'Copies known working machines, so that the network does not start from nothing.' },
  selfplay: { label: 'Self-play', sub: 'Solves puzzles alone. A search finds better moves than the network, and the network learns from them.' },
};
function latestMotion(e) {
  if (!e?.lineage?.parents?.length) return '';
  const row = `G${e.lineage.generation} ${e.lineage.method} · ${e.lineage.parents.join(' + ')} → ${e.moves} · ${e.target} · sum ${e.before} → ${e.after}`;
  return `<span class="st-note">Latest evolved win · ${esc(row)}</span>`;
}
const DEFAULTS = { macro_programs: true, adaptive_search: false, reuse_limit: 8, macro_lookaheads: 8, success_priority: 0, rollback: false, lookaheads_max: 64, layout_scorer: true, auto_lookaheads: true, auto_curriculum: true, auto_pause: true, fresh_layouts: true, plateau_steps: 20000, teacher: false };
const HELP = {
  mix_leaderboard: 'Share of known-machine data taken from public record solutions. These are the best examples we have.',
  mix_solver: 'Share taken from machines our classical solvers built. Includes Pipeline, so it covers long machines and polymers.',
  mix_hindsight: 'Share taken from random machines, relabelled as the answer to whatever they happened to build.',
  lr: 'How big a step the network takes on each update. Too high and it forgets, too low and it learns slowly.',
  batch: 'How many decisions each training step looks at. Bigger is smoother but slower.',
  max_steps: 'Imitation stops after this many steps at the latest.',
  target_accuracy: 'Imitation stops once the network copies this share of expert moves correctly.',
  auto_advance: 'Move on to self-play by itself when imitation finishes.',
  lookaheads: 'How many futures the search tries before each move. More finds better moves, but each one costs a network call.',
  macro_programs: 'Replay successful high-level constructions as short arm programs. Only accepts training puzzles with a verified END and matching Sum. Uses the existing solver share.',
  adaptive_search: 'At 16+ look-aheads, allow early completion when the network and search strongly agree. This can change learning targets. Exams and macro searches always keep their budget.',
  auto_lookaheads: 'Raises the look-aheads by itself when progress stalls.',
  macro_lookaheads: 'Macro moves run their own arm search. Caps their look-aheads at this value or the ordinary budget, whichever is smaller. Exams keep their fixed budget.',
  reuse_limit: 'Average ordinary self-play draws allowed per new decision. Short bursts are allowed. Set to zero to disable pacing.',
  success_priority: 'Reserve this fraction of ordinary self-play draws for solved attempts. Zero keeps uniform sampling within each source.',
  rollback: 'When auto-pause fires, start a child run from an earlier self-play checkpoint with a better comparable exam. Keeps the latest replay and turns this option off in the child.',
  lookaheads_max: 'The most look-aheads the automatic rule may use.',
  difficulty_min: 'Easiest generated puzzles used in self-play.',
  difficulty_max: 'Hardest old generated puzzles allowed. The rich puzzles use 3 times the current ceiling.',
  auto_curriculum: 'Keeps self-play hard but doable: harder when over 50 % are solved, easier under 20 %.',
  leaderboard_share: 'Share of attempts spent on real leaderboard puzzles.',
  reward_percentile: 'An attempt counts as a win if it beats this share of recent attempts on the puzzle. 0.75 means better than 3 of 4.',
  w_cost: 'How much cost counts in the score. All three at 1 means the plain Sum.',
  w_cycles: 'How much cycles count in the score. All three at 1 means the plain Sum.',
  w_area: 'How much area counts in the score. All three at 1 means the plain Sum.',
  checkpoint_every: 'Saves the network every this many steps.',
  eval_every: 'Runs the held-out exam on every Nth checkpoint. Self-play carries on during an exam and shares the GPU with it.',
  fresh_layouts: 'Replaces the sampled layouts regularly, so the network sees new ones.',
  layout_scorer: 'Lets the network pick which layouts look promising, for half of the fresh layouts.',
  auto_pause: 'Pauses the run when the exam stops improving, so idle machine time costs nothing.',
  plateau_steps: 'How long the exam may stay flat before the run pauses.',
  model: 'The size of the network. A different size cannot reuse any learned weights, so it needs a new run from scratch.',
  teacher: 'Shows the network a hint about the next target. An experiment that did not help.',
  inference_gpus: 'GPU that runs the network during self-play.',
  learner_gpus: 'GPU that trains the network.',
  replay_buffer: 'How many decisions are kept in memory to train on. Oldest self-play goes first.',
};
const TP_HELP = {
  selfplay_evals_per_s: 'Positions judged for instruction and layout searches.',
  macro_evals_per_s: 'Positions judged for macro searches.',
  test_evals_per_s: 'Positions judged for tests you requested. These share the inference GPU with self-play.',
  exam_evals_per_s: 'Positions judged for automatic held-out exams.',
  selfplay_attempts_per_s: 'Finished instruction and layout attempts.',
  macro_attempts_per_s: 'Finished macro attempts.',
  evals_per_s: 'How many positions the network judges per second. This is the main speed limit of self-play.',
  attempts_per_s: 'Finished puzzle attempts per second. Lower is normal when attempts get longer.',
  train_steps_per_s: 'Network updates per second at the configured batch size.',
  samples_produced_per_s: 'New decisions from self-play per second.',
  samples_consumed_per_s: 'Decisions read by training per second, known machines included.',
  hindsight_per_s: 'New hindsight examples per second. Zero when that job is off.',
};
// tier: real = the score that counts, health = useful signs, more = details for debugging
const METRICS = {
  'held-out solved': { label: 'Held-out solved', tier: 'real', what: 'Puzzles the network never trained on. The same fixed exam each time, so this is the honest progress number.', read: 'Up is better. Goal: above the red classical line.' },
  selfplay_solved: { label: 'Self-play solved', tier: 'real', what: 'Share of practice attempts that work.', read: 'It falls when practice gets harder, on purpose: the curriculum keeps it between 20 and 50 %. A falling line here does not mean a worse network.' },
  accuracy: { label: 'Move accuracy', tier: 'health', what: 'How often the network picks the expert move. Solid: training data. Dashed: puzzles it never saw.', read: 'Dashed is what counts. It dips when new kinds of puzzles arrive.' },
  search_agreement: { label: 'Search agreement', tier: 'health', what: 'How often the network already picks what the search would pick.', read: 'Low means the search still teaches it a lot. It drops when harder puzzles come in.' },
  selfplay_reward: { label: 'Self-play reward', tier: 'health', what: 'Average win score in self-play, from −1 to +1.', read: 'Wins mean beating your own recent attempts, so this stays near a balance by design. A slow slide is no alarm.' },
  curriculum_ceiling: { label: 'Difficulty ceiling', tier: 'health', what: 'The hardest old generated puzzles currently played.', read: 'Up means it can handle harder puzzles. Set by the automatic curriculum.' },
  lookaheads: { label: 'Look-aheads', tier: 'health', what: 'Futures tried per move.', read: 'A setting, not a score.' },
};
const METRIC_FALLBACK = { what: 'A training detail, useful for finding bugs.', read: 'Not a measure of how good the network is.' };
const GROUP_LABEL = { imitation: 'Imitation', selfplay: 'Self-play', common: 'Both stages' };
const TP_LABEL = { selfplay_evals_per_s: 'Program evals/s', macro_evals_per_s: 'Macro evals/s', exam_evals_per_s: 'Exam evals/s', test_evals_per_s: 'Manual test evals/s', selfplay_attempts_per_s: 'Program attempts/s', macro_attempts_per_s: 'Macro attempts/s', evals_per_s: 'Self-play evals/s', attempts_per_s: 'Self-play attempts/s', train_steps_per_s: 'Training steps/s', samples_produced_per_s: 'Samples produced/s', samples_consumed_per_s: 'Samples consumed/s', hindsight_per_s: 'Hindsight examples/s' };

const fmtN = (x, d = 0) => x == null || Number.isNaN(x) ? '–' : Math.abs(x) >= 1e9 ? (x / 1e9).toFixed(1) + 'G' : Math.abs(x) >= 1e6 ? (x / 1e6).toFixed(1) + 'M' : Math.abs(x) >= 1e4 ? (x / 1e3).toFixed(0) + 'k' : Math.abs(x) >= 1e3 ? (x / 1e3).toFixed(1) + 'k' : (+x).toFixed(d);
const pct = (x, d = 0) => x == null ? '–' : (100 * x).toFixed(d) + '%';
const signedPct = (x) => x == null ? '–' : (x > 0 ? '+' : '') + (100 * x).toFixed(1) + '%';
const gb = (b) => (b / 2 ** 30).toFixed(1);
const clock = (t) => { const d = new Date(t * 1000); return d.toTimeString().slice(0, 8); };
const ago = (t) => { const s = Math.max(0, (T.st ? T.st.now : Date.now() / 1000) - t); return s < 90 ? Math.round(s) + ' s ago' : s < 5400 ? Math.round(s / 60) + ' min ago' : Math.round(s / 3600) + ' h ago'; };
// replace a section's HTML only when it changed (keeps buttons and focus stable)
function setHTML(el, html) { if (el.dataset.h !== html) { el.dataset.h = html; el.innerHTML = html; } }

async function poll() {
  const gen = T.gen;
  try {
    const st = await OL().api('/api/train/state');
    if (gen !== T.gen) return; // an action happened while this request was in flight: its answer is stale
    T.st = st; render();
  }
  catch (e) { setHTML($('t-status'), `<span class="badge bad">Cannot reach the server: ${esc(e.message)}</span>`); }
}
async function control(c) {
  T.gen = (T.gen || 0) + 1;
  try { await OL().api('/api/train/control', c); T.gen++; await poll(); return true; }
  catch (e) { OL().toast(e.message.slice(0, 160)); return false; }
}
const activeRun = () => T.st && T.st.runs.find((r) => r.id === T.st.active);
const runById = (id) => T.st.runs.find((r) => r.id === id);
const runNo = (id) => id.split('-')[1];
const ckNo = (id) => +id.split('-')[1];
const ckName = (runId, ck) => `R${runNo(runId)}·${ckNo(ck)}`;
// a run and its ancestors, oldest first, each cut where the next one branched off
function lineage(run) {
  const out = []; let r = run, upto = null;
  while (r) { out.unshift({ run: r, upto }); upto = r.parent ? ckNo(r.parent[1]) : null; r = r.parent ? runById(r.parent[0]) : null; }
  return out;
}
const chainCheckpoints = (run) => lineage(run).flatMap(({ run: r, upto }) => r.checkpoints.filter((c) => upto == null || ckNo(c.id) <= upto).map((c) => ({ ...c, run: r.id })));
const untilText = (s) => s == null || !isFinite(s) ? '–' : s < 90 ? Math.round(s) + ' s' : s < 5400 ? Math.round(s / 60) + ' min' : (s / 3600).toFixed(1) + ' h';
// when the automatic jobs happen next, from the run's own settings and speed
function schedule(run) {
  const sp = run.settings.selfplay, v = (run.throughput && run.throughput.train_steps_per_s) || 0;
  const every = sp.checkpoint_every || 2000, n = (run.jobs && run.jobs.ckpt_n) || run.checkpoints.length;
  const toCk = every - (run.step % every), left = (sp.eval_every || 1) - (n % (sp.eval_every || 1)) - 1;
  const toEval = toCk + Math.max(0, left) * every;
  return { every, toCk, toEval, secCk: v ? toCk / v : null, secEval: v ? toEval / v : null };
}
const runColor = (id) => { const i = T.st.runs.findIndex((r) => r.id === id); return `var(${RUN_COLORS[Math.max(0, i) % RUN_COLORS.length]})`; };
const last = (run, key) => { const s = run.metrics[key]; return s && s.length ? s[s.length - 1].v : null; };

function render() {
  const run = activeRun(); if (!run) return;
  if (!T.group) T.group = run.stage;
  renderStatus(run); renderPipeline(run); renderSettings(run); renderCurves(run); renderTree(run); renderResults(run); redrawHover();
  renderHardware(); renderThroughput(run); renderData(run); renderLog(run); renderSample(run); renderTests(run);
}

// ---------------------------------------------------------------- status bar
function renderStatus(run) {
  const tr = T.st.trainer;
  const conn = tr.connected ? `<span class="badge ok">● Trainer connected · ${esc((tr.info && tr.info.name) || 'trainer')} · ${ago(tr.lastSeen)}</span>`
    : `<span class="badge bad">● No trainer connected${tr.lastSeen ? ' · last seen ' + ago(tr.lastSeen) : ''}</span>`;
  const opts = T.st.runs.map((r) => `<option value="${esc(r.id)}" ${r.id === run.id ? 'selected' : ''}>R${runNo(r.id)} · ${esc(r.name)}</option>`).join('');
  const differs = run.trainer_status && run.trainer_status !== run.status && tr.connected;
  const pill = `<span class="badge ${run.status === 'running' ? 'ok' : run.status === 'stopped' ? 'bad' : 'warn'}">${esc(run.status)}${differs ? ' (trainer: ' + esc(run.trainer_status) + ')' : ''}</span>`;
  const btns = run.status === 'running'
    ? `<button class="btn" data-act="pause">Pause</button><button class="btn" data-act="stop">Stop</button>`
    : `<button class="btn primary" data-act="start">${run.status === 'stopped' ? 'Start again' : run.step > 0 ? 'Resume' : 'Start'}</button>${run.status !== 'stopped' ? '<button class="btn" data-act="stop">Stop</button>' : ''}`;
  setHTML($('t-status'), `<label class="field" for="t-run">Run <select id="t-run" data-act="select-run" data-tip="Switching runs moves the trainer to that run. The current one pauses.">${opts}</select></label><span id="t-pill"></span><span class="controls">${btns}<button class="btn" data-act="new-run" data-tip="A new network from nothing, with any model size. The current run pauses and stays saved.">New run…</button></span><span id="t-conn"></span>`);
  setHTML($('t-pill'), pill + ` <span class="note mono">step ${fmtN(run.step)}</span>`);
  setHTML($('t-conn'), conn);
}

// ---------------------------------------------------------------- pipeline
function batchShares(run) {
  if (run.data?.shares) return run.data.shares;
  const d = run.data || {}, m = run.settings.imitation;
  const known = { leaderboard: m.mix_leaderboard, solver: m.mix_solver, hindsight: m.mix_hindsight };
  const tot = Object.values(known).reduce((a, b) => a + b, 0) || 1, own = run.stage === 'selfplay' && d.selfplay > 0 ? 0.7 : 0;
  const raw = { selfplay: own, macro: 0 };
  for (const k of Object.keys(known)) raw[k] = (1 - own) * known[k] / tot;
  for (const k of Object.keys(raw)) raw[k] *= Math.min(1, (d[k] || 0) / 200000);
  const sum = Object.values(raw).reduce((a, b) => a + b, 0) || 1;
  for (const k of Object.keys(raw)) raw[k] /= sum;
  return raw;
}
const SOURCES = [['leaderboard', 'Expert records', '--c-planner-3'], ['solver', 'Classical machines', '--c-evolution-2'], ['hindsight', 'Hindsight', '--c-nrpa-1'], ['selfplay', 'Own attempts', '--accent'], ['macro', 'Macro moves', '--c-planner-2']];
function evalLine(run) {
  const e = run.jobs && run.jobs.eval, sch = schedule(run);

  if (e && e.state === 'running') {
    const pc = e.total ? Math.round(100 * e.done / e.total) : 0;
    return `<span class="j-live">● Running now</span> on ${esc(ckName(run.id, e.checkpoint))}: part ${e.pass_no || 1} of ${e.passes || 5}, ${esc(e.pass || '')}, ${pc}% · ${untilText(T.st.now - e.started)} so far. Runs alongside training.`;
  }
  if (!run.settings.jobs.eval_job) return 'Automatic exams are off.';
  if (e?.state === 'failed') return 'Exam failed. See the change log.';
  const queued = run.jobs?.queued_exam;
  const manual = (run.tests || []).find(t => t.status === 'running');
  if (queued) return `Exam for ${esc(ckName(run.id, queued))} queued${manual ? ' behind ' + esc(manual.id) : ''}.`;
  if (manual) return `Manual test ${esc(manual.id)} is using the exam worker. The next automatic exam will wait for it.`;
  const ev = chainCheckpoints(run).filter((c) => c.eval && c.eval.puzzles).pop();
  const last = ev ? (() => { const x = evalStats(ev); return `Last: <b>${x.solved}/${x.total}</b>, ${ago(ev.t)}.`; })() : 'No exam yet.';
  return sch.secEval == null ? `${last} Waiting for training steps.` : `${last} Next request in about ${untilText(sch.secEval)}.`;
}
function renderPipeline(run) {
  const stages = T.st.stages; const cur = stages.indexOf(run.stage);
  const d = run.data || {}, jobs = run.jobs || {}, sch = schedule(run), sp = run.settings.selfplay;
  const shares = batchShares(run);
  const badge = (state) => `<span class="badge ${state === 'running' ? 'ok' : state === 'done' || state === 'waiting' ? '' : 'warn'}">${state}</span>`;
  const stateOf = (s, i) => i < cur || (run.stage_done[s] && i !== cur) ? 'done' : i === cur ? (run.status === 'running' ? 'running' : run.status) : 'waiting';
  const btn = (s) => `<button class="chip grp" data-g-c="${s}" data-act="group" data-g="${s}" aria-pressed="${T.group === s}">Settings</button>`;
  // imitation: when it ran, and what it still feeds
  const root = lineage(run)[0].run, adv = root.log.find((l) => l.kind === 'stage' && /selfplay/.test(l.msg));
  const baseline = root.checkpoints.filter((c) => c.stage === 'imitation' && c.t <= (adv?.t || 0)).at(-1);
  const when = adv ? `Ran once, on ${new Date(root.created * 1000).toLocaleDateString(undefined, { day: 'numeric', month: 'short' })}, for ${untilText(adv.t - root.created)}${baseline && baseline.t === adv.t ? `, up to step ${fmtN(baseline.step)}` : ''}.` : 'Runs first in a new run.';
  const keep = cur > 0 ? ` Its data stays: <b>${pct(shares.leaderboard + shares.solver + shares.hindsight)}</b> of each training batch is still known machines.` : '';
  const mixBar = SOURCES.filter(([k]) => k !== 'selfplay' && k !== 'macro').map(([k, , c]) => `<i style="flex:${(d[k] || 0) + 1};background:var(${c})"></i>`).join('');
  const key = SOURCES.filter(([k]) => k !== 'selfplay' && k !== 'macro').map(([k, n, c]) => `<span><i class="dot" style="background:var(${c})"></i>${n} <b>${fmtN(d[k])}</b></span>`).join('');
  const imit = `<div class="stage" data-g-c="imitation" aria-current="${cur === 0}">
    <div class="st-head"><span class="st-name">1 · ${STAGE.imitation.label} <span class="qm" data-tip="The network studies solved machines and learns to copy each move. It is a head start: without it, self-play would almost never see a success. Hindsight data are random machines, relabelled as the answer to whatever they built.">?</span></span>${badge(stateOf('imitation', 0))}</div>
    <span class="st-note">${STAGE.imitation.sub} ${when}${keep}</span>
    <div class="smix" data-tip="Decisions in memory per source, in proportion.">${mixBar}</div><div class="smix-key">${key}</div>
    <div class="st-kv"><span data-tip="Share of expert moves it copies on training data.">accuracy <b>${pct(last(run, 'accuracy'), 1)}</b></span><span data-tip="The same on puzzles it never saw. This is the number that counts.">unseen <b>${pct(last(run, 'heldout_accuracy'), 1)}</b></span></div>
    <div class="st-btns">${btn('imitation')}${cur === 0 && stages.length > 1 ? '<button class="chip" data-act="advance">Advance to self-play</button>' : ''}</div></div>`;
  // self-play: what it is doing, what comes next
  const v = run.throughput || {}, running = run.status === 'running' && cur === 1;
  const toEval = sch.every ? Math.max(0, 1 - sch.toEval / (sch.every * (sp.eval_every || 1))) : 0;
  const pl = jobs.plateau, plLeft = pl?.since > 0 && sp.auto_pause !== false ? Math.max(0, (pl.since || 0) + (sp.plateau_steps || 20000) - run.step) : null;
  const row = (name, frac, right, tip) => `<div class="st-row" data-tip="${esc(tip)}"><span>${name}</span><div class="bar"><i style="width:${(100 * frac).toFixed(1)}%"></i></div><span class="mono">${right}</span></div>`;
  const self = `<div class="stage" data-g-c="selfplay" aria-current="${cur === 1}">
    <div class="st-head"><span class="st-name">2 · ${STAGE.selfplay.label} <span class="qm" data-tip="It has no end date. It runs until you stop it, or until the exam stays flat for too long and it pauses itself.">?</span></span>${badge(stateOf('selfplay', 1))}</div>
    <span class="st-note">${running ? `Now: <b>${fmtN(jobs.n_envs || 1024)}</b> attempts at once, <b>${jobs.lookaheads ?? sp.lookaheads}</b> look-aheads per move, up to <b>${fmtN(jobs.episode_limit)}</b> cycles.` : STAGE.selfplay.sub}</span>
    ${running && jobs.flow ? `<span class="st-note">Learner · ${esc(jobs.flow.learner)} · macro look-aheads ${jobs.flow.macro_budget}${jobs.flow.shortened ? " · " + (100 * jobs.flow.shortened).toFixed(1) + "% of recent program moves shortened" : ""} · ${jobs.flow.reuse == null ? 'waiting for a reuse measurement' : 'replay reuse ' + fmtN(jobs.flow.reuse, 1) + '×'}</span>` : ''}
    ${running && jobs.flow?.teaching ? `<span class="st-note">Program demos added this session · ${jobs.flow.teaching.selfplay || 0} polished · ${jobs.flow.teaching.macro || 0} from macro wins · ${jobs.flow.teaching.skipped || 0} macro candidates skipped</span><span class="st-note">Training puzzles only · ${jobs.flow.teaching.techniques || 0} techniques · ${jobs.flow.teaching.evolved || 0} evolved so far · ${jobs.flow.teaching.transfers || 0} cross-puzzle improvements during polishing</span>${latestMotion(jobs.flow.latest_motion)}` : ''}
    ${running && jobs.flow?.batch?.learner ? `<span class="st-note" title="Token and position bytes saved in the latest batch compared with padding every row to the longest one.">GPU input bytes saved · learner ${(100 * jobs.flow.batch.learner.saved_fraction).toFixed(1)}%${jobs.flow.batch.actor ? ' · program search ' + (100 * jobs.flow.batch.actor.saved_fraction).toFixed(1) + '%' : ''}</span>` : ''}
    ${running && jobs.flow?.actor_seconds >= 20 ? `<span class="st-note">Program worker · ${esc(jobs.flow.actor_phase)} for ${untilText(jobs.flow.actor_seconds)}${jobs.flow.actor_seconds >= 60 ? ' · see trainer.log' : ''}</span>` : ''}
    <div class="st-rows">${row('Next checkpoint', 1 - sch.toCk / sch.every, 'in ' + untilText(sch.secCk), 'A saved copy of the network, every ' + fmtN(sch.every) + ' steps.')}
    ${row('Exam request', toEval, jobs.queued_exam ? 'queued' : sch.secEval == null ? 'waiting' : 'in ' + untilText(sch.secEval), 'The held-out exam runs on every ' + (sp.eval_every || 1) + '. checkpoint.')}
    ${plLeft != null ? row('Pauses if flat', Math.min(1, 1 - plLeft / (sp.plateau_steps || 20000)), untilText(v.train_steps_per_s ? plLeft / v.train_steps_per_s : null), 'The run pauses itself if the exam does not improve for ' + fmtN(sp.plateau_steps || 20000) + ' steps. Each real gain resets this.') : ''}</div>
    <div class="st-kv"><span data-tip="Finished attempts per second.">attempts/s <b>${fmtN(v.attempts_per_s, 1)}</b></span><span data-tip="Share of recent practice attempts that worked.">solved <b>${pct(last(run, 'selfplay_solved'))}</b></span><span data-tip="Hardest old generated puzzles now played.">difficulty ≤ <b>${(d.curriculum || [])[1] ?? '–'}</b></span></div>
    <div class="st-btns">${btn('selfplay')}${cur === 1 ? '<button class="chip ghost" data-act="restart_stage" data-tip="Applies settings marked on restart. Keeps the network.">Restart stage</button>' : ''}</div></div>`;
  const hs = run.settings.jobs.hindsight_job, rate = v.hindsight_per_s || 0;
  const js = `<div class="stage jobs" data-g-c="jobs"><div class="st-head"><span class="st-name">Background jobs</span></div>
    <label class="job"><span>Exam on held-out puzzles <span class="qm" data-tip="Called Evaluation elsewhere. A fixed test on puzzles the network never trained on: the only fair way to see real progress. Details are in the Tests box.">?</span></span><input type="checkbox" data-act="job" data-k="eval_job" ${run.settings.jobs.eval_job ? 'checked' : ''}><span class="j-st">${evalLine(run)}</span></label>
    <label class="job"><span>Hindsight data <span class="qm" data-tip="Builds random machines, sees what they happen to make, and stores them as a solved example of that. Cheap extra practice data. Switching this off stops the background generator. Existing examples stay in training. New examples do not count towards the self-play reuse limit.">?</span></span><input type="checkbox" data-act="job" data-k="hindsight_job" ${hs ? 'checked' : ''}><span class="j-st">${hs ? `On · ${fmtN(rate, 1)} new examples/s` : 'Off'} · ${fmtN(d.hindsight)} in memory · ${pct(shares.hindsight)} of training.</span></label>
    <div class="st-btns"><button class="chip grp" data-g-c="common" data-act="group" data-g="common" aria-pressed="${T.group === 'common'}">Both stages: model and GPUs</button></div></div>`;
  setHTML($('t-pipeline'), imit + self + js);
}

// ---------------------------------------------------------------- settings
function renderSettings(run) {
  const key = run.id + ':' + run.settings_version + ':' + T.group + ':' + run.restart_pending.join(',');
  const dirty = Object.keys(T.edits).length > 0;
  if (key === T.formKey && (dirty || $('t-settings').dataset.h)) { updateApply(); return; }
  if (dirty && key.split(':')[0] === T.formKey.split(':')[0] && key.split(':')[2] === T.formKey.split(':')[2]) { updateApply(); return; } // keep unsaved edits
  if (key.split(':')[0] !== T.formKey.split(':')[0]) T.edits = {}; // other run: drop edits
  T.formKey = key;
  const g = T.group;
  const fields = T.st.schema.filter((d) => d.group === g).map((d) => {
    const ek = g + '.' + d.key, edited = ek in T.edits;
    const v = edited ? T.edits[ek] : run.settings[g][d.key] ?? (DEFAULTS[d.key]);
    let input;
    if (d.key === 'model') input = `<input type="text" value="${esc(v)}" disabled><button class="btn" data-act="new-run" type="button">Start a new run with another size…</button>`;
    else if (d.type === 'bool') input = `<input type="checkbox" data-g="${g}" data-k="${d.key}" ${v ? 'checked' : ''}>`;
    else if (d.type === 'choice') input = `<select data-g="${g}" data-k="${d.key}">${d.choices.map((c) => `<option ${c === v ? 'selected' : ''}>${esc(c)}</option>`).join('')}</select>`;
    else if (d.type === 'text') input = `<input type="text" data-g="${g}" data-k="${d.key}" value="${esc(v)}" placeholder="${esc(d.placeholder || '')}">`;
    else input = `<input type="number" data-g="${g}" data-k="${d.key}" value="${v}" min="${d.min}" max="${d.max}" step="${d.step}">`;
    return `<label class="t-field${edited ? ' changed' : ''}" id="f-${g}-${d.key}"><span class="lbl"><span>${esc(d.label)}${HELP[d.key] ? `<span class="qm" data-tip="${esc(HELP[d.key])}">?</span>` : ''}</span><span class="tag ${d.live ? 'live' : 'restart'}" data-tip="${d.live ? 'Takes effect within a second or two.' : 'Takes effect when the stage restarts.'}">${d.live ? 'live' : 'on restart'}</span></span>${input}</label>`;
  }).join('');
  const tabs = ['imitation', 'selfplay', 'common'].map((x) => `<button class="chip grp" data-g-c="${x}" data-act="group" data-g="${x}" aria-pressed="${x === g}">${GROUP_LABEL[x]}</button>`).join('');
  $('t-settings').dataset.gC = g;
  const pending = run.restart_pending.length ? `<span class="badge warn">Waiting for a stage restart: ${esc(run.restart_pending.join(', '))}</span><button class="btn" data-act="restart_stage">Restart stage now</button>` : '';
  setHTML($('t-settings'), `<div class="t-chips" style="margin-bottom:10px">${tabs}<span class="note">Settings of <b>R${runNo(run.id)}</b>. Hover a ? for what each one does.</span></div>
    <div class="t-form">${fields}</div>
    <div class="t-actions"><button class="btn primary" data-act="apply" id="t-apply" disabled>Apply changes</button><button class="btn" data-act="discard" id="t-discard" disabled>Discard</button><span class="note" id="t-dirty"></span>${pending}</div>`);
  updateApply();
}
function updateApply() {
  const n = Object.keys(T.edits).length;
  if ($('t-apply')) { $('t-apply').disabled = !n; $('t-discard').disabled = !n; $('t-dirty').textContent = n ? `${n} unsaved change${n > 1 ? 's' : ''}` : ''; }
}
function onInput(e) {
  const el = e.target; if (!el.dataset || !el.dataset.k || !el.dataset.g || el.dataset.act === 'job') return;
  const run = activeRun(); const g = el.dataset.g, k = el.dataset.k;
  const v = el.type === 'checkbox' ? el.checked : el.type === 'number' ? +el.value : el.value;
  const key = g + '.' + k;
  if (run.settings[g][k] === v) delete T.edits[key]; else T.edits[key] = v;
  const f = $(`f-${g}-${k}`); if (f) f.classList.toggle('changed', key in T.edits);
  updateApply();
}
async function applyEdits() {
  const s = {};
  for (const [key, v] of Object.entries(T.edits)) { const [g, k] = key.split('.'); (s[g] = s[g] || {})[k] = v; }
  const ok = await control({ action: 'settings', run: T.st.active, settings: s });
  if (ok) { T.edits = {}; T.formKey = ''; poll(); OL().toast('Settings applied'); }
}

// ---------------------------------------------------------------- learning curves
function niceTicks(a, b, n) {
  const span = b - a; if (!(span > 0)) return [a];
  const step0 = span / n, mag = Math.pow(10, Math.floor(Math.log10(step0)));
  const step = [1, 2, 5, 10].map((m) => m * mag).find((s) => s >= step0) || mag * 10;
  const out = []; for (let v = Math.ceil(a / step) * step; v <= b + 1e-9; v += step) out.push(+v.toFixed(8));
  return out;
}
// series: { color, dash, name, pts: [[x, y, { t, info }], ...], area, dots }; opts: { id, refs: [{ y, label, color }], band: [[x, lo, hi], ...], tickFmt }
function lineChart(series, markers, yFmt, opts) {
  const o = opts || {}, W = 640, H = o.height || 230, L = 50, R = 12, Tp = 12, B = 26;
  let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
  for (const s of series) for (const [x, y] of s.pts) { x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y); }
  for (const r of o.refs || []) { y0 = Math.min(y0, r.y); y1 = Math.max(y1, r.y); }
  for (const [x, lo, hi] of o.band || []) { x1 = Math.max(x1, x); y0 = Math.min(y0, lo); y1 = Math.max(y1, hi); }
  if (!(x1 > x0)) { x1 = Math.max(1, x0); x0 = 0; }
  if (!(y1 > y0)) { y1 = y0 + 1; }
  const pad = (y1 - y0) * 0.08; y0 = o.floor != null ? Math.max(o.floor, y0 - pad) : y0 - pad; y1 += pad;
  const X = (x) => L + (x - x0) / (x1 - x0) * (W - L - R), Y = (y) => Tp + (1 - (y - y0) / (y1 - y0)) * (H - Tp - B);
  const grid = css('--grid'), muted = css('--muted');
  const tickFmt = o.tickFmt || yFmt;
  let s = `<svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${esc(o.label || 'learning curve')}" data-chart="${esc(o.id || '')}">`;
  for (const v of niceTicks(y0, y1, 4)) s += `<line x1="${L}" x2="${W - R}" y1="${Y(v)}" y2="${Y(v)}" stroke="${grid}"/><text x="${L - 6}" y="${Y(v) + 3.5}" text-anchor="end" font-size="10" fill="${muted}" font-family="IBM Plex Mono, monospace">${tickFmt(v)}</text>`;
  for (const v of niceTicks(x0, x1, 5)) s += `<text x="${X(v)}" y="${H - 7}" text-anchor="middle" font-size="10" fill="${muted}" font-family="IBM Plex Mono, monospace">${fmtN(v)}</text>`;
  if (o.band && o.band.length > 1) {
    const up = o.band.map(([x, , hi], i) => `${i ? 'L' : 'M'}${X(x).toFixed(1)},${Y(hi).toFixed(1)}`).join('');
    const dn = o.band.slice().reverse().map(([x, lo]) => `L${X(x).toFixed(1)},${Y(lo).toFixed(1)}`).join('');
    s += `<path d="${up}${dn}Z" fill="${o.bandColor || muted}" fill-opacity="0.13"/>`;
  }
  for (const r of o.refs || []) s += `<line x1="${L}" x2="${W - R}" y1="${Y(r.y)}" y2="${Y(r.y)}" stroke="${r.color}" stroke-width="1.5" stroke-dasharray="7 4"/><text x="${W - R}" y="${Y(r.y) - 5}" text-anchor="end" font-size="10.5" fill="${r.color}" font-family="IBM Plex Sans, sans-serif">${esc(r.label)}</text>`;
  for (const m of markers) if (m.x >= x0 && m.x <= x1) s += `<line x1="${X(m.x)}" x2="${X(m.x)}" y1="${Tp}" y2="${H - B}" stroke="${muted}" stroke-dasharray="2 3" stroke-width="1"/><circle cx="${X(m.x)}" cy="${Tp + 3}" r="3" fill="${css('--brass')}"/>${m.tag ? `<text x="${X(m.x) + 5}" y="${Tp + 7}" font-size="10" fill="${css('--brass')}" font-family="IBM Plex Sans, sans-serif">${m.tag}</text>` : ''}`;
  for (const se of series) {
    if (!se.pts.length) continue;
    const d = se.pts.map(([x, y], i) => `${i ? 'L' : 'M'}${X(x).toFixed(1)},${Y(y).toFixed(1)}`).join('');
    if (se.area) { const base = Y(Math.max(y0, 0)); s += `<path d="${d}L${X(se.pts[se.pts.length - 1][0]).toFixed(1)},${base}L${X(se.pts[0][0]).toFixed(1)},${base}Z" fill="${se.color}" fill-opacity="0.09"/>`; }
    s += `<path d="${d}" fill="none" stroke="${se.color}" stroke-width="${se.width || (se.dash ? 1.5 : 2)}" ${se.dash ? 'stroke-dasharray="5 4"' : ''}/>`;
    if (se.dots) for (const [x, y] of se.pts) s += `<circle cx="${X(x).toFixed(1)}" cy="${Y(y).toFixed(1)}" r="3" fill="${se.color}"/>`;
    const e = se.pts[se.pts.length - 1];
    if (!se.hideEnd) s += `<circle cx="${X(e[0]).toFixed(1)}" cy="${Y(e[1]).toFixed(1)}" r="4" fill="${css('--panel')}" stroke="${se.color}" stroke-width="2"/>`;
  }
  s += `<line class="xh" y1="${Tp}" y2="${H - B}" x1="0" x2="0" visibility="hidden"/><g class="xd"></g>`;
  if (o.id) T.charts[o.id] = { series, markers, X, Y, W, L, R, Tp, B, x0, x1, yFmt, band: o.band, refs: o.refs };
  return s + `<text x="${W - R}" y="${H - 7}" text-anchor="end" font-size="10" fill="${muted}" font-family="IBM Plex Sans, sans-serif" dy="-12">step</text></svg>`;
}
// ---------------------------------------------------------------- chart hover: crosshair, dots, tooltip
function tipEl() { let t = $('t-tip'); if (!t) { t = document.createElement('div'); t.id = 't-tip'; t.className = 't-tip'; t.hidden = true; document.body.appendChild(t); } return t; }
function hideHover() { T.hover = null; tipEl().hidden = true; for (const g of document.querySelectorAll('#training svg[data-chart] .xh')) g.setAttribute('visibility', 'hidden'); for (const g of document.querySelectorAll('#training svg[data-chart] .xd')) g.innerHTML = ''; }
function redrawHover() {
  const h = T.hover; if (!h) return;
  const svg = document.querySelector(`#training svg[data-chart="${h.id}"]`), c = T.charts[h.id];
  if (!svg || !c) { hideHover(); return; }
  const rect = svg.getBoundingClientRect();
  const vx = (h.cx - rect.left) / rect.width * c.W;
  const wx = c.x0 + (vx - c.L) / (c.W - c.L - c.R) * (c.x1 - c.x0);
  // snap to the point nearest the pointer; each series then answers at that step
  let best = null;
  for (const se of c.series) for (const p of se.pts) if (!best || Math.abs(p[0] - wx) < Math.abs(best[0] - wx)) best = p;
  if (!best) return;
  const near = (se) => { let n = null, idx = 0; se.pts.forEach((p, i) => { if (!n || Math.abs(p[0] - best[0]) < Math.abs(n[0] - best[0])) { n = p; idx = i; } }); return [n, idx]; };
  const reach = (c.x1 - c.x0) * 0.04;
  const rows = [], dots = [], extra = [];
  let t = best[2] && best[2].t;
  for (const se of c.series) {
    if (!se.pts.length) continue;
    const [n, i] = near(se);
    if (Math.abs(n[0] - best[0]) > reach) continue;
    const delta = i > 0 && !se.noDelta ? n[1] - se.pts[i - 1][1] : null;
    rows.push(`<div class="r"><i style="background:${se.color}"></i><span>${esc(se.name || '')}</span><b>${c.yFmt(n[1])}</b></div>`);
    if (delta != null && se.showDelta) rows.push(`<div class="r"><i></i><span class="x">change since previous</span><span class="x">${delta > 0 ? '+' : ''}${c.yFmt(delta)}</span></div>`);
    dots.push(`<circle cx="${c.X(n[0]).toFixed(1)}" cy="${c.Y(n[1]).toFixed(1)}" r="4.5" fill="${se.color}" stroke="${css('--panel')}" stroke-width="1.5"/>`);
    if (n[2] && n[2].t) t = t || n[2].t;
    if (n[2] && n[2].info) extra.push(...n[2].info);
  }
  for (const r of c.refs || []) rows.push(`<div class="r"><i style="background:${r.color}"></i><span>${esc(r.label)}</span><b>${c.yFmt(r.y)}</b></div>`);
  const b = (c.band || []).find((x) => x[0] === best[0]);
  if (b) extra.push(`likely range ${c.yFmt(b[1])} to ${c.yFmt(b[2])}`);
  const marks = c.markers.filter((m) => Math.abs(c.X(m.x) - c.X(best[0])) < 7).slice(0, 3).map((m) => `<div class="m">${esc(m.label)}</div>`).join('');
  const line = svg.querySelector('.xh');
  line.setAttribute('x1', c.X(best[0])); line.setAttribute('x2', c.X(best[0])); line.setAttribute('visibility', 'visible');
  svg.querySelector('.xd').innerHTML = dots.join('');
  const tip = tipEl();
  tip.innerHTML = `<div class="h">step ${Math.round(best[0]).toLocaleString()}${t ? ' · ' + clock(t) + ' · ' + ago(t) : ''}</div>${rows.join('')}${extra.map((x) => `<div class="x">${esc(x)}</div>`).join('')}${marks}`;
  tip.hidden = false;
  const tr = tip.getBoundingClientRect();
  let left = h.cx + 14, top = h.cy + 14;
  if (left + tr.width > window.innerWidth - 8) left = h.cx - tr.width - 14;
  if (top + tr.height > window.innerHeight - 8) top = h.cy - tr.height - 14;
  tip.style.left = Math.max(8, left) + 'px'; tip.style.top = Math.max(8, top) + 'px';
}
document.addEventListener('pointermove', (e) => {
  const svg = e.target.closest && e.target.closest('#training svg[data-chart]');
  if (!svg) { if (T.hover) hideHover(); return; }
  const prev = T.hover && T.hover.id;
  if (prev && prev !== svg.dataset.chart) hideHover();
  T.hover = { id: svg.dataset.chart, cx: e.clientX, cy: e.clientY };
  redrawHover();
});
document.addEventListener('pointerleave', hideHover);

const REAL = 'held-out solved';
function runMarkers(run) {
  return lineage(run).slice(1).map(({ run: r }) => {
    const c = r.parent && chainCheckpoints(run).find((k) => k.run === r.parent[0] && k.id === r.parent[1]);
    return c ? { x: c.step, tag: 'R' + runNo(r.id), label: `R${runNo(r.id)} starts: ${r.reason || r.name}` } : null;
  }).filter(Boolean);
}
function renderCurves(run) {
  const fams = new Set();
  for (const r of T.st.runs) for (const k of Object.keys(r.metrics)) if (!k.startsWith('tp.')) fams.add(k.replace(/^heldout_/, ''));
  if (!T.series || (T.series !== REAL && !fams.has(T.series))) T.series = REAL;
  const chip = (f, cls) => `<button class="chip ${cls}" data-act="series" data-s="${esc(f)}" aria-pressed="${f === T.series}">${esc((METRICS[f] && METRICS[f].label) || f.replace(/_/g, ' '))}</button>`;
  const tier = (t) => Object.keys(METRICS).filter((k) => METRICS[k].tier === t && (k === REAL || fams.has(k)));
  const rest = [...fams].filter((k) => !METRICS[k]).sort();
  setHTML($('t-series'), `<div class="t-metrics"><div class="t-mrow"><small>Real progress</small>${tier('real').map((f) => chip(f, 'm-real')).join('')}</div>
    <div class="t-mrow"><small>Health</small>${tier('health').map((f) => chip(f, 'm-health')).join('')}<button class="chip ghost" data-act="more-metrics" aria-pressed="${!!T.moreMetrics}">${T.moreMetrics ? 'Less' : `Details (${rest.length})`}</button></div>
    ${T.moreMetrics || rest.includes(T.series) ? `<div class="t-mrow"><small>Details</small>${rest.map((f) => chip(f, 'm-more')).join('')}</div>` : ''}</div>`);
  const m = METRICS[T.series] || METRIC_FALLBACK;
  setHTML($('t-curve-help'), `<b>What it shows:</b> ${esc(m.what)} <b>How to read it:</b> ${esc(m.read)}${T.series !== REAL ? ' Lines marked R5, R6… are new runs, and the task changed there, so a drop right after one is usually harder work, not a worse network.' : ''}`);
  const chain = lineage(run).map((x) => x.run.id);
  for (const r of T.st.runs) if (T.showRuns[r.id] === undefined) T.showRuns[r.id] = chain.includes(r.id);
  if (T.series === REAL) { setHTML($('t-runs'), ''); renderProgress(run); return; }
  setHTML($('t-runs'), T.st.runs.map((r) => `<button class="chip" data-act="run-toggle" data-r="${esc(r.id)}" aria-pressed="${!!T.showRuns[r.id]}" data-tip="${esc(r.name + (r.reason ? ': ' + r.reason : ''))}"><i class="dot" style="background:${runColor(r.id)}"></i>R${runNo(r.id)}</button>`).join('') + [[0, 'All steps'], [20000, 'Last 20k'], [5000, 'Last 5k']].map(([n, l]) => `<button class="chip ${T.range === n ? '' : 'ghost'}" data-act="range" data-n="${n}">${l}</button>`).join(''));
  const series = []; const markers = runMarkers(run);
  for (const r of T.st.runs) {
    if (!T.showRuns[r.id]) continue;
    const col = css(runColor(r.id).slice(4, -1));
    for (const [k, dash] of [[T.series, false], ['heldout_' + T.series, true]]) {
      const pts = r.metrics[k]; if (pts && pts.length) series.push({ color: col, dash, name: 'R' + runNo(r.id) + (dash ? ' unseen puzzles' : ''), area: !dash && series.length === 0, hideEnd: false, pts: pts.map((p) => [p.step, p.v, { t: p.t }]) });
    }
  }
  if (T.range) {
    const end = Math.max(...series.flatMap((x) => x.pts.length ? [x.pts[x.pts.length - 1][0]] : [-Infinity]));
    for (const x of series) x.pts = x.pts.filter((p) => p[0] >= end - T.range);
  }
  const isFrac = /accuracy|agreement|rate|gap|share|recall|solved|^acc_/.test(T.series);
  const fmt = (v) => isFrac ? (100 * v).toFixed(Math.abs(v) < 0.1 ? 2 : 1) + '%' : Math.abs(v) >= 100 ? (+v).toFixed(0) : (+(+v).toPrecision(3)).toString();
  const tick = (v) => isFrac ? (100 * v).toFixed(0) + '%' : (+(+v).toPrecision(3)).toString();
  const shown = series.filter((x) => x.pts.length);
  setHTML($('t-curves'), shown.length ? lineChart(shown, markers, fmt, { id: 'curves', tickFmt: tick, label: 'learning curve' }) : '<div class="t-empty">No data for this metric on the selected runs.</div>');
  setHTML($('t-legend'), shown.slice(-3).map((x) => {
    const v = x.pts.map((p) => p[1]);
    return `<span><i style="border-color:${x.color};${x.dash ? 'border-top-style:dashed' : ''}"></i>${esc(x.name)}: now <b>${fmt(v[v.length - 1])}</b></span>`;
  }).join(''));
}
// ---------------------------------------------------------------- run history: who branched from whom, and why
function renderTree(run) {
  const runs = T.st.runs, active = lineage(run).map((x) => x.run.id), W = 880, L = 270, R = 14, ROW = 30, H = runs.length * ROW + 8;
  const stepOf = (r, ck) => { const c = r.checkpoints.find((x) => x.id === ck); return c ? c.step : 0; };
  const maxS = Math.max(...runs.map((r) => r.step), 1);
  const X = (s) => L + Math.sqrt(Math.max(0, s) / maxS) * (W - L - R), Y = (i) => 6 + i * ROW + ROW / 2;
  const muted = css('--muted'), ink = css('--ink'), good = css('--good'), acc = css('--accent');
  let s = `<svg viewBox="0 0 ${W} ${H}" role="img" aria-label="Run history">`;
  runs.forEach((r, i) => {
    const on = active.includes(r.id), col = on ? acc : muted, y = Y(i);
    const par = r.parent && runById(r.parent[0]), pi = par ? runs.indexOf(par) : -1, s0 = par ? stepOf(par, r.parent[1]) : 0;
    // a run ends where it stopped, or at its parent's branch point if it never got further
    if (par) s += `<path d="M${X(s0)},${Y(pi)} C${X(s0)},${(Y(pi) + y) / 2} ${X(s0)},${y} ${X(s0) + 8},${y}" fill="none" stroke="${col}" stroke-width="${on ? 2 : 1}" opacity="${on ? 1 : .6}"/>`;
    s += `<line x1="${X(s0)}" x2="${X(Math.max(r.step, s0))}" y1="${y}" y2="${y}" stroke="${col}" stroke-width="${on ? 3 : 1.5}" opacity="${on ? 1 : .6}"/>`;
    for (const c of r.checkpoints) if (c.eval && c.eval.puzzles) {
      const e = evalStats(c);
      s += `<circle cx="${X(c.step)}" cy="${y}" r="3.5" fill="${good}" fill-opacity="${(.2 + .8 * e.solved / Math.max(1, e.total)).toFixed(2)}" stroke="${good}" data-tip="${esc(ckName(r.id, c.id))}: ${e.solved} of ${e.total} solved, step ${fmtN(c.step)}"/>`;
    }
    const why = r.reason || 'no reason recorded';
    s += `<g data-tip="${esc('R' + runNo(r.id) + ' · ' + r.name + ': ' + why + ' · ' + fmtN(r.step) + ' steps' + (par ? ' · from ' + ckName(par.id, r.parent[1]) : ' · from nothing'))}"><rect x="0" y="${y - ROW / 2}" width="${L - 10}" height="${ROW}" fill="transparent"/>
      <text x="0" y="${y - 3}" font-size="11.5" font-weight="600" fill="${on ? ink : muted}" font-family="IBM Plex Sans, sans-serif">R${runNo(r.id)} · ${esc(r.name.slice(0, 40))}</text>
      <text x="0" y="${y + 10}" font-size="10" fill="${muted}" font-family="IBM Plex Sans, sans-serif">${esc(why.length > 52 ? why.slice(0, 50) + '…' : why)}</text></g>`;
  });
  setHTML($('t-tree'), `<div class="t-tree">${s}</svg><div class="note">Left to right is training steps, squeezed so that early runs stay readable. A line that bends down is a branch. Green dots are exams, darker means more solved. The thick line led to the current run.</div></div>`);
}

// ---------------------------------------------------------------- real progress: held-out solved, against classical, with a projection
function evalStats(c) {
  const e = c.eval, rows = e.puzzles || [];
  const isLb = (p) => String(p.pid || '').startsWith('lb:'), n = (f) => rows.filter(f).length;
  return { id: c.id, step: c.step, t: c.t, stage: c.stage, solved: n((p) => p.neural != null), total: rows.length, gen: n((p) => p.neural != null && !isLb(p)), genT: n((p) => !isLb(p)),
    lb: n((p) => p.neural != null && isLb(p)), lbT: n(isLb), classical: n((p) => p.classical != null), beat: n((p) => p.neural != null && p.classical != null && p.neural <= p.classical),
    rich: e.solved_rich, richT: e.rich_puzzles, poly: e.solved_polymers, polyT: e.polymers, own: e.solved_designed, sampled: e.solved_sampled != null ? e.solved_sampled : n((p) => p.layout === 'sampled'), onSolver: e.solved_solver_layouts, onScored: e.solved_scored, scoredAttempts: e.scored_attempts, scoredSolved: e.scored_attempts_solved, attempts: e.attempts, attemptsSolved: e.attempts_solved, gap: e.median_gap_classical, record: e.median_gap_record, look: e.lookaheads, rate: e.solve_rate };
}
const median = (v) => { const a = v.slice().sort((x, y) => x - y), m = a.length >> 1; return a.length % 2 ? a[m] : (a[m - 1] + a[m]) / 2; };
// Theil-Sen line through the recent evaluations: one lucky evaluation cannot swing it. `noise` is the
// usual distance of an evaluation from the line; a change smaller than that is not a trend.
function trend(ev) {
  const pts = ev.slice(-12).map((e) => [e.step, e.solved]);
  if (pts.length < 4) return null;
  const sl = [];
  for (let i = 0; i < pts.length; i++) for (let j = i + 1; j < pts.length; j++) if (pts[j][0] > pts[i][0]) sl.push((pts[j][1] - pts[i][1]) / (pts[j][0] - pts[i][0]));
  if (!sl.length) return null;
  const slope = median(sl), icpt = median(pts.map(([x, y]) => y - slope * x));
  const noise = Math.max(0.5, 1.48 * median(pts.map(([x, y]) => Math.abs(y - (icpt + slope * x)))));
  const gain = slope * (pts[pts.length - 1][0] - pts[0][0]);
  return { slope, icpt, noise, gain, n: pts.length, real: Math.abs(gain) > 2 * noise };
}
const dur = (s) => s < 5400 ? Math.round(s / 60) + ' min' : s < 172800 ? (s / 3600).toFixed(1) + ' h' : (s / 86400).toFixed(1) + ' days';
function examProgress(run) {
  const e = run.jobs?.eval;
  if (e?.state !== 'running') return evalLine(run);
  const score = e.puzzles_total ? `<b>${e.puzzles_solved || 0} / ${e.puzzles_total}</b> unique puzzles solved${e.score_ready ? ' · score recorded' : ' so far'}` : 'Preparing the fixed exam';
  const attempts = e.total ? ` · ${e.done || 0}/${e.total} attempts` : '';
  return `<b>${esc(ckName(run.id, e.checkpoint))}</b> · ${score} · ${esc(e.pass || 'preparing')}${attempts}`;
}

function renderProgress(run) {
  const ev = chainCheckpoints(run).filter((c) => c.eval && c.eval.puzzles && c.eval.puzzles.length).map((c) => ({ ...evalStats(c), name: ckName(c.run, c.id) }));
  if (!ev.length) {
    const e = run.jobs?.eval;
    const manual = (run.tests || []).slice().reverse().find(t => t.puzzles === 'heldout' && (t.total || t.status === 'running'));
    const bar = e?.total && e.state === 'running' ? `<div class="t-prog"><i style="width:${100 * e.done / e.total}%"></i></div>` : '';
    const separate = manual ? `<p>Manual test ${esc(manual.id)} · ${esc(manual.status)} · ${(manual.results || []).filter(r => r.neural != null).length} solved among ${manual.done || 0} checked. Manual tests have separate results under Tests.</p>` : '';
    setHTML($('t-curves'), `<div class="t-empty">${examProgress(run)}${bar}${separate}</div>`);
    setHTML($('t-legend'), 'The first point appears after the automatic layout searches finish. Extra tests continue separately.');
    return;
  }
  const cur = ev[ev.length - 1], top = ev.reduce((a, b) => (b.solved >= a.solved ? b : a));
  const tr = trend(ev), speed = (run.throughput && run.throughput.train_steps_per_s) || 0, ahead = 20000;
  let verdict, cls = '', proj = '–';
  if (cur.solved >= cur.classical) { verdict = `The network solves as many held-out puzzles as the classical solver.`; cls = 'good'; }
  if (tr) {
    const at = Math.max(0, Math.min(cur.total, tr.icpt + tr.slope * (cur.step + ahead)));
    proj = `${at.toFixed(0)} ±${tr.noise.toFixed(1)}`;
    if (!tr.real) verdict = verdict || `<b>No reliable trend.</b> <span>The last ${tr.n} evaluations moved ${tr.gain >= 0 ? '+' : ''}${tr.gain.toFixed(1)} puzzles, within the usual scatter of ±${tr.noise.toFixed(1)}. Treat the projection as flat.</span>`;
    else if (tr.slope > 0) {
      const need = cur.classical - cur.solved, steps = need / tr.slope;
      verdict = verdict || `<b>Improving:</b> <span>about +${(tr.slope * 10000).toFixed(1)} puzzles per 10k steps. If that holds, it reaches the classical ${cur.classical} in about ${fmtN(steps)} steps${speed ? ' (' + dur(steps / speed) + ')' : ''}. A trend rarely stays straight.</span>`;
      cls = cls || 'good';
    } else { verdict = verdict || `<b>Falling:</b> <span>about ${(tr.slope * 10000).toFixed(1)} puzzles per 10k steps over the last ${tr.n} evaluations.</span>`; cls = 'bad'; }
  } else verdict = verdict || `<span>${ev.length} evaluation${ev.length > 1 ? 's' : ''} so far; a projection needs at least 4.</span>`;
  setHTML($('t-legend'), `${run.jobs?.eval?.state === 'running' || run.jobs?.queued_exam ? '<span>' + examProgress(run) + '</span>' : ''}<span>Solved <b>${cur.solved} / ${cur.total}</b></span><span>Classical <b>${cur.classical}</b></span><span>Best <b>${top.solved}</b> at step ${fmtN(top.step)}</span><span>Equal or better Sum <b>${cur.beat}</b></span>${cur.attempts ? `<span>Attempts <b>${cur.attemptsSolved} / ${cur.attempts}</b></span>` : ''}${cur.scoredAttempts ? `<span>Scored <b>${cur.scoredSolved} / ${cur.scoredAttempts}</b></span>` : ''}<span>In ${fmtN(ahead)} steps${speed ? ' (' + dur(ahead / speed) + ')' : ''} <b>${proj}</b></span><span class="${cls}">${verdict}</span>`);
  const info = (e) => [`${e.name} · ${e.stage}`, ...(e.rich != null ? [`rich test ${e.rich}/${e.richT} · polymers ${e.poly}/${e.polyT} · own layouts ${e.own}/${e.total}`] : []), `generated ${e.gen}/${e.genT} · leaderboard ${e.lb}/${e.lbT}`, e.onSolver != null ? `${e.sampled} solved on sampled layouts · ${e.onSolver} on solver layouts · ${e.attemptsSolved}/${e.attempts} attempts` : `${e.sampled} won on sampled layouts`, ...(e.scoredAttempts ? [`${e.onScored} solved on scored layouts · ${e.scoredSolved}/${e.scoredAttempts} attempts`] : []), `median Sum vs classical ${signedPct(e.gap)}`, ...(e.look ? [`${e.look} look-aheads`] : [])];
  const accent = css('--accent'), brass = css('--brass'), series = [
    { color: accent, name: 'Solved', dots: true, area: true, showDelta: true, pts: ev.map((e) => [e.step, e.solved, { t: e.t, info: info(e) }]) },
    { color: brass, name: 'Equal or better Sum', dots: true, width: 1.5, pts: ev.map((e) => [e.step, e.beat, { t: e.t }]) }];
  let band = null;
  if (tr) {
    const a = cur.step, b = cur.step + ahead, f = (x) => Math.max(0, tr.icpt + tr.slope * x);
    series.push({ color: accent, name: 'Projected', dash: true, hideEnd: true, noDelta: true, pts: [[a, f(a)], [a + (b - a) / 2, f(a + (b - a) / 2)], [b, f(b)]] });
    band = [a, a + (b - a) / 2, b].map((x) => [x, Math.max(0, f(x) - tr.noise), Math.min(cur.total, f(x) + tr.noise)]);
  }
  const num = (v) => String(+(+v).toFixed(1));
  if (ev.some((e) => e.rich != null)) series.push({ color: css('--good'), name: 'Rich test', dots: true, width: 1.5, pts: ev.filter((e) => e.rich != null).map((e) => [e.step, e.rich, { t: e.t }]) });
  setHTML($('t-curves'), lineChart(series, runMarkers(run), num, { id: 'curves', floor: 0, band, bandColor: accent, refs: [{ y: cur.classical, label: `Classical ${cur.classical}`, color: css('--bad') }], tickFmt: (v) => String(+(+v).toFixed(1)), label: 'held-out puzzles solved by evaluation' }));
}

// ---------------------------------------------------------------- results
function renderResults(run) {
  const all = chainCheckpoints(run).slice().reverse();
  const evald = all.filter((c) => c.eval && c.eval.puzzles);
  const key = (c) => c.run + ':' + c.id;
  if (!T.selCkpt || !all.some((c) => key(c) === T.selCkpt)) T.selCkpt = evald[0] ? key(evald[0]) : (all[0] && key(all[0]));
  setHTML($('t-results-note'), `${all.length} checkpoints across ${lineage(run).length} runs · ${evald.length} with an exam`);
  if (!all.length) { setHTML($('t-results'), '<div class="t-empty">No checkpoints yet.</div>'); return; }
  const f = T.ckFilter || 'eval';
  const list = f === 'eval' ? all.filter((c, i) => (c.eval && c.eval.puzzles) || i === 0) : all;
  const shown = T.allCkpts ? list : list.slice(0, 10);
  const bestSolved = Math.max(0, ...evald.map((c) => evalStats(c).solved));
  const filt = `<div class="t-chips" style="padding:8px 12px"><button class="chip ${f === 'eval' ? '' : 'ghost'}" data-act="ckpt-filter" data-f="eval">With an exam (${evald.length})</button><button class="chip ${f === 'all' ? '' : 'ghost'}" data-act="ckpt-filter" data-f="all">All (${all.length})</button></div>`;
  let lastRun = null;
  const rows = shown.map((c) => {
    const e = c.eval || {}, st = e.puzzles ? evalStats(c) : null;
    const open = T.showDetail && key(c) === T.selCkpt;
    const prev = st && evald[evald.indexOf(evald.find((x) => key(x) === key(c))) + 1];
    const dl = prev ? st.solved - evalStats(prev).solved : 0;
    let head = '';
    if (c.run !== lastRun) { lastRun = c.run; const r = runById(c.run); head = `<tr class="runrow"><td colspan="8"><b>R${runNo(r.id)} · ${esc(r.name)}</b>${r.reason ? ' · ' + esc(r.reason) : ''}</td></tr>`; }
    const b = `data-r="${esc(c.run)}" data-id="${esc(c.id)}"`;
    return head + `<tr class="${st && st.solved === bestSolved ? 'current' : ''}" aria-selected="${open}"><td class="mono">${ckName(c.run, c.id)}${e.extras_pending ? ' <span class="tag">extras pending</span>' : ''}${st && st.solved === bestSolved ? ' <span class="tag live">best</span>' : ''}${c.promoted ? ' <span class="tag live">exported</span>' : ''}</td><td class="num">${fmtN(c.step)}</td>
      <td class="num solved">${st ? `<b>${st.solved}</b> <span class="sub">/ ${st.total}</span>${dl ? `<span class="delta ${dl > 0 ? 'up' : 'dn'}">${dl > 0 ? '+' : ''}${dl}</span>` : ''}` : '–'}</td><td class="num">${st ? `${st.gen}<span class="sub"> gen</span> ${st.lb}<span class="sub"> lb</span>` : '–'}</td><td class="num">${st && st.rich != null ? `${st.rich}<span class="sub"> / ${st.richT}</span>` : '–'}</td><td class="num">${st ? st.beat : '–'}</td><td class="num ${e.median_gap_classical == null ? '' : e.median_gap_classical <= 0 ? 'up' : 'dn'}">${signedPct(e.median_gap_classical)}</td>
      <td><span class="t-btns"><button data-act="ckpt" ${b} ${st ? '' : 'disabled'} data-tip="Show the exam, puzzle by puzzle, right here below the table.">${open ? 'Hide' : 'Puzzles'}</button><button data-act="test-open" ${b} data-tip="Run this checkpoint on puzzles you choose. Opens a form, nothing starts yet.">Test</button><button data-act="branch" ${b} data-tip="Start a new run from here. Asks first.">Branch…</button><button data-act="promote" ${b} ${c.promoted ? 'disabled' : ''} data-tip="Save this network as a file. Asks first.">Export…</button></span></td></tr>`;
  }).join('') + (list.length > 10 ? `<tr><td colspan="8"><button data-act="${T.allCkpts ? 'ckpts-less' : 'ckpts-all'}">${T.allCkpts ? 'Show only the newest 10' : `Show all ${list.length}`}</button></td></tr>` : '');
  const sel = all.find((c) => key(c) === T.selCkpt);
  let detail = '';
  if (T.showDetail && sel && sel.eval && sel.eval.puzzles) {
    const pr = sel.eval.puzzles.map((p) => {
      const rel = (a, b) => (a != null && b) ? (a - b) / b : null;
      const cell = (g) => `<td class="num" style="color:${g == null ? 'inherit' : g <= 0 ? 'var(--good)' : 'var(--bad)'}">${signedPct(g)}</td>`;
      return `<tr><td class="name">${esc(p.name)}<span class="pid">${esc(p.pid || '')}</span></td>${p.neural == null ? '<td class="num unsolved">unsolved</td>' : `<td class="num">${p.neural}</td>`}<td class="num">${p.classical ?? '–'}</td><td class="num">${p.record ?? '–'}</td>${cell(rel(p.neural, p.classical))}${cell(rel(p.neural, p.record))}</tr>`;
    }).join('');
    const ev = sel.eval;
    const how = `Sum = cost + cycles + area, <b>lower is better</b>. <b>Neural</b>: this checkpoint${ev.lookaheads ? ` with ${ev.lookaheads} look-aheads per move` : ''}. <b>Classical</b>: ${esc(ev.classical_runner || 'Hybrid')}. <span class="worse">+ network worse</span>, <span class="better">− network better</span>. None of these puzzles was used in training.`;
    detail = `<div class="panel-head"><h2>${ckName(sel.run, sel.id)} on held-out puzzles</h2></div><p class="t-howto">${how}</p><div class="t-table-wrap"><table class="t-table"><thead><tr><th>Puzzle</th><th class="num">Neural Sum</th><th class="num">Best classical</th><th class="num">Record</th><th class="num">vs classical</th><th class="num">vs record</th></tr></thead><tbody>${pr}</tbody></table></div>`;
  }
  const recs = run.records.length ? run.records.map((r) => `<li>${esc(r.pid)}: Sum ${esc(r.sum)} ${r.verified_by ? '(verified by ' + esc(r.verified_by) + ')' : ''}</li>`).join('') : '<li class="note">None yet. A record only counts after omsim confirms it.</li>';
  const th = (t, tip, cls) => `<th class="${cls || ''}" data-tip="${esc(tip)}">${t}</th>`;
  setHTML($('t-results'), `${filt}<div class="t-table-wrap"><table class="t-table"><thead><tr>${th('Checkpoint', 'R8·11 means checkpoint 11 of run 8. Numbers restart with each run.')}${th('Step', 'Training steps since the very first run.', 'num')}${th('Solved', 'Exam score on 48 puzzles it never trained on. The coloured number is the change since the exam before.', 'num')}${th('Split', 'Generated and leaderboard puzzles in that score.', 'num')}${th('Rich', 'Score on the harder rich test: puzzles shaped like the real ones, polymers included.', 'num')}${th('Equal or better', 'Puzzles solved with a Sum as good as classical or better.', 'num')}${th('vs classical', 'Median Sum difference on puzzles both solve. Negative is better.', 'num')}<th></th></tr></thead><tbody>${rows}</tbody></table></div>${detail}<div class="panel-head"><h2>New records</h2></div><ul class="t-records">${recs}</ul>`);
}
function branchDialog(rid, ck) {
  OL().modal({ title: `Branch from ${ckName(rid, ck)}?`,
    html: `<p>This starts a <b>new run</b> from this network. Training on the current run stops at once, and it stays saved. Use it to try a change without risking the main line.</p><p>Steps made after this checkpoint are not part of the new run.</p><label>Short name<input id="m-name" maxlength="40" placeholder="e.g. more look-aheads"></label><label>Why this branch?<input id="m-why" maxlength="120" placeholder="shown in Run history"></label>`,
    actions: [{ label: 'Cancel' }, { label: 'Start new run', cls: 'primary', fn: (m) => { const name = m.querySelector('#m-name').value.trim(), reason = m.querySelector('#m-why').value.trim(); control({ action: 'branch', run: rid, checkpoint: ck, name, reason }).then((ok) => ok && OL().toast('New run started from ' + ckName(rid, ck))); } }] });
}
function exportDialog(rid, ck) {
  OL().modal({ title: `Export ${ckName(rid, ck)}?`,
    html: `<p>This saves the network as a file (ONNX). Training is not affected.</p><p><b>Nothing uses that file yet:</b> the network is not in the Race until the neural solver is built, so this changes nothing you can see.</p>`,
    actions: [{ label: 'Cancel' }, { label: 'Export', cls: 'primary', fn: () => { control({ action: 'promote', run: rid, checkpoint: ck }); } }] });
}
function newRunDialog(run) {
  const size = T.st.schema.find((d) => d.key === 'model');
  OL().modal({ title: 'New run from scratch',
    html: `<p>Starts a <b>new random network</b>: imitation first, then self-play. All puzzles and known machines are reused. The current run pauses and stays saved, so you can go back.</p><p>Nothing learned carries over, and a larger network judges fewer positions per second.</p><label>Model size<select id="m-size">${size.choices.filter((c) => !/tiny/.test(c)).map((c) => `<option ${c === run.settings.common.model ? 'selected' : ''}>${esc(c)}</option>`).join('')}</select></label><label>Short name<input id="m-name" maxlength="40" placeholder="e.g. 40M from scratch"></label><label>Why?<input id="m-why" maxlength="120" placeholder="shown in Run history"></label>`,
    actions: [{ label: 'Cancel' }, { label: 'Start from scratch', cls: 'primary', fn: (m) => { control({ action: 'new', run: run.id, name: m.querySelector('#m-name').value.trim(), reason: m.querySelector('#m-why').value.trim(), settings: { common: { model: m.querySelector('#m-size').value } } }).then((ok) => ok && OL().toast('New run started')); } }] });
}

// ---------------------------------------------------------------- hardware, throughput, data, log
function spark(vals, color, max) {
  if (!vals || vals.length < 2) return '<svg viewBox="0 0 200 34"></svg>';
  const m = max || Math.max(...vals, 1e-9);
  const d = vals.map((v, i) => `${i ? 'L' : 'M'}${(i / (vals.length - 1) * 200).toFixed(1)},${(32 - v / m * 30).toFixed(1)}`).join('');
  return `<svg viewBox="0 0 200 34" preserveAspectRatio="none"><path d="${d}" fill="none" stroke="${color}" stroke-width="1.5" vector-effect="non-scaling-stroke"/></svg>`;
}
function renderHardware() {
  const g = T.st.gpus, sys = T.st.system || {}, tsys = T.st.trainer.system || {};
  const run = activeRun();
  const inf = String(run.settings.common.inference_gpus || '').split(',').map((x) => x.trim());
  const simulated = g.list.some((x) => /simulated/i.test(x.name));
  setHTML($('t-hw-note'), g.source === 'nvml' ? 'NVML' : g.source === 'trainer' ? (simulated ? 'reported by the simulated trainer' : 'reported by the trainer') : '');
  let html = '';
  if (!g.list.length) html += `<div class="t-empty">No GPU detected on this machine. ${esc(sys.note || '')}</div>`;
  for (const x of g.list) {
    let hist = x.histUtil;
    if (!hist) { const h = T.gpuHist[x.index] = T.gpuHist[x.index] || []; h.push(x.util); if (h.length > 300) h.shift(); hist = h; }
    const role = x.role || (inf.includes(String(x.index)) ? 'inference' : 'training');
    html += `<div class="gpu"><span class="g-name">GPU ${x.index} · ${esc(x.name)}</span><span class="g-role">${esc(role)}</span>
      <div class="g-kv"><span>util <b>${(+x.util).toFixed(0)}%</b></span><span>mem <b>${gb(x.memUsed)}/${gb(x.memTotal)} GB</b></span><span>temp <b>${(+x.temp).toFixed(0)}°C</b></span><span>power <b>${(+x.powerW).toFixed(0)}/${(+x.powerLimitW).toFixed(0)} W</b></span></div>${spark(hist, css('--accent'), 100)}</div>`;
  }
  const ram = sys.ramTotal ? `${gb(sys.ramUsed)}/${gb(sys.ramTotal)} GB` : '–';
  html += `<div class="gpu"><span class="g-name">CPU · ${T.st.cores} logical CPUs</span><span class="g-role">simulation + search</span>
    <div class="g-kv"><span>busy <b>${(+sys.cpuPct || 0).toFixed(0)}%</b></span><span>RAM <b>${ram}</b></span>${tsys.cpuThreads ? `<span>trainer threads per operation <b>${tsys.cpuThreads}</b></span>` : ''}${tsys.actors ? `<span>actors <b>${tsys.actors}</b></span>` : ''}${tsys.replayFill != null ? `<span>replay buffer <b>${pct(tsys.replayFill)}</b></span>` : ''}</div>${spark(sys.cpuHist, css('--brass'), 100)}</div>`;
  setHTML($('t-hw'), html);
}
function renderThroughput(run) {
  const tp = run.throughput || {};
  const keys = Object.keys(TP_LABEL).filter((k) => tp[k] != null);
  if (!keys.length) { setHTML($('t-tp'), '<div class="t-empty">Throughput appears while the trainer runs.</div>'); return; }
  let html = keys.map((k) => { const s = (run.metrics['tp.' + k] || []).slice(-120).map((p) => p.v); return `<div class="tile" data-tip="${esc(TP_HELP[k] || '')}"><small>${TP_LABEL[k]} <span class="qm">?</span></small><b>${fmtN(tp[k], 1)}</b>${spark(s, css('--accent'))}</div>`; }).join('');
  if (tp.attempts_per_s != null) html += `<div class="tile" data-tip="Attempts per second, scaled to 24 hours. Only a rough idea of how much practice a day gives."><small>Self-play attempts per day</small><b>${fmtN(tp.attempts_per_s * 86400)}</b><span class="note">at the current rate</span></div>`;
  for (const [k, times] of Object.entries(run.jobs?.flow?.seconds || {})) {
    html += `<div class="tile" data-tip="Wall time for the last 512 completed attempts, including pauses."><small>${k === 'macro' ? 'Macro' : 'Program'} duration (s)</small><b>${times.map(t => fmtN(t, 1)).join(' / ')}</b><span class="note">p50 / p95 / p99</span></div>`;
  }
  setHTML($('t-tp'), `<div class="tiles">${html}</div>`);
}
function renderData(run) {
  const d = run.data || {}, sh = batchShares(run), pz = (run.jobs && run.jobs.puzzles) || {};
  const INFO = { macro: 'Construction moves from demonstrations and self-play.', leaderboard: 'Moves from public record machines.', solver: 'Moves from our classical solvers, Pipeline included.', hindsight: 'Random machines, relabelled as the answer to what they built.', selfplay: 'Its own recent attempts, with the search\'s better moves.' };
  const bar = SOURCES.map(([k, , c]) => `<i style="flex:${(1000 * sh[k]).toFixed(0)};background:var(${c})"></i>`).join('');
  const rows = SOURCES.map(([k, n, c]) => `<div class="row"><i style="background:var(${c})"></i><b>${n}</b><span class="mono">${pct(sh[k])}</span><span class="mono">${fmtN(d[k])}</span><small>${INFO[k]}</small></div>`).join('');
  const pair = (a, b, tip) => `<div class="pair" data-tip="${esc(tip)}"><span>${a}</span><span>${b}</span></div>`;
  const c = d.curriculum;
  setHTML($('t-data'), `<div class="dt"><div class="note" style="margin:6px 0 4px">Each training batch mixes these. Left number: share of a batch. Right number: decisions in memory.</div><div class="smix">${bar}</div>${rows}
    <h4>Puzzles it practises on</h4>
    ${pair('Rich (like the real ones)', fmtN(pz.rich), 'Polymers, triplex, up to 45 atoms. About 30 % of attempts.')}
    ${pair('Old generated (small)', fmtN(pz.generated), 'At most 4-atom products. These fill the remaining attempts.')}
    ${pair('Real leaderboard', `${fmtN(pz.leaderboard)} (${pct(run.settings.selfplay.leaderboard_share)})`, 'Held-out ones are not included.')}
    ${pair('Difficulty allowed', c ? `${c[0]}–${c[1]}${run.settings.selfplay.auto_curriculum ? ' auto' : ''}` : '–', 'Old generated puzzles. Set automatically to keep practice hard but doable.')}
    <h4>Memory</h4>
    ${pair('Replay memory', d.replay_fill != null ? `${pct(d.replay_fill)} of ${fmtN(run.settings.common.replay_buffer)}` : '–', 'Decisions kept for training. Rebuilt at every restart, so self-play decisions start again from zero.')}</div>`);
}
function renderLog(run) {
  const items = run.log.slice().reverse().slice(0, 80).map((l) => `<li><time>${clock(l.t)}</time><span class="k">${esc(l.kind)}</span><span>${esc(l.msg)}</span></li>`).join('');
  setHTML($('t-log'), items || '<li class="note">Nothing yet.</li>');
}

// ---------------------------------------------------------------- sample attempt
// ---------------------------------------------------------------- tests (any checkpoint on any puzzles)
function puzzleOptions() {
  const sets = (OL().state && OL().state.sets) || {};
  const opt = (p) => `<option value="${esc(p.id)}">${esc(p.name)} (${esc(p.id)})${p.supported ? '' : ' – not simulated'}</option>`;
  return `<optgroup label="Leaderboard">${(sets.lb || []).map(opt).join('')}</optgroup><optgroup label="Generated (Race tab)">${(sets.gen || []).map(opt).join('')}</optgroup>`;
}
function puzzleOptions() {
  const sets = (OL().state && OL().state.sets) || {};
  const opt = (p) => `<option value="${esc(p.id)}">${esc(p.name)} (${esc(p.id)})${p.supported ? '' : ' – not simulated'}</option>`;
  return `<optgroup label="Leaderboard">${(sets.lb || []).map(opt).join('')}</optgroup><optgroup label="Generated (Race tab)">${(sets.gen || []).map(opt).join('')}</optgroup>`;
}
function renderTests(run) {
  const e = run.jobs && run.jobs.eval, sch = schedule(run);
  const evs = chainCheckpoints(run).filter((c) => c.eval && c.eval.puzzles).slice(-4).reverse();
  let bar;
  if (e && e.state === 'running') {
    const pc = e.total ? 100 * e.done / e.total : 0;
    bar = `<span class="j-live">● Exam running</span><span>${esc(ckName(run.id, e.checkpoint))}: part ${e.pass_no || 1} of ${e.passes || 5}, ${esc(e.pass || '')}, ${e.done || 0} of ${e.total || '?'} attempts</span><span class="note">${untilText(T.st.now - e.started)} so far${e.seconds ? `, the last one took ${untilText(e.seconds)}` : ''}</span><div class="t-prog"><i style="width:${pc.toFixed(1)}%"></i></div>`;
  } else if (!run.settings.jobs.eval_job) bar = '<span class="note">The automatic exam is switched off in Background jobs.</span>';
  else bar = `<span>${evalLine(run)}</span>${e && e.seconds ? `<span class="note">the last one took ${untilText(e.seconds)}</span>` : ''}`;
  const past = evs.length ? `<div class="t-table-wrap"><table class="t-table"><thead><tr><th>Automatic exams</th><th>When</th><th class="num">Solved</th><th class="num">Rich</th><th class="num">Polymers</th><th class="num">Own layouts</th></tr></thead><tbody>${evs.map((c) => { const s = evalStats(c); return `<tr><td class="mono">${ckName(c.run, c.id)}</td><td>${ago(c.t)}</td><td class="num solved"><b>${s.solved}</b> <span class="sub">/ ${s.total}</span></td><td class="num">${s.rich != null ? `${s.rich} <span class="sub">/ ${s.richT}</span>` : '–'}</td><td class="num">${s.poly != null ? `${s.poly} <span class="sub">/ ${s.polyT}</span>` : '–'}</td><td class="num">${s.own != null ? s.own : '–'}</td></tr>`; }).join('')}</tbody></table></div>` : '';
  setHTML($('t-nextbar'), `<div class="t-banner">${bar}</div>${past}`);
  const f = T.testFor;
  setHTML($('t-testform'), !f ? '' : `<div class="t-testform">
    <label>Checkpoint<b style="font-size:13px;text-transform:none;letter-spacing:0;color:var(--ink)">${esc(ckName(T.testRun || run.id, f))}</b></label>
    <label>Puzzles<select id="tt-set"><option value="heldout">all held-out puzzles (manual test)</option><option value="generated">generated set (Race tab)</option><option value="leaderboard">all leaderboard puzzles</option><option value="one">one puzzle…</option></select></label>
    <label class="grow" id="tt-one-wrap" hidden>Puzzle<select id="tt-one">${puzzleOptions()}</select></label>
    <label data-tip="Futures tried per move: more finds better answers, slower.">Look-aheads<input id="tt-la" type="number" min="1" max="1024" value="${Math.max(32, run.settings.selfplay.lookaheads * 2)}"></label>
    <label data-tip="Part layouts tried per puzzle.">Layouts / puzzle<input id="tt-lay" type="number" min="1" max="256" value="8"></label>
    <button class="btn primary" data-act="test-run" data-id="${esc(f)}">Run test</button><button class="btn" data-act="test-close">Cancel</button></div>`);
  const tests = lineage(run).flatMap(({ run: r }) => (r.tests || []).map((t) => ({ ...t, run: r.id }))).reverse();
  if (!tests.length) { setHTML($('t-tests'), f ? '' : '<div class="t-empty">Your own tests appear here. Press Test on a checkpoint in Results to run one, for example more look-aheads on the same puzzles.</div>'); return; }
  const badge = (st) => `<span class="badge ${st === 'done' ? 'ok' : st === 'failed' ? 'bad' : st === 'running' || st === 'stopping' ? 'warn' : ''}">${esc(st)}</span>`;
  setHTML($('t-tests'), tests.map((t) => {
    const active = ['queued', 'running', 'stopping'].includes(t.status);
    const solved = (t.results || []).filter((r) => r.neural != null).length;
    const open = T.openTest === t.id;
    const head = `<div class="t-test-head">${badge(t.status)}<b>${esc(t.id)}</b><span class="grow">${esc(ckName(t.run, t.checkpoint))} on ${esc(t.label)} · ${t.lookaheads} look-aheads · ${t.layouts} layouts${t.total ? ` · ${t.done}/${t.total} puzzles, ${solved} solved` : ''}${t.message ? ' · ' + esc(t.message) : ''}</span>
      ${active ? `<button data-act="test-stop" data-r="${esc(t.run)}" data-id="${esc(t.id)}">Stop</button>` : `<button data-act="test-del" data-r="${esc(t.run)}" data-id="${esc(t.id)}">Remove</button>`}
      ${(t.results || []).length ? `<button data-act="test-toggle" data-id="${esc(t.id)}">${open ? 'Hide' : 'Show'} results</button>` : ''}</div>`;
    const prog = active && t.total ? `<div class="t-prog"><i style="width:${(100 * t.done / t.total).toFixed(1)}%"></i></div>` : '';
    let table = '';
    if (open && t.results && t.results.length) {
      const rel = (a, b) => (a != null && b) ? (a - b) / b : null;
      const cell = (g) => `<td class="num" style="color:${g == null ? 'inherit' : g <= 0 ? 'var(--good)' : 'var(--bad)'}">${signedPct(g)}</td>`;
      const rows = t.results.map((r) => `<tr><td class="name">${esc(r.name)}<span class="pid">${esc(r.pid)}</span></td>${r.neural == null ? `<td class="num unsolved">${r.note ? esc(r.note) : 'unsolved'}</td>` : `<td class="num">${r.neural}</td>`}<td class="num">${r.classical ?? '–'}</td><td class="num">${r.record ?? '–'}</td>${cell(rel(r.neural, r.classical))}${cell(rel(r.neural, r.record))}
        <td>${r.neural != null ? `<button data-act="test-replay" data-r="${esc(t.run)}" data-test="${esc(t.id)}" data-pid="${esc(r.pid)}">Replay</button> <a href="/api/train/solution?run=${encodeURIComponent(t.run)}&test=${encodeURIComponent(t.id)}&pid=${encodeURIComponent(r.pid)}">.solution</a>` : ''}</td></tr>`).join('');
      table = `<div class="t-table-wrap"><table class="t-table"><thead><tr><th>Puzzle</th><th class="num">Neural Sum</th><th class="num">Best classical</th><th class="num">Record</th><th class="num">vs classical</th><th class="num">vs record</th><th></th></tr></thead><tbody>${rows}</tbody></table></div>`;
    }
    return `<div class="t-test">${head}${prog}${table}</div>`;
  }).join(''));
}

async function renderSample(run) {
  const s = T.forced || run.sample;
  if (T.forced) {
    const f = T.forced;
    setHTML($('t-top'), `<div class="top3"><span class="note">${esc(f.note)}</span><span class="note">cost <b class="mono">${f.cost ?? '–'}</b> · cycles <b class="mono">${f.cycles ?? '–'}</b> · area <b class="mono">${f.area ?? '–'}</b> · Sum <b class="mono">${f.sum}</b></span><button data-act="live">Back to the live sample</button></div>`);
  }
  if (!s || !s.solution) {
    setHTML($('t-sample-note'), ''); setHTML($('t-top'), '<div class="t-empty">The trainer sends a sample attempt every few seconds while it runs.</div>');
    if (T.play) { T.play = null; T.playKey = null; const c = $('t-cv'); c.getContext('2d').clearRect(0, 0, c.width, c.height); }
    return;
  }
  const key = s.pid + ':' + JSON.stringify(s.solution);
  setHTML($('t-sample-note'), (T.forced ? 'replay · ' : '') + esc(s.note || '') + ' · ' + esc(s.pid));
  if (key !== T.playKey) {
    T.playKey = key;
    await OL().loadFull(s.pid);
    const p = OL().full[s.pid];
    if (!p) return;
    try { T.play = OL().makePlay(p, s.solution); T.play.steps = s.steps || []; } catch (e) { T.play = null; }
  } else if (T.play) T.play.steps = s.steps || [];
}
function frame(ts) {
  T.raf = 0;
  if (!T.visible) return;
  const P = T.play;
  const dt = T.last ? Math.min(0.1, (ts - T.last) / 1000) : 0; T.last = ts;
  if (P && P.frames && P.frames.length) {
    P.t += dt * 4; if (P.t >= P.frames.length + 0.6) P.t = 0;
    OL().drawOn($('t-cv'), P);
    const steps = P.steps || []; const f = P.frames[Math.min(P.frames.length - 1, Math.floor(P.t))];
    if (steps.length && f) {
      const st = steps[f.cycle % steps.length];
      const taken = (P.rt.arms[0] && P.rt.arms[0].tape.length) ? P.rt.arms[0].tape[f.cycle % P.rt.period] : null;
      const G = OL().TAPE_GLYPH;
      const rows = st.top.map(([c, p]) => `<div class="row ${c === taken ? 'taken' : ''}"><span class="ins" title="${esc(c)}">${G[c] || esc(c)}</span><div class="bar"><i style="width:${(100 * p).toFixed(0)}%"></i></div><span class="mono">${(100 * p).toFixed(0)}%</span></div>`).join('');
      setHTML($('t-top'), `<div class="top3"><span class="note">cycle ${f.cycle}: network's top 3 next instructions (dark = what the solution did)</span>${rows}<span class="note">value estimate <b class="mono">${(+st.value).toFixed(2)}</b></span></div>`);
    }
  }
  T.raf = requestAnimationFrame(frame);
}

// ---------------------------------------------------------------- events (delegated: survive re-renders)
document.addEventListener('click', (e) => {
  const el = e.target.closest('#training [data-act]'); if (!el) return;
  const run = activeRun(); const a = el.dataset.act;
  if (a === 'new-run') { newRunDialog(run); e.preventDefault(); return; }
  if (['start', 'pause', 'stop', 'advance', 'restart_stage'].includes(a)) control({ action: a === 'start' && run.status !== 'running' ? 'start' : a, run: run.id });
  else if (a === 'group') { T.group = el.dataset.g; T.formKey = T.formKey.replace(/:[^:]*:[^:]*$/, ':x:x'); $('t-settings').dataset.h = ''; render(); }
  else if (a === 'apply') applyEdits();
  else if (a === 'discard') { T.edits = {}; T.formKey = ''; $('t-settings').dataset.h = ''; render(); }
  else if (a === 'series') { T.series = el.dataset.s; render(); }
  else if (a === 'more-metrics') { T.moreMetrics = !T.moreMetrics; render(); }
  else if (a === 'ckpt-filter') { T.ckFilter = el.dataset.f; render(); }
  else if (a === 'run-toggle') { T.showRuns[el.dataset.r] = !T.showRuns[el.dataset.r]; render(); }
  else if (a === 'ckpt') { const k = el.dataset.r + ':' + el.dataset.id; T.showDetail = !(T.showDetail && T.selCkpt === k); T.selCkpt = k; render(); }
  else if (a === 'range') { T.range = +el.dataset.n; render(); }
  else if (a === 'branch') branchDialog(el.dataset.r, el.dataset.id);
  else if (a === 'promote') exportDialog(el.dataset.r, el.dataset.id);
  else if (a === 'test-open') { T.testFor = el.dataset.id; T.testRun = el.dataset.r; render(); $('t-testform').scrollIntoView({ block: 'nearest', behavior: 'smooth' }); }
  else if (a === 'test-close') { T.testFor = null; render(); }
  else if (a === 'ckpts-all' || a === 'ckpts-less') { T.allCkpts = a === 'ckpts-all'; render(); }
  else if (a === 'test-run') {
    const set = $('tt-set').value;
    const puzzles = set === 'one' ? [$('tt-one').value] : set;
    control({ action: 'test', run: T.testRun || run.id, checkpoint: el.dataset.id, puzzles, lookaheads: +$('tt-la').value, layouts: +$('tt-lay').value })
      .then((ok) => { if (ok) { T.testFor = null; render(); OL().toast('Test queued: the trainer runs it next (between training steps)'); } });
  }
  else if (a === 'test-stop') control({ action: 'test_stop', run: el.dataset.r, test: el.dataset.id });
  else if (a === 'test-del') control({ action: 'test_delete', run: el.dataset.r, test: el.dataset.id });
  else if (a === 'test-toggle') { T.openTest = T.openTest === el.dataset.id ? null : el.dataset.id; render(); }
  else if (a === 'test-replay') {
    const t = (runById(el.dataset.r).tests || []).find((x) => x.id === el.dataset.test); const r = t && t.results.find((x) => x.pid === el.dataset.pid);
    if (r && r.solution) { T.forced = { pid: r.pid, solution: r.solution, steps: [], note: `${t.id}: ${t.checkpoint} on ${r.name}`, sum: r.neural, cost: r.cost, cycles: r.cycles, area: r.area }; render(); $('t-cv').scrollIntoView({ block: 'center', behavior: 'smooth' }); }
  }
  else if (a === 'live') { T.forced = null; T.playKey = null; render(); }
});
document.addEventListener('change', (e) => {
  const el = e.target;
  if (!el.closest || !el.closest('#training')) return;
  if (el.dataset.act === 'select-run') {
    const to = el.value, now = T.st.active; el.value = now;
    OL().modal({ title: `Switch to R${runNo(to)}?`, html: `<p>The trainer follows the selected run, so <b>training on R${runNo(now)} stops</b> and R${runNo(to)} takes over if you start it. Nothing is deleted.</p>`,
      actions: [{ label: 'Cancel' }, { label: 'Switch', cls: 'primary', fn: () => { T.formKey = ''; T.edits = {}; T.series = null; control({ action: 'select', run: to }); } }] });
  }
  else if (el.dataset.act === 'job') control({ action: 'settings', run: T.st.active, settings: { jobs: { [el.dataset.k]: el.checked } } });
  else if (el.id === 'tt-set') $('tt-one-wrap').hidden = el.value !== 'one';
  else if (el.closest('#t-testform')) return;
  else onInput(e);
});
document.addEventListener('input', (e) => { if (e.target.closest && e.target.closest('#t-settings')) onInput(e); });

// any [data-tip] element, on both tabs
document.addEventListener('mouseover', (e) => {
  const el = e.target.closest && e.target.closest('[data-tip]'), t = tipEl();
  if (!el || !el.dataset.tip) { if (T.tipOn) { t.hidden = true; T.tipOn = false; } return; }
  T.tipOn = true; t.textContent = el.dataset.tip; t.hidden = false;
  const r = el.getBoundingClientRect(), b = t.getBoundingClientRect();
  t.style.left = Math.max(8, Math.min(window.innerWidth - b.width - 8, r.left)) + 'px';
  t.style.top = (r.bottom + b.height + 8 > window.innerHeight ? r.top - b.height - 6 : r.bottom + 6) + 'px';
});

window.OLTrain = {
  visible(v) {
    T.visible = v;
    clearInterval(T.timer); T.timer = null;
    if (v) { poll(); T.timer = setInterval(poll, 1000); if (!T.raf) T.raf = requestAnimationFrame(frame); }
  },
};
if (window.OL && window.OL.state && window.OL.state.tab === 'training') window.OLTrain.visible(true);
})();
