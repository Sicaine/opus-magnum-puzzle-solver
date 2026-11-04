// Training tab: pipeline with editable stages, trainer status and controls, GPUs, throughput,
// learning curves, checkpoints and evaluations, a replayed sample attempt and the change log.
// Polls GET /api/train/state; every action goes through POST /api/train/control.
(function () {
'use strict';
const $ = (id) => document.getElementById(id);
const OL = () => window.OL;
const esc = (s) => OL().esc(s);
const css = (v) => OL().css(v);
const T = { st: null, visible: false, timer: null, group: null, edits: {}, formKey: '', selCkpt: null, series: null, showRuns: {}, gpuHist: {}, play: null, playKey: null, raf: 0, last: 0 };
const RUN_COLORS = ['--c-planner-3', '--c-evolution-2', '--c-nrpa-1', '--c-hybrid-1', '--c-planner-2', '--c-evolution-1'];
const STAGE = {
  imitation: { label: 'Imitation', sub: 'warm start: learn from leaderboard, solver and hindsight solutions' },
  selfplay: { label: 'Self-play', sub: 'AlphaZero-style search; the network trains on its own improved attempts' },
};
const GROUP_LABEL = { imitation: 'Imitation', selfplay: 'Self-play', common: 'Both stages' };
const TP_LABEL = { evals_per_s: 'Network evals/s', attempts_per_s: 'Self-play attempts/s', train_steps_per_s: 'Training steps/s', samples_produced_per_s: 'Samples produced/s', samples_consumed_per_s: 'Samples consumed/s', hindsight_per_s: 'Hindsight examples/s' };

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
const runColor = (id) => { const i = T.st.runs.findIndex((r) => r.id === id); return `var(${RUN_COLORS[Math.max(0, i) % RUN_COLORS.length]})`; };
const last = (run, key) => { const s = run.metrics[key]; return s && s.length ? s[s.length - 1].v : null; };

function render() {
  const run = activeRun(); if (!run) return;
  if (!T.group) T.group = run.stage;
  renderStatus(run); renderPipeline(run); renderSettings(run); renderCurves(run); renderResults(run);
  renderHardware(); renderThroughput(run); renderData(run); renderLog(run); renderSample(run); renderTests(run);
}

// ---------------------------------------------------------------- status bar
function renderStatus(run) {
  const tr = T.st.trainer;
  const conn = tr.connected ? `<span class="badge ok">● Trainer connected · ${esc((tr.info && tr.info.name) || 'trainer')} · ${ago(tr.lastSeen)}</span>`
    : `<span class="badge bad">● No trainer connected${tr.lastSeen ? ' · last seen ' + ago(tr.lastSeen) : ''}</span>`;
  const opts = T.st.runs.map((r) => `<option value="${esc(r.id)}" ${r.id === run.id ? 'selected' : ''}>${esc(r.name)}${r.parent ? ' ↳' : ''}</option>`).join('');
  const differs = run.trainer_status && run.trainer_status !== run.status && tr.connected;
  const pill = `<span class="badge ${run.status === 'running' ? 'ok' : run.status === 'stopped' ? 'bad' : 'warn'}">${esc(run.status)}${differs ? ' (trainer: ' + esc(run.trainer_status) + ')' : ''}</span>`;
  const btns = run.status === 'running'
    ? `<button class="btn" data-act="pause">Pause</button><button class="btn" data-act="stop">Stop</button>`
    : `<button class="btn primary" data-act="start">${run.status === 'stopped' ? 'Start again' : run.step > 0 ? 'Resume' : 'Start'}</button>${run.status !== 'stopped' ? '<button class="btn" data-act="stop">Stop</button>' : ''}`;
  setHTML($('t-status'), `<label class="field" for="t-run">Run <select id="t-run" data-act="select-run">${opts}</select></label><span id="t-pill"></span><span class="controls">${btns}</span><span id="t-conn"></span>`);
  setHTML($('t-pill'), pill + ` <span class="note mono">step ${fmtN(run.step)}</span>`);
  setHTML($('t-conn'), conn);
}

// ---------------------------------------------------------------- pipeline
function renderPipeline(run) {
  const stages = T.st.stages; const cur = stages.indexOf(run.stage);
  const cards = stages.map((s, i) => {
    const state = i < cur || run.stage_done[s] && i !== cur ? 'done' : i === cur ? (run.status === 'running' ? 'running' : run.status) : 'waiting';
    const prog = i < cur ? 1 : i === cur ? run.stage_progress || 0 : 0;
    const kv = s === 'imitation'
      ? `<span>accuracy <b>${pct(last(run, 'accuracy'), 1)}</b></span><span>held-out <b>${pct(last(run, 'heldout_accuracy'), 1)}</b></span><span>target <b>${pct(run.settings.imitation.target_accuracy)}</b></span>`
      : `<span>solve rate <b>${pct(last(run, 'eval_solve_rate') ?? last(run, 'solve_rate'))}</b></span><span>vs classical <b>${signedPct(last(run, 'gap_vs_classical'))}</b></span><span>look-aheads <b>${run.settings.selfplay.auto_lookaheads ? (last(run, 'lookaheads') ?? run.settings.selfplay.lookaheads) + ' (auto)' : run.settings.selfplay.lookaheads}</b></span>`;
    const btns = [`<button class="chip ghost" data-act="group" data-g="${s}" aria-pressed="${T.group === s}">Settings</button>`];
    if (i === cur && i + 1 < stages.length) btns.push(`<button class="chip" data-act="advance">Advance to ${STAGE[stages[i + 1]].label.toLowerCase()}</button>`);
    if (i === cur) btns.push(`<button class="chip ghost" data-act="restart_stage">Restart stage</button>`);
    return `<div class="stage" aria-current="${i === cur}">
      <div class="st-head"><span class="st-name">${i + 1} · ${STAGE[s].label}</span><span class="badge ${state === 'running' ? 'ok' : state === 'done' ? '' : state === 'waiting' ? '' : 'warn'}">${state}</span></div>
      <span class="note">${STAGE[s].sub}</span>
      <div class="bar" title="progress toward the stage's finish criterion"><i style="width:${(100 * prog).toFixed(1)}%"></i></div>
      <div class="st-kv">${kv}</div>
      <div class="st-btns">${btns.join('')}</div>
    </div>`;
  }).join('');
  const jobs = T.st.schema.filter((d) => d.group === 'jobs').map((d) => `<label class="job"><span>${esc(d.label)}</span><input type="checkbox" data-act="job" data-k="${d.key}" ${run.settings.jobs[d.key] ? 'checked' : ''}></label>`).join('');
  const common = `<button class="chip ghost" data-act="group" data-g="common" aria-pressed="${T.group === 'common'}">Model and GPU settings</button>`;
  setHTML($('t-pipeline'), cards + `<div class="stage jobs"><div class="st-head"><span class="st-name">Background jobs</span></div><span class="note">run beside both stages</span>${jobs}<div class="st-btns">${common}</div></div>`);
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
    const v = edited ? T.edits[ek] : run.settings[g][d.key];
    let input;
    if (d.type === 'bool') input = `<input type="checkbox" data-g="${g}" data-k="${d.key}" ${v ? 'checked' : ''}>`;
    else if (d.type === 'choice') input = `<select data-g="${g}" data-k="${d.key}">${d.choices.map((c) => `<option ${c === v ? 'selected' : ''}>${esc(c)}</option>`).join('')}</select>`;
    else if (d.type === 'text') input = `<input type="text" data-g="${g}" data-k="${d.key}" value="${esc(v)}" placeholder="${esc(d.placeholder || '')}">`;
    else input = `<input type="number" data-g="${g}" data-k="${d.key}" value="${v}" min="${d.min}" max="${d.max}" step="${d.step}">`;
    return `<label class="t-field${edited ? ' changed' : ''}" id="f-${g}-${d.key}"><span class="lbl"><span>${esc(d.label)}</span><span class="tag ${d.live ? 'live' : 'restart'}">${d.live ? 'live' : 'on restart'}</span></span>${input}</label>`;
  }).join('');
  const tabs = ['imitation', 'selfplay', 'common'].map((x) => `<button class="chip ${x === g ? '' : 'ghost'}" data-act="group" data-g="${x}" aria-pressed="${x === g}">${GROUP_LABEL[x]}</button>`).join('');
  const pending = run.restart_pending.length ? `<span class="badge warn">Waiting for a stage restart: ${esc(run.restart_pending.join(', '))}</span><button class="btn" data-act="restart_stage">Restart stage now</button>` : '';
  setHTML($('t-settings'), `<div class="t-chips" style="margin-bottom:10px">${tabs}<span class="note">Settings of <b>${esc(run.name)}</b>. Live settings reach the trainer at its next check-in; the others when the stage restarts.</span></div>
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
function lineChart(series, markers, yFmt) {
  const W = 640, H = 230, L = 50, R = 12, Tp = 12, B = 26;
  let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
  for (const s of series) for (const [x, y] of s.pts) { x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y); }
  if (!(x1 > x0)) { x1 = x0 + 1; }
  if (!(y1 > y0)) { y1 = y0 + 1; }
  const pad = (y1 - y0) * 0.08; y0 -= pad; y1 += pad;
  const X = (x) => L + (x - x0) / (x1 - x0) * (W - L - R), Y = (y) => Tp + (1 - (y - y0) / (y1 - y0)) * (H - Tp - B);
  const grid = css('--grid'), muted = css('--muted');
  let s = `<svg viewBox="0 0 ${W} ${H}" role="img" aria-label="learning curve">`;
  for (const v of niceTicks(y0, y1, 4)) s += `<line x1="${L}" x2="${W - R}" y1="${Y(v)}" y2="${Y(v)}" stroke="${grid}"/><text x="${L - 6}" y="${Y(v) + 3.5}" text-anchor="end" font-size="10" fill="${muted}" font-family="IBM Plex Mono, monospace">${yFmt(v)}</text>`;
  for (const v of niceTicks(x0, x1, 5)) s += `<text x="${X(v)}" y="${H - 7}" text-anchor="middle" font-size="10" fill="${muted}" font-family="IBM Plex Mono, monospace">${fmtN(v)}</text>`;
  for (const m of markers) if (m.x >= x0 && m.x <= x1) s += `<line x1="${X(m.x)}" x2="${X(m.x)}" y1="${Tp}" y2="${H - B}" stroke="${muted}" stroke-dasharray="2 3" stroke-width="1"><title>${esc(m.label)}</title></line><circle cx="${X(m.x)}" cy="${Tp + 3}" r="3" fill="${css('--brass')}"><title>${esc(m.label)}</title></circle>`;
  for (const se of series) {
    if (!se.pts.length) continue;
    const d = se.pts.map(([x, y], i) => `${i ? 'L' : 'M'}${X(x).toFixed(1)},${Y(y).toFixed(1)}`).join('');
    s += `<path d="${d}" fill="none" stroke="${se.color}" stroke-width="${se.dash ? 1.5 : 2}" ${se.dash ? 'stroke-dasharray="5 4"' : ''}/>`;
  }
  return s + `<text x="${W - R}" y="${H - 7}" text-anchor="end" font-size="10" fill="${muted}" font-family="IBM Plex Sans, sans-serif" dy="-12">step</text></svg>`;
}
function chainOf(run) { const out = [run.id]; let r = run; while (r && r.parent) { out.push(r.parent[0]); r = T.st.runs.find((x) => x.id === r.parent[0]); } return out; }
function renderCurves(run) {
  const fams = new Set();
  for (const r of T.st.runs) for (const k of Object.keys(r.metrics)) if (!k.startsWith('tp.')) fams.add(k.replace(/^heldout_/, ''));
  const list = [...fams].sort();
  if (!T.series || !fams.has(T.series)) T.series = list.includes('accuracy') ? 'accuracy' : list[0];
  setHTML($('t-series'), list.map((f) => `<button class="chip ${f === T.series ? '' : 'ghost'}" data-act="series" data-s="${esc(f)}">${esc(f.replace(/_/g, ' '))}</button>`).join(''));
  const chain = chainOf(run);
  for (const r of T.st.runs) if (T.showRuns[r.id] === undefined) T.showRuns[r.id] = chain.includes(r.id);
  setHTML($('t-runs'), T.st.runs.map((r) => `<button class="chip" data-act="run-toggle" data-r="${esc(r.id)}" aria-pressed="${!!T.showRuns[r.id]}"><i class="dot" style="background:${runColor(r.id)}"></i>${esc(r.name)}</button>`).join('') + '<span class="note">solid = training, dashed = held-out · markers = setting and stage changes</span>');
  if (!T.series) { setHTML($('t-curves'), '<div class="t-empty">No learning curves yet: start the run and connect a trainer.</div>'); return; }
  const series = []; const markers = [];
  for (const r of T.st.runs) {
    if (!T.showRuns[r.id]) continue;
    const col = css(runColor(r.id).slice(4, -1));
    for (const [k, dash] of [[T.series, false], ['heldout_' + T.series, true]]) {
      const m = r.metrics[k]; if (m && m.length) series.push({ color: col, dash, pts: m.map((p) => [p.step, p.v]) });
    }
  }
  for (const r of T.st.runs) {
    if (!T.showRuns[r.id]) continue;
    const ref = r.metrics[T.series] || [];
    if (!ref.length) continue;
    const t0 = ref[0].t, t1 = ref[ref.length - 1].t;
    for (const l of r.log) {
      if (!['setting', 'stage', 'control'].includes(l.kind) || l.t < t0 || l.t > t1) continue;
      let best = ref[0]; for (const p of ref) if (Math.abs(p.t - l.t) < Math.abs(best.t - l.t)) best = p;
      markers.push({ x: best.step, label: `${r.name} · ${clock(l.t)} ${l.msg}` });
    }
  }
  const isFrac = /accuracy|agreement|rate|gap|share|solved/.test(T.series);
  setHTML($('t-curves'), series.length ? lineChart(series, markers, (v) => isFrac ? (100 * v).toFixed(0) + '%' : (+v).toFixed(2)) : '<div class="t-empty">No data for this metric on the selected runs.</div>');
}

// ---------------------------------------------------------------- results
function renderResults(run) {
  const cks = run.checkpoints.slice().reverse().slice(0, 40);
  const withEval = cks.find((c) => c.eval);
  if (!T.selCkpt || !run.checkpoints.some((c) => c.id === T.selCkpt)) T.selCkpt = withEval ? withEval.id : (cks[0] && cks[0].id);
  const sim = cks.some((c) => c.eval && c.eval.simulated);
  setHTML($('t-results-note'), sim ? 'numbers from the simulated trainer' : '');
  if (!cks.length) { setHTML($('t-results'), '<div class="t-empty">No checkpoints yet.</div>'); return; }
  const showAll = T.allCkpts || cks.length <= 12;
  const shown = showAll ? cks : cks.filter((c, i) => i < 12 || c.id === T.selCkpt || c.promoted);
  const more = showAll ? (cks.length > 12 ? `<tr><td colspan="7"><button data-act="ckpts-less">Show only the newest 12</button></td></tr>` : '')
    : `<tr><td colspan="7"><button data-act="ckpts-all">Show all ${cks.length} checkpoints</button></td></tr>`;
  const rows = shown.map((c) => {
    const e = c.eval || {};
    return `<tr aria-selected="${c.id === T.selCkpt}"><td>${esc(c.id)}${c.promoted ? ' <span class="tag live">neural solver</span>' : ''}</td><td>${esc(c.stage)}</td><td class="num">${fmtN(c.step)}</td>
      <td class="num">${pct(e.solve_rate)}</td><td class="num">${signedPct(e.median_gap_classical)}</td><td class="num">${signedPct(e.median_gap_record)}</td>
      <td><button data-act="ckpt" data-id="${esc(c.id)}">Show</button> <button data-act="branch" data-id="${esc(c.id)}" title="start a new run from this checkpoint with the current settings">Branch</button> <button data-act="promote" data-id="${esc(c.id)}" ${c.promoted ? 'disabled' : ''}>Use for solver</button> <button data-act="test-open" data-id="${esc(c.id)}" title="run this checkpoint on puzzles you choose">Test</button></td></tr>`;
  }).join('') + more;
  const sel = run.checkpoints.find((c) => c.id === T.selCkpt);
  let detail = '';
  if (sel && sel.eval && sel.eval.puzzles) {
    const pr = sel.eval.puzzles.map((p) => {
      const rel = (a, b) => (a != null && b) ? (a - b) / b : null;
      const cell = (g) => `<td class="num" style="color:${g == null ? 'inherit' : g <= 0 ? 'var(--good)' : 'var(--bad)'}">${signedPct(g)}</td>`;
      return `<tr><td class="name">${esc(p.name)}<span class="pid">${esc(p.pid || '')}</span></td>${p.neural == null ? '<td class="num unsolved">unsolved</td>' : `<td class="num">${p.neural}</td>`}<td class="num">${p.classical ?? '–'}</td><td class="num">${p.record ?? '–'}</td>${cell(rel(p.neural, p.classical))}${cell(rel(p.neural, p.record))}</tr>`;
    }).join('');
    const ev = sel.eval;
    const how = `Sum = cost + cycles + area, <b>lower is better</b>. <b>Neural</b>: this checkpoint's greedy search${ev.lookaheads ? ` (${ev.lookaheads} look-aheads per move)` : ''} on ${ev.layouts_per_puzzle ? ev.layouts_per_puzzle + ' sampled layouts + ' : 'sampled layouts and '}the classical solver's layout; best Sum found. <b>Classical</b>: ${esc(ev.classical_runner || 'Hybrid')} given ${ev.classical_ms ? (ev.classical_ms / 1000) + ' s' : 'a short budget'} per puzzle, run once. <b>vs</b> columns: (neural − other) / other: <span class="worse">+ network worse</span>, <span class="better">− network better</span>. None of these puzzles was used in training.`;
    detail = `<div class="panel-head"><h2>${esc(sel.id)} on held-out puzzles</h2></div><p class="t-howto">${how}</p><div class="t-table-wrap"><table class="t-table"><thead><tr><th>Puzzle</th><th class="num">Neural Sum</th><th class="num">Best classical</th><th class="num">Record</th><th class="num">vs classical</th><th class="num">vs record</th></tr></thead><tbody>${pr}</tbody></table></div>`;
  }
  const recs = run.records.length ? run.records.map((r) => `<li>${esc(r.pid)}: Sum ${esc(r.sum)} ${r.verified_by ? '(verified by ' + esc(r.verified_by) + ')' : ''}</li>`).join('') : '<li class="note">No new records yet. Records only count after omsim confirms them.</li>';
  setHTML($('t-results'), `<div class="t-table-wrap"><table class="t-table"><thead><tr><th>Checkpoint</th><th>Stage</th><th class="num">Step</th><th class="num">Solve rate</th><th class="num">vs classical</th><th class="num">vs record</th><th></th></tr></thead><tbody>${rows}</tbody></table></div>${detail}<div class="panel-head"><h2>New records</h2></div><ul class="t-records">${recs}</ul>`);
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
  html += `<div class="gpu"><span class="g-name">CPU · ${T.st.cores} cores</span><span class="g-role">simulation + search</span>
    <div class="g-kv"><span>busy <b>${(+sys.cpuPct || 0).toFixed(0)}%</b></span><span>RAM <b>${ram}</b></span>${tsys.actors ? `<span>actors <b>${tsys.actors}</b></span>` : ''}${tsys.replayFill != null ? `<span>replay buffer <b>${pct(tsys.replayFill)}</b></span>` : ''}</div>${spark(sys.cpuHist, css('--brass'), 100)}</div>`;
  setHTML($('t-hw'), html);
}
function renderThroughput(run) {
  const tp = run.throughput || {};
  const keys = Object.keys(TP_LABEL).filter((k) => tp[k] != null);
  if (!keys.length) { setHTML($('t-tp'), '<div class="t-empty">Throughput appears while the trainer runs.</div>'); return; }
  let html = keys.map((k) => { const s = (run.metrics['tp.' + k] || []).slice(-120).map((p) => p.v); return `<div class="tile"><small>${TP_LABEL[k]}</small><b>${fmtN(tp[k], 1)}</b>${spark(s, css('--accent'))}</div>`; }).join('');
  if (tp.attempts_per_s != null) html += `<div class="tile"><small>Self-play attempts per day</small><b>${fmtN(tp.attempts_per_s * 86400)}</b><span class="note">at the current rate</span></div>`;
  setHTML($('t-tp'), `<div class="tiles">${html}</div>`);
}
function renderData(run) {
  const d = run.data || {}; const m = run.settings.imitation;
  const tot = (m.mix_leaderboard + m.mix_solver + m.mix_hindsight) || 1;
  const parts = [['Leaderboard', m.mix_leaderboard, '--c-planner-3', d.leaderboard], ['Solver results', m.mix_solver, '--c-evolution-2', d.solver], ['Hindsight', m.mix_hindsight, '--c-nrpa-1', d.hindsight]];
  const bar = parts.map(([, w, c]) => `<i style="width:${(100 * w / tot).toFixed(1)}%;background:var(${c})"></i>`).join('');
  const rows = parts.map(([n, w, c, cnt]) => `<dt><i class="dot" style="background:var(${c})"></i>${n}</dt><dd>${pct(w / tot)} of samples · ${fmtN(cnt)} examples</dd>`).join('');
  const cur = d.curriculum ? `<dt>Curriculum</dt><dd>difficulty ${d.curriculum[0]}–${d.curriculum[1]}${run.settings.selfplay.auto_curriculum ? " (auto)" : ""} · ${pct(run.settings.selfplay.leaderboard_share)} leaderboard puzzles</dd>` : '';
  const rep = d.replay_fill != null ? `<dt>Replay buffer</dt><dd>${pct(d.replay_fill)} of ${fmtN(run.settings.common.replay_buffer)} states</dd>` : '';
  setHTML($('t-data'), `<div class="mix" title="sampling mix used by the imitation stage">${bar}</div><dl class="t-kv">${rows}${cur}${rep}</dl>`);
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
function renderTests(run) {
  const f = T.testFor && run.checkpoints.some((c) => c.id === T.testFor) ? T.testFor : null;
  setHTML($('t-testform'), !f ? '' : `<div class="t-testform">
    <label>Checkpoint<b style="font-size:13px;text-transform:none;letter-spacing:0;color:var(--ink)">${esc(f)}</b></label>
    <label>Puzzles<select id="tt-set"><option value="heldout">held-out puzzles (as in evaluation)</option><option value="generated">generated set (Race tab)</option><option value="leaderboard">all leaderboard puzzles</option><option value="one">one puzzle…</option></select></label>
    <label class="grow" id="tt-one-wrap" hidden>Puzzle<select id="tt-one">${puzzleOptions()}</select></label>
    <label title="search simulations per move: more = better solutions, slower">Look-aheads<input id="tt-la" type="number" min="1" max="1024" value="${Math.max(32, run.settings.selfplay.lookaheads * 2)}"></label>
    <label title="part layouts tried per puzzle; the network writes a program for each">Layouts / puzzle<input id="tt-lay" type="number" min="1" max="256" value="8"></label>
    <button class="btn primary" data-act="test-run" data-id="${esc(f)}">Run test</button><button class="btn" data-act="test-close">Cancel</button></div>`);
  const tests = (run.tests || []).slice().reverse();
  if (!tests.length) { setHTML($('t-tests'), f ? '' : '<div class="t-empty">No tests yet.</div>'); return; }
  const badge = (st) => `<span class="badge ${st === 'done' ? 'ok' : st === 'failed' ? 'bad' : st === 'running' || st === 'stopping' ? 'warn' : ''}">${esc(st)}</span>`;
  setHTML($('t-tests'), tests.map((t) => {
    const active = ['queued', 'running', 'stopping'].includes(t.status);
    const solved = (t.results || []).filter((r) => r.neural != null).length;
    const open = T.openTest === t.id;
    const head = `<div class="t-test-head">${badge(t.status)}<b>${esc(t.id)}</b><span class="grow">${esc(t.checkpoint)} on ${esc(t.label)} · ${t.lookaheads} look-aheads · ${t.layouts} layouts${t.total ? ` · ${t.done}/${t.total} puzzles, ${solved} solved` : ''}${t.message ? ' · ' + esc(t.message) : ''}</span>
      ${active ? `<button data-act="test-stop" data-id="${esc(t.id)}">Stop</button>` : `<button data-act="test-del" data-id="${esc(t.id)}">Remove</button>`}
      ${(t.results || []).length ? `<button data-act="test-toggle" data-id="${esc(t.id)}">${open ? 'Hide' : 'Show'} results</button>` : ''}</div>`;
    const prog = active && t.total ? `<div class="t-prog"><i style="width:${(100 * t.done / t.total).toFixed(1)}%"></i></div>` : '';
    let table = '';
    if (open && t.results && t.results.length) {
      const rel = (a, b) => (a != null && b) ? (a - b) / b : null;
      const cell = (g) => `<td class="num" style="color:${g == null ? 'inherit' : g <= 0 ? 'var(--good)' : 'var(--bad)'}">${signedPct(g)}</td>`;
      const rows = t.results.map((r) => `<tr><td class="name">${esc(r.name)}<span class="pid">${esc(r.pid)}</span></td>${r.neural == null ? `<td class="num unsolved">${r.note ? esc(r.note) : 'unsolved'}</td>` : `<td class="num">${r.neural}</td>`}<td class="num">${r.classical ?? '–'}</td><td class="num">${r.record ?? '–'}</td>${cell(rel(r.neural, r.classical))}${cell(rel(r.neural, r.record))}
        <td>${r.neural != null ? `<button data-act="test-replay" data-test="${esc(t.id)}" data-pid="${esc(r.pid)}">Replay</button> <a href="/api/train/solution?run=${encodeURIComponent(run.id)}&test=${encodeURIComponent(t.id)}&pid=${encodeURIComponent(r.pid)}">.solution</a>` : ''}</td></tr>`).join('');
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
  if (['start', 'pause', 'stop', 'advance', 'restart_stage'].includes(a)) control({ action: a === 'start' && run.status !== 'running' ? 'start' : a, run: run.id });
  else if (a === 'group') { T.group = el.dataset.g; T.formKey = T.formKey.replace(/:[^:]*:[^:]*$/, ':x:x'); $('t-settings').dataset.h = ''; render(); }
  else if (a === 'apply') applyEdits();
  else if (a === 'discard') { T.edits = {}; T.formKey = ''; $('t-settings').dataset.h = ''; render(); }
  else if (a === 'series') { T.series = el.dataset.s; render(); }
  else if (a === 'run-toggle') { T.showRuns[el.dataset.r] = !T.showRuns[el.dataset.r]; render(); }
  else if (a === 'ckpt') { T.selCkpt = el.dataset.id; render(); }
  else if (a === 'branch') control({ action: 'branch', run: run.id, checkpoint: el.dataset.id }).then((ok) => ok && OL().toast('New run started from ' + el.dataset.id));
  else if (a === 'promote') control({ action: 'promote', run: run.id, checkpoint: el.dataset.id });
  else if (a === 'test-open') { T.testFor = el.dataset.id; render(); $('t-testform').scrollIntoView({ block: 'nearest', behavior: 'smooth' }); }
  else if (a === 'test-close') { T.testFor = null; render(); }
  else if (a === 'ckpts-all' || a === 'ckpts-less') { T.allCkpts = a === 'ckpts-all'; render(); }
  else if (a === 'test-run') {
    const set = $('tt-set').value;
    const puzzles = set === 'one' ? [$('tt-one').value] : set;
    control({ action: 'test', run: run.id, checkpoint: el.dataset.id, puzzles, lookaheads: +$('tt-la').value, layouts: +$('tt-lay').value })
      .then((ok) => { if (ok) { T.testFor = null; render(); OL().toast('Test queued: the trainer runs it next (between training steps)'); } });
  }
  else if (a === 'test-stop') control({ action: 'test_stop', run: run.id, test: el.dataset.id });
  else if (a === 'test-del') control({ action: 'test_delete', run: run.id, test: el.dataset.id });
  else if (a === 'test-toggle') { T.openTest = T.openTest === el.dataset.id ? null : el.dataset.id; render(); }
  else if (a === 'test-replay') {
    const t = (run.tests || []).find((x) => x.id === el.dataset.test); const r = t && t.results.find((x) => x.pid === el.dataset.pid);
    if (r && r.solution) { T.forced = { pid: r.pid, solution: r.solution, steps: [], note: `${t.id}: ${t.checkpoint} on ${r.name}`, sum: r.neural, cost: r.cost, cycles: r.cycles, area: r.area }; render(); $('t-cv').scrollIntoView({ block: 'center', behavior: 'smooth' }); }
  }
  else if (a === 'live') { T.forced = null; T.playKey = null; render(); }
});
document.addEventListener('change', (e) => {
  const el = e.target;
  if (!el.closest || !el.closest('#training')) return;
  if (el.dataset.act === 'select-run') { T.formKey = ''; T.edits = {}; T.series = null; control({ action: 'select', run: el.value }); }
  else if (el.dataset.act === 'job') control({ action: 'settings', run: T.st.active, settings: { jobs: { [el.dataset.k]: el.checked } } });
  else if (el.id === 'tt-set') $('tt-one-wrap').hidden = el.value !== 'one';
  else if (el.closest('#t-testform')) return;
  else onInput(e);
});
document.addEventListener('input', (e) => { if (e.target.closest && e.target.closest('#t-settings')) onInput(e); });

window.OLTrain = {
  visible(v) {
    T.visible = v;
    clearInterval(T.timer); T.timer = null;
    if (v) { poll(); T.timer = setInterval(poll, 1000); if (!T.raf) T.raf = requestAnimationFrame(frame); }
  },
};
if (window.OL && window.OL.state && window.OL.state.tab === 'training') window.OLTrain.visible(true);
})();
