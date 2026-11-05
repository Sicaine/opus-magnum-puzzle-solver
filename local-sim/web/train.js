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
  renderStatus(run); renderPipeline(run); renderSettings(run); renderCurves(run); renderProgress(run); renderResults(run); redrawHover();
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
      : `<span>held-out solved <b>${pct(last(run, 'eval_solve_rate'))}</b></span><span>vs classical <b>${signedPct(last(run, 'gap_vs_classical'))}</b></span><span>look-aheads <b>${last(run, 'lookaheads') ?? run.settings.selfplay.lookaheads}</b></span>`;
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
// series: { color, dash, name, pts: [[x, y, { t, info }], ...], area, dots }; opts: { id, refs: [{ y, label, color }], band: [[x, lo, hi], ...], tickFmt }
function lineChart(series, markers, yFmt, opts) {
  const o = opts || {}, W = 640, H = o.height || 230, L = 50, R = 12, Tp = 12, B = 26;
  let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
  for (const s of series) for (const [x, y] of s.pts) { x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y); }
  for (const r of o.refs || []) { y0 = Math.min(y0, r.y); y1 = Math.max(y1, r.y); }
  for (const [x, lo, hi] of o.band || []) { x1 = Math.max(x1, x); y0 = Math.min(y0, lo); y1 = Math.max(y1, hi); }
  if (!(x1 > x0)) { x1 = x0 + 1; }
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
  for (const m of markers) if (m.x >= x0 && m.x <= x1) s += `<line x1="${X(m.x)}" x2="${X(m.x)}" y1="${Tp}" y2="${H - B}" stroke="${muted}" stroke-dasharray="2 3" stroke-width="1"/><circle cx="${X(m.x)}" cy="${Tp + 3}" r="3" fill="${css('--brass')}"/>`;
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

function chainOf(run) { const out = [run.id]; let r = run; while (r && r.parent) { out.push(r.parent[0]); r = T.st.runs.find((x) => x.id === r.parent[0]); } return out; }
function renderCurves(run) {
  const fams = new Set();
  for (const r of T.st.runs) for (const k of Object.keys(r.metrics)) if (!k.startsWith('tp.')) fams.add(k.replace(/^heldout_/, ''));
  const list = [...fams].sort();
  if (!T.series || !fams.has(T.series)) T.series = list.includes('selfplay_solved') ? 'selfplay_solved' : list.includes('accuracy') ? 'accuracy' : list[0];
  setHTML($('t-series'), list.map((f) => `<button class="chip ${f === T.series ? '' : 'ghost'}" data-act="series" data-s="${esc(f)}">${esc(f.replace(/_/g, ' '))}</button>`).join(''));
  const chain = chainOf(run);
  for (const r of T.st.runs) if (T.showRuns[r.id] === undefined) T.showRuns[r.id] = chain.includes(r.id);
  setHTML($('t-runs'), T.st.runs.map((r) => `<button class="chip" data-act="run-toggle" data-r="${esc(r.id)}" aria-pressed="${!!T.showRuns[r.id]}"><i class="dot" style="background:${runColor(r.id)}"></i>${esc(r.name)}</button>`).join('') + `<span class="note">solid = training, dashed = held-out · brass dots = setting and stage changes</span>` + [[0, 'All steps'], [20000, 'Last 20k'], [5000, 'Last 5k']].map(([n, l]) => `<button class="chip ${T.range === n ? '' : 'ghost'}" data-act="range" data-n="${n}">${l}</button>`).join(''));
  if (!T.series) { setHTML($('t-curves'), '<div class="t-empty">No learning curves yet: start the run and connect a trainer.</div>'); return; }
  const series = []; const markers = [];
  for (const r of T.st.runs) {
    if (!T.showRuns[r.id]) continue;
    const col = css(runColor(r.id).slice(4, -1));
    for (const [k, dash] of [[T.series, false], ['heldout_' + T.series, true]]) {
      const m = r.metrics[k]; if (m && m.length) series.push({ color: col, dash, name: r.name + (dash ? ' held-out' : ''), area: !dash && series.length === 0, hideEnd: false, pts: m.map((p) => [p.step, p.v, { t: p.t }]) });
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
  if (T.range) {
    const end = Math.max(...series.flatMap((x) => x.pts.length ? [x.pts[x.pts.length - 1][0]] : [-Infinity]));
    for (const x of series) x.pts = x.pts.filter((p) => p[0] >= end - T.range);
  }
  const isFrac = /accuracy|agreement|rate|gap|share|recall|solved|^acc_/.test(T.series);
  const fmt = (v) => isFrac ? (100 * v).toFixed(Math.abs(v) < 0.1 ? 2 : 1) + '%' : Math.abs(v) >= 100 ? (+v).toFixed(0) : (+(+v).toPrecision(3)).toString();
  const tick = (v) => isFrac ? (100 * v).toFixed(0) + '%' : (+(+v).toPrecision(3)).toString();
  const shown = series.filter((x) => x.pts.length);
  setHTML($('t-curves'), shown.length ? lineChart(shown, markers, fmt, { id: 'curves', tickFmt: tick, label: 'learning curve' }) : '<div class="t-empty">No data for this metric on the selected runs.</div>');
  setHTML($('t-legend'), shown.map((x) => {
    const v = x.pts.map((p) => p[1]);
    return `<span><i style="border-color:${x.color};${x.dash ? 'border-top-style:dashed' : ''}"></i>${esc(x.name)}: now <b>${fmt(v[v.length - 1])}</b> · min <b>${fmt(Math.min(...v))}</b> · max <b>${fmt(Math.max(...v))}</b></span>`;
  }).join(''));
}

// ---------------------------------------------------------------- real progress: held-out solved, against classical, with a projection
function evalStats(c) {
  const e = c.eval, rows = e.puzzles || [];
  const isLb = (p) => String(p.pid || '').startsWith('lb:'), n = (f) => rows.filter(f).length;
  return { id: c.id, step: c.step, t: c.t, stage: c.stage, solved: n((p) => p.neural != null), total: rows.length, gen: n((p) => p.neural != null && !isLb(p)), genT: n((p) => !isLb(p)),
    lb: n((p) => p.neural != null && isLb(p)), lbT: n(isLb), classical: n((p) => p.classical != null), beat: n((p) => p.neural != null && p.classical != null && p.neural <= p.classical),
    sampled: e.solved_sampled != null ? e.solved_sampled : n((p) => p.layout === 'sampled'), onSolver: e.solved_solver_layouts, attempts: e.attempts, attemptsSolved: e.attempts_solved, gap: e.median_gap_classical, record: e.median_gap_record, look: e.lookaheads, rate: e.solve_rate };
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
function renderProgress(run) {
  const ev = run.checkpoints.filter((c) => c.eval && c.eval.puzzles && c.eval.puzzles.length).map(evalStats);
  if (!ev.length) { setHTML($('t-score'), '<div class="t-empty">The first evaluation arrives with the first checkpoint.</div>'); setHTML($('t-score-chart'), ''); return; }
  const cur = ev[ev.length - 1], prev = ev[ev.length - 2], top = ev.reduce((a, b) => (b.solved >= a.solved ? b : a));
  const d = prev ? cur.solved - prev.solved : null;
  const tr = trend(ev), speed = (run.throughput && run.throughput.train_steps_per_s) || 0, ahead = 20000;
  let verdict, cls = '', proj = '–', projNote = 'needs 4 evaluations';
  if (cur.solved >= cur.classical) { verdict = `The network solves as many held-out puzzles as the classical solver.`; cls = 'good'; }
  if (tr) {
    const at = Math.max(0, Math.min(cur.total, tr.icpt + tr.slope * (cur.step + ahead)));
    proj = `${at.toFixed(0)}<span class="note"> ±${tr.noise.toFixed(1)}</span>`;
    projNote = `after ${fmtN(ahead)} more steps${speed ? ' (about ' + dur(ahead / speed) + ')' : ''}`;
    if (!tr.real) verdict = verdict || `<b>No reliable trend.</b> <span>The last ${tr.n} evaluations moved ${tr.gain >= 0 ? '+' : ''}${tr.gain.toFixed(1)} puzzles, within the usual scatter of ±${tr.noise.toFixed(1)}. Treat the projection as flat.</span>`;
    else if (tr.slope > 0) {
      const need = cur.classical - cur.solved, steps = need / tr.slope;
      verdict = verdict || `<b>Improving:</b> <span>about +${(tr.slope * 10000).toFixed(1)} puzzles per 10k steps. If that holds, it reaches the classical ${cur.classical} in about ${fmtN(steps)} steps${speed ? ' (' + dur(steps / speed) + ')' : ''}. A trend rarely stays straight.</span>`;
      cls = cls || 'good';
    } else { verdict = verdict || `<b>Falling:</b> <span>about ${(tr.slope * 10000).toFixed(1)} puzzles per 10k steps over the last ${tr.n} evaluations.</span>`; cls = 'bad'; }
  } else verdict = verdict || `<span>${ev.length} evaluation${ev.length > 1 ? 's' : ''} so far; a projection needs at least 4.</span>`;
  const delta = d == null ? 'first evaluation' : d === 0 ? 'same as the previous evaluation' : `<span class="${d > 0 ? 'up' : 'down'}">${d > 0 ? '+' : ''}${d}</span> since the previous evaluation`;
  setHTML($('t-score'), `<div class="t-score">
    <div class="big"><small>Held-out puzzles solved</small><b>${cur.solved}<span> / ${cur.total}</span></b><div class="t-gauge" title="the mark is the classical solver"><i style="width:${(100 * cur.solved / cur.total).toFixed(1)}%"></i><u style="left:${(100 * cur.classical / cur.total).toFixed(1)}%"></u></div><span class="note">${delta} · ${esc(cur.id)}</span></div>
    <div><small>Classical solver</small><b>${cur.classical}</b><span class="note">the number to beat</span></div>
    <div><small>Best so far</small><b>${top.solved}</b><span class="note">${esc(top.id)} · step ${fmtN(top.step)}</span></div>
    <div><small>Equal or better Sum</small><b>${cur.beat}</b><span class="note">of ${cur.solved} solved, vs classical</span></div>
    <div><small>Projected</small><b>${proj}</b><span class="note">${projNote}</span></div>
  </div><div class="t-verdict ${cls}">${verdict}</div>`);
  const info = (e) => [`${e.id} · ${e.stage}`, `generated ${e.gen}/${e.genT} · leaderboard ${e.lb}/${e.lbT}`, e.onSolver != null ? `${e.sampled} solved on sampled layouts · ${e.onSolver} on solver layouts · ${e.attemptsSolved}/${e.attempts} attempts` : `${e.sampled} won on sampled layouts`, `median Sum vs classical ${signedPct(e.gap)}`, ...(e.look ? [`${e.look} look-aheads`] : [])];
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
  setHTML($('t-score-chart'), lineChart(series, [], num, { id: 'score', height: 200, floor: 0, band, bandColor: accent, refs: [{ y: cur.classical, label: `Classical ${cur.classical}`, color: css('--bad') }], tickFmt: (v) => String(+(+v).toFixed(1)), label: 'held-out puzzles solved by evaluation' }));
}

// ---------------------------------------------------------------- results
function renderResults(run) {
  const cks = run.checkpoints.slice().reverse().slice(0, 40);
  const withEval = cks.find((c) => c.eval);
  if (!T.selCkpt || !run.checkpoints.some((c) => c.id === T.selCkpt)) T.selCkpt = withEval ? withEval.id : (cks[0] && cks[0].id);
  const sim = cks.some((c) => c.eval && c.eval.simulated);
  setHTML($('t-results-note'), sim ? 'numbers from the simulated trainer' : '');
  if (!cks.length) { setHTML($('t-results'), '<div class="t-empty">No checkpoints yet.</div>'); return; }
  const showAll = T.allCkpts || cks.length <= 8;
  const shown = showAll ? cks : cks.filter((c, i) => i < 8 || c.id === T.selCkpt || c.promoted);
  const more = showAll ? (cks.length > 8 ? `<tr><td colspan="9"><button data-act="ckpts-less">Show only the newest 8</button></td></tr>` : '')
    : `<tr><td colspan="9"><button data-act="ckpts-all">Show all ${cks.length} checkpoints</button></td></tr>`;
  const bestSolved = Math.max(0, ...cks.filter((c) => c.eval && c.eval.puzzles).map((c) => evalStats(c).solved));
  const newest = withEval && withEval.id;
  const rows = shown.map((c) => {
    const e = c.eval || {}, st = e.puzzles ? evalStats(c) : null;
    const open = T.showDetail && c.id === T.selCkpt;
    return `<tr class="${c.id === newest ? 'current' : ''}" aria-selected="${open}"><td>${esc(c.id)}${c.promoted ? ' <span class="tag live">neural solver</span>' : ''}${st && st.solved === bestSolved ? ' <span class="tag live">best</span>' : ''}</td><td>${esc(c.stage)}</td><td class="num">${fmtN(c.step)}</td>
      <td class="num solved">${st ? `<b>${st.solved}</b> <span class="sub">/ ${st.total}</span>` : '–'}</td><td class="num">${st ? `${st.gen}<span class="sub"> gen</span> ${st.lb}<span class="sub"> lb</span>` : '–'}</td><td class="num">${st ? st.beat : '–'}</td><td class="num">${signedPct(e.median_gap_classical)}</td><td class="num">${signedPct(e.median_gap_record)}</td>
      <td><button data-act="ckpt" data-id="${esc(c.id)}" ${st ? '' : 'disabled'}>${open ? 'Hide' : 'Puzzles'}</button> <button data-act="branch" data-id="${esc(c.id)}" title="start a new run from this checkpoint with the current settings">Branch</button> <button data-act="promote" data-id="${esc(c.id)}" ${c.promoted ? 'disabled' : ''}>Use for solver</button> <button data-act="test-open" data-id="${esc(c.id)}" title="run this checkpoint on puzzles you choose">Test</button></td></tr>`;
  }).join('') + more;
  const sel = run.checkpoints.find((c) => c.id === T.selCkpt);
  let detail = '';
  if (T.showDetail && sel && sel.eval && sel.eval.puzzles) {
    const pr = sel.eval.puzzles.map((p) => {
      const rel = (a, b) => (a != null && b) ? (a - b) / b : null;
      const cell = (g) => `<td class="num" style="color:${g == null ? 'inherit' : g <= 0 ? 'var(--good)' : 'var(--bad)'}">${signedPct(g)}</td>`;
      return `<tr><td class="name">${esc(p.name)}<span class="pid">${esc(p.pid || '')}</span></td>${p.neural == null ? '<td class="num unsolved">unsolved</td>' : `<td class="num">${p.neural}</td>`}<td class="num">${p.classical ?? '–'}</td><td class="num">${p.record ?? '–'}</td>${cell(rel(p.neural, p.classical))}${cell(rel(p.neural, p.record))}</tr>`;
    }).join('');
    const ev = sel.eval;
    const how = `Sum = cost + cycles + area, <b>lower is better</b>. <b>Neural</b>: this checkpoint's greedy search${ev.lookaheads ? ` (${ev.lookaheads} look-aheads per move)` : ''} on ${ev.layouts_per_puzzle ? ev.layouts_per_puzzle + ' sampled layouts + ' : 'sampled layouts and '}the classical solvers' layouts; best Sum found. <b>Classical</b>: ${esc(ev.classical_runner || 'Hybrid')}, given ${ev.classical_ms ? (ev.classical_ms / 1000) + ' s' : 'a short budget'} per puzzle, run once. <b>vs</b> columns: (neural − other) / other: <span class="worse">+ network worse</span>, <span class="better">− network better</span>. None of these puzzles was used in training.`;
    detail = `<div class="panel-head"><h2>${esc(sel.id)} on held-out puzzles</h2></div><p class="t-howto">${how}</p><div class="t-table-wrap"><table class="t-table"><thead><tr><th>Puzzle</th><th class="num">Neural Sum</th><th class="num">Best classical</th><th class="num">Record</th><th class="num">vs classical</th><th class="num">vs record</th></tr></thead><tbody>${pr}</tbody></table></div>`;
  }
  const recs = run.records.length ? run.records.map((r) => `<li>${esc(r.pid)}: Sum ${esc(r.sum)} ${r.verified_by ? '(verified by ' + esc(r.verified_by) + ')' : ''}</li>`).join('') : '<li class="note">No new records yet. Records only count after omsim confirms them.</li>';
  setHTML($('t-results'), `<div class="t-table-wrap"><table class="t-table"><thead><tr><th>Checkpoint</th><th>Stage</th><th class="num">Step</th><th class="num">Solved</th><th class="num">Split</th><th class="num" title="solved with a Sum equal to or better than the classical solver">Equal or better</th><th class="num">vs classical</th><th class="num">vs record</th><th></th></tr></thead><tbody>${rows}</tbody></table></div>${detail}<div class="panel-head"><h2>New records</h2></div><ul class="t-records">${recs}</ul>`);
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
  else if (a === 'ckpt') { T.showDetail = !(T.showDetail && T.selCkpt === el.dataset.id); T.selCkpt = el.dataset.id; render(); }
  else if (a === 'range') { T.range = +el.dataset.n; render(); }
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
