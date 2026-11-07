// Opus Lab (local): the web UI of the Rust server. The server runs the solvers on every core; this
// page polls /api/state, replays solutions with the JS engine (/engine.js) and sends control changes.
(function () {
'use strict';
const OM = window.OM;
const $ = (id) => document.getElementById(id);
const css = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
const store = { get(k, d) { try { const v = localStorage.getItem(k); return v == null ? d : JSON.parse(v); } catch (e) { return d; } }, set(k, v) { try { localStorage.setItem(k, JSON.stringify(v)); } catch (e) { /* ignore */ } } };
const FAM_NAMES = { planner: 'Planner', evolution: 'Evolution', hybrid: 'Hybrid', nrpa: 'Monte Carlo', width: 'Width', pipeline: 'Pipeline' };
let RUNNERS = {}, FAMILIES = [];
const S = {
  tab: 'race', info: null, sets: {}, set: 'lb', sel: store.get('opuslab.local.sel', null), full: {}, results: {}, stats: {}, listSums: {},
  running: true, mode: 'focus', enabled: {}, lineupIds: [], compare: null, view: 'best', threads: 0, threadsInUse: 0, cores: 0,
  rate: 0, busy: 0, uptime: 0, saved: 0, showUnsupported: store.get('opuslab.local.unsup', false),
  play: { frames: null, rt: null, t: 0, playing: true, last: 0, key: null, sol: null, score: null, via: '' },
};
const lineup = () => S.lineupIds.map((id) => RUNNERS[id]).filter(Boolean);
async function api(path, body) {
  const r = await fetch(path, body ? { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) } : {});
  if (!r.ok) throw new Error(await r.text());
  return r.json();
}
async function control(c) { try { await api('/api/control', c); await poll(); } catch (e) { toast('Server: ' + e.message); } }
const summaries = () => (S.sets[S.set] || []).concat(S.set !== 'imported' ? (S.sets.imported || []) : []);
const visiblePuzzles = () => summaries().filter((p) => S.showUnsupported || p.supported);
const summaryOf = (id) => Object.values(S.sets).flat().find((p) => p.id === id);
function age(date) {
  if (!date) return '';
  const days = (Date.now() - new Date(date + 'T00:00:00Z').getTime()) / 86400000;
  return days > 365 ? (days / 365.25).toFixed(1) + ' y' : Math.round(days) + ' d';
}
async function loadFull(id) {
  if (!id || S.full[id]) return;
  try { const p = await api('/api/puzzle?id=' + encodeURIComponent(id)); const s = summaryOf(id); if (s && s.lb) p.lb = s.lb; S.full[id] = p; } catch (e) { /* ignore */ }
}
function bestOf(pid) {
  let best = null, who = null;
  // every version: an older one can hold the best machine
  for (const id of Object.keys(RUNNERS)) { const r = S.results[id] && S.results[id][pid]; if (r && r.best && (!best || r.best.score.sum < best.score.sum)) { best = r.best; who = id; } }
  return { best, who };
}
// A column's Sum: the runner's own when comparing versions, otherwise the best of its family.
function columnSum(sums, a) {
  if (S.compare) return sums[a.id];
  let v;
  for (const id of Object.keys(sums)) if (RUNNERS[id] && RUNNERS[id].fam === a.fam && (v === undefined || sums[id] < v)) v = sums[id];
  return v;
}
// ---------------------------------------------------------------- polling
let polling = false;
async function poll() {
  if (polling) return; polling = true;
  try {
    const st = await api('/api/state?pid=' + encodeURIComponent(S.sel || ''));
    const c = st.config;
    S.running = c.running; S.mode = c.mode; S.enabled = c.enabled; S.lineupIds = c.lineup; S.compare = c.compare; S.threads = c.threads; S.set = c.set;
    S.threadsInUse = st.threadsInUse; S.cores = st.cores; S.rate = st.evalsPerSec; S.busy = st.busySeconds; S.uptime = st.uptime; S.saved = st.saved;
    if (!S.sel) { S.sel = c.focus; }
    S.listSums = st.list || {};
    for (const rid of Object.keys(RUNNERS)) {
      const r = st.runners[rid];
      S.results[rid] = S.results[rid] || {}; S.stats[rid] = S.stats[rid] || {};
      if (r) { S.results[rid][st.pid] = { best: r.best, history: r.history }; S.stats[rid][st.pid] = { elapsed: r.elapsed, stats: r.stats, workers: r.replicas }; }
    }
    $('run').textContent = S.running ? 'Pause' : 'Resume';
    $('mode-focus').setAttribute('aria-pressed', S.mode === 'focus'); $('mode-sweep').setAttribute('aria-pressed', S.mode === 'sweep');
    $('set-lb').setAttribute('aria-pressed', S.set === 'lb'); $('set-gen').setAttribute('aria-pressed', S.set === 'gen');
    renderPanel(); renderList(); renderRace(); refreshPlayback();
  } catch (e) { $('panel').innerHTML = `<span class="err">Cannot reach the local server (${esc(e.message)}). Is <span class="mono">opus-lab serve</span> running?</span>`; }
  polling = false;
}
// ---------------------------------------------------------------- list
let listSig = '';
function renderList() {
  const vis = visiblePuzzles(), L = lineup();
  const sig = vis.map((p) => p.id).join(',') + '|' + L.map((r) => r.id).join(',');
  const ol = $('plist');
  if (sig !== listSig) {
    listSig = sig; ol.innerHTML = '';
    for (const p of vis) {
      const li = document.createElement('li'); const b = document.createElement('button'); b.dataset.pid = p.id;
      const rec = p.lb && p.lb.record ? `<span class="pz-rec">record <b>${p.lb.record.sum}</b> · ${p.lb.date ? 'since ' + p.lb.date + ' (' + age(p.lb.date) + ')' : 'date unknown'}</span>` : '';
      b.innerHTML = `<span class="pz-name">${esc(p.name)}</span><span class="pz-cat">${p.supported ? esc(p.category || '') : '<span class="err">unsupported</span>'}</span>${rec}${p.supported ? '<span class="pz-sums"></span>' : `<span class="pz-rec err">${esc(p.reason)}</span>`}`;
      b.onclick = () => select(p.id);
      li.appendChild(b); ol.appendChild(li);
    }
  }
  const solved = {}; L.forEach((a) => { solved[a.id] = 0; });
  let machines = 0;
  for (const b of ol.querySelectorAll('button[data-pid]')) {
    const pid = b.dataset.pid;
    b.setAttribute('aria-current', pid === S.sel ? 'true' : 'false');
    const box = b.querySelector('.pz-sums'); if (!box) continue;
    const sums = {}; for (const a of L) { const v = columnSum(S.listSums[pid] || {}, a); if (v != null) sums[a.id] = v; }
    if (Object.keys(sums).length) machines++;
    let who = null; for (const a of L) if (sums[a.id] != null && (who == null || sums[a.id] < sums[who])) who = a.id;
    const html = L.map((a) => { const v = sums[a.id]; if (v != null) solved[a.id]++; return `<span class="${who === a.id ? 'win' : ''}" title="${a.name}"><i class="dot" style="background:${a.color}"></i>${v == null ? '–' : who === a.id ? '<b>' + v + '</b>' : v}</span>`; }).join('');
    if (box.innerHTML !== html) box.innerHTML = html;
  }
  const all = summaries();
  $('setnote').textContent = `${machines} of ${all.length} puzzles have a machine · ${all.filter((p) => p.supported).length} can be attempted` + (S.set === 'lb' ? ' · oldest Sum record first' : '');
  const th = L.map((a) => `<span title="${a.name} solved"><i class="dot" style="background:${a.color}"></i>${solved[a.id]}</span>`).join('');
  if ($('tally').innerHTML !== th) $('tally').innerHTML = th;
}
async function select(id) {
  S.sel = id; store.set('opuslab.local.sel', id);
  await loadFull(id);
  renderRecipe(); renderList(); refreshPlayback(true);
  control({ focus: id });
}

// ---------------------------------------------------------------- molecule sketch (svg)
function molSVG(mol, size) {
  size = size || 13;
  const pts = mol.atoms.map((a) => { const [x, y] = OM.toXY(a.u, a.v); return [x * size * 2, -y * size * 2]; });
  const xs = pts.map((p) => p[0]), ys = pts.map((p) => p[1]);
  const minX = Math.min(...xs) - size - 1, minY = Math.min(...ys) - size - 1, w = Math.max(...xs) - minX + size + 1, h = Math.max(...ys) - minY + size + 1;
  let s = `<svg width="${w}" height="${h}" viewBox="${minX} ${minY} ${w} ${h}" aria-hidden="true">`;
  for (const [i, j] of mol.bonds) s += `<line x1="${pts[i][0]}" y1="${pts[i][1]}" x2="${pts[j][0]}" y2="${pts[j][1]}" stroke="${css('--muted')}" stroke-width="3"/>`;
  mol.atoms.forEach((a, i) => {
    const c = elColor(a.el);
    s += `<circle cx="${pts[i][0]}" cy="${pts[i][1]}" r="${size - 2}" fill="${c.fill}" stroke="${c.edge}" stroke-width="1.2"/>`;
    s += `<text x="${pts[i][0]}" y="${pts[i][1] + 3.5}" text-anchor="middle" font-size="9.5" font-family="IBM Plex Mono, monospace" fill="${c.text}">${OM.EL_INFO[a.el].sym}</text>`;
  });
  return s + '</svg>';
}
function renderRecipe() {
  const p = S.full[S.sel]; if (!p) { $('recipe').innerHTML = '<span class="note">Loading puzzle…</span>'; return; }
  const an = p._an || (p._an = OM.analyzePuzzle(p));
  const parts = (list) => list.map((m) => `<span class="mol">${molSVG(m)}</span>`).join('');
  const polymer = !an.supported && /polymer/.test(an.reason);
  const needs = an.supported ? Object.keys(an.needs).filter((k) => an.needs[k]).map((k) => OM.GLYPHS[k].label).join(', ') || 'no glyphs' : '';
  $('recipe').innerHTML = `${parts(p.reagents)}<span class="arrow">→</span>${parts(p.products)}
    <span class="note">${an.supported ? `${esc(p.name)} · needs ${needs} · ${6 * (p.outputScale || 1)} outputs` : polymer ? `${esc(p.name)} · polymer · only Pipeline builds these` : `<span class="err">Not supported: ${esc(an.reason)}</span>`}</span>
    ${p.lb ? `<span class="note">Leaderboard Sum record <b class="mono">${p.lb.record.sum}</b> (${p.lb.record.cost}g/${p.lb.record.cycles}c/${p.lb.record.area}a)${p.lb.date ? `, standing since ${p.lb.date}` : ''}${p.lb.record.gif ? ` · <a href="${esc(p.lb.record.gif)}" target="_blank" rel="noopener">watch it</a>` : ''}</span>` : ''}`;
}

// ---------------------------------------------------------------- rendering: race
let raceSig = '';
function renderRace() {
  const pid = S.sel, L = lineup(); const { who } = bestOf(pid);
  const sig = L.map((r) => r.id).join(',') + '|' + S.compare;
  const box = $('runners');
  if (sig !== raceSig) {
    raceSig = sig;
    box.innerHTML = L.map((a) => {
      const fam = FAMILIES.find((f) => f.id === a.fam) || { versions: [a] };
      const cmp = !S.compare && fam.versions.length > 1 ? `<button class="view cmp" data-fam="${fam.id}">Compare v${a.v} vs v${fam.versions[fam.versions.length - 2].v}</button>` : '';
      return `<div class="runner" data-r="${a.id}">
        <div class="name"><i class="dot" style="background:${a.color}"></i>${a.name}${a.latest && fam.versions.length > 1 ? ' <span class="pill new">new</span>' : ''}<span class="pills"></span></div>
        <div class="best" style="color:${a.color}">–</div>
        <div class="desc">${esc(a.desc)}</div>
        <div class="breakdown"></div>
        <div class="stats">&nbsp;</div>
        <div class="cardbtns"><button class="view show" data-a="${a.id}" aria-pressed="false" disabled>Show this solution</button>${cmp}</div>
      </div>`;
    }).join('');
    for (const b of box.querySelectorAll('button.cmp')) b.onclick = () => control({ compare: b.dataset.fam });
    for (const b of box.querySelectorAll('button.show')) b.onclick = () => { S.view = S.view === b.dataset.a ? 'best' : b.dataset.a; renderRace(); refreshPlayback(true); };
  }
  const set = (el, prop, v) => { if (el[prop] !== v) el[prop] = v; };
  for (const a of L) {
    const card = box.querySelector(`.runner[data-r="${a.id}"]`); if (!card) continue;
    const r = S.results[a.id][pid]; const st = S.stats[a.id][pid];
    const sc = r && r.best && r.best.score;
    const x = st && st.stats ? st.stats : {};
    const statBits = [];
    if (x.evals != null) statBits.push(`${fmt(x.evals)} sims`);
    if (x.layouts != null) statBits.push(`${fmt(x.layouts)} layouts`);
    if (x.plans != null) statBits.push(`${fmt(x.plans)} plans`);
    if (x.generations) statBits.push(`gen ${fmt(x.generations)}`);
    if (x.descents) statBits.push(`${x.descents} descents`);
    if (x.playouts != null) statBits.push(`${fmt(x.playouts)} playouts`);
    if (x.runs) statBits.push(`run ${x.runs}`);
    if (x.warmStarts) statBits.push('warm-started');
    if (x.policyUpdates) statBits.push(`${x.policyUpdates} policy updates`);
    if (sc && st) { const idle = Math.max(0, (st.elapsed - r.best.at) / 1000); if (idle > 5) statBits.push(`no gain for ${idle.toFixed(0)} s`); }
    if (x.phase) statBits.push(x.phase);
    if (st) statBits.push(`${(st.elapsed / 1000).toFixed(1)} s`);
    if (st && st.workers > 1) statBits.push(`${st.workers} threads`);
    const on = S.enabled[a.id];
    const working = on && S.running && (S.mode === 'focus' || S.stats[a.id].active === pid);
    card.classList.toggle('off', !on);
    set(card.querySelector('.pills'), 'innerHTML', `${who === a.id ? ' <span class="pill lead">leading</span>' : ''}${working ? ' <span class="pill">working</span>' : (on ? '' : ' <span class="pill">off</span>')}`);
    set(card.querySelector('.best'), 'textContent', sc ? String(sc.sum) : '–');
    set(card.querySelector('.breakdown'), 'innerHTML', sc ? `${sc.cost}g · ${sc.cycles}c · ${sc.area}a${recGap(sc.sum)}` : (st && st.supported === false ? 'unsupported' : 'no solution yet'));
    set(card.querySelector('.stats'), 'textContent', statBits.join(' · ') || ' ');
    set(card.querySelector('.stats'), 'title', statBits.join(' · '));
    const show = card.querySelector('button.show');
    show.setAttribute('aria-pressed', String(S.view === a.id)); show.disabled = !sc;
  }
  renderChart();
}
function recGap(sum) {
  const p = S.full[S.sel]; if (!p || !p.lb) return '';
  const d = sum - p.lb.record.sum;
  return d <= 0 ? ` · <b class="good">${d === 0 ? 'ties' : 'beats'} record</b>` : ` · record +${d}`;
}
function renderChart() {
  const pid = S.sel;
  const series = lineup().map((a) => ({ a, h: (S.results[a.id][pid] && S.results[a.id][pid].history) || [] })).filter((s) => s.h.length);
  const W = 300, H = 150, L = 34, R = 8, T = 10, B = 22;
  if (!series.length) { $('chart').innerHTML = `<p class="note">Best Sum over solver time appears here once a solver finds a solution.</p>`; $('legend').innerHTML = ''; return; }
  let tMax = 1000, yMin = Infinity, yMax = -Infinity;
  for (const s of series) for (const p of s.h) { tMax = Math.max(tMax, p.t); yMin = Math.min(yMin, p.sum); yMax = Math.max(yMax, p.sum); }
  for (const a of lineup()) { const st = S.stats[a.id][pid]; if (st) tMax = Math.max(tMax, st.elapsed); }
  const pz = S.full[pid], rec = pz && pz.lb && pz.lb.record ? pz.lb.record.sum : null;
  if (rec != null) { yMin = Math.min(yMin, rec); yMax = Math.max(yMax, rec); }
  if (yMax - yMin < 10) { yMax += 5; yMin -= 5; }
  const pad = (yMax - yMin) * 0.08; yMin = Math.max(0, Math.floor(yMin - pad)); yMax = Math.ceil(yMax + pad);
  const X = (t) => L + (t / tMax) * (W - L - R), Y = (v) => T + (1 - (v - yMin) / (yMax - yMin)) * (H - T - B);
  const grid = css('--grid'), muted = css('--muted');
  let s = `<svg viewBox="0 0 ${W} ${H}" role="img" aria-label="Best Sum over time per solver">`;
  const ticks = niceTicks(yMin, yMax, 4);
  for (const v of ticks) s += `<line x1="${L}" x2="${W - R}" y1="${Y(v)}" y2="${Y(v)}" stroke="${grid}" stroke-width="1"/><text x="${L - 5}" y="${Y(v) + 3.5}" text-anchor="end" font-size="9.5" fill="${muted}" font-family="IBM Plex Mono, monospace">${v}</text>`;
  const tt = niceTicks(0, tMax / 1000, 4);
  for (const v of tt) s += `<text x="${X(v * 1000)}" y="${H - 6}" text-anchor="middle" font-size="9.5" fill="${muted}" font-family="IBM Plex Mono, monospace">${v}s</text>`;
  if (rec != null) s += `<line x1="${L}" x2="${W - R}" y1="${Y(rec)}" y2="${Y(rec)}" stroke="${css('--ink')}" stroke-dasharray="4 3" stroke-width="1"/><text x="${W - R}" y="${Y(rec) - 4}" text-anchor="end" font-size="9.5" fill="${css('--ink')}" font-family="IBM Plex Sans, sans-serif">leaderboard record ${rec}</text>`;
  for (const { a, h } of series) {
    const col = css(a.colorVar);
    const st = S.stats[a.id][pid]; const tEnd = Math.max(st ? st.elapsed : 0, h[h.length - 1].t);
    let d = `M${X(h[0].t)},${Y(h[0].sum)}`;
    for (let i = 1; i < h.length; i++) d += `H${X(h[i].t)}V${Y(h[i].sum)}`;
    d += `H${X(tEnd)}`;
    s += `<path d="${d}" fill="none" stroke="${col}" stroke-width="2"/>`;
    const last = h[h.length - 1];
    s += `<circle cx="${X(tEnd)}" cy="${Y(last.sum)}" r="3" fill="${col}"/>`;
  }
  $('chart').innerHTML = s + '</svg>';
  $('legend').innerHTML = `<span>Best Sum vs. solver time on this puzzle (lower is better)</span>`;
}
function niceTicks(a, b, n) {
  const span = b - a; if (span <= 0) return [a];
  const step0 = span / n, mag = Math.pow(10, Math.floor(Math.log10(step0)));
  const step = [1, 2, 5, 10].map((m) => m * mag).find((s) => s >= step0) || mag * 10;
  const out = []; for (let v = Math.ceil(a / step) * step; v <= b + 1e-9; v += step) out.push(+v.toFixed(6));
  return out;
}

// ---------------------------------------------------------------- playback
function currentBest() {
  const pid = S.sel;
  if (S.view !== 'best' && S.results[S.view]) { const r = S.results[S.view][pid]; if (r && r.best) return { best: r.best, who: S.view }; }
  return bestOf(pid);
}
function refreshPlayback(force) {
  const p = S.full[S.sel];
  const { best, who } = currentBest();
  const key = best ? S.sel + ':' + who + ':' + best.score.sum + ':' + JSON.stringify(best.sol) : null;
  if (!force && key === S.play.key) return;
  S.play.key = key;
  if (!best || !p) {
    S.play.frames = null; S.play.rt = null; S.play.sol = null; S.play.bounds = null; renderMetrics(); renderTapes();
    $('cyc').textContent = 'cycle –';
    $('empty').textContent = S.running ? 'No solution for this puzzle yet. The solvers are working on it; the best machine found appears here.' : 'Press Start. The solvers begin on the selected puzzle and the best machine found so far is replayed here.';
    $('empty').hidden = false; draw(); return;
  }
  const ev = OM.evaluate(p, best.sol, { record: true });
  S.play.frames = ev.rec; S.play.rt = ev.rt; S.play.sol = best.sol; S.play.score = ev.ok ? ev.score : best.score; S.play.t = 0;
  S.play.via = `${RUNNERS[who].name}${best.how ? ' · ' + best.how : ''} · found at ${(best.at / 1000).toFixed(1)} s`;
  S.play.bounds = computeBounds(ev.rt, ev.rec, best.sol);
  $('empty').hidden = true;
  renderMetrics(); renderTapes();
}
function renderMetrics() {
  const sc = S.play.sol ? S.play.score : null;
  const m = (k, v, cls) => `<div class="metric ${cls || ''}"><small>${k}</small><b>${v}</b></div>`;
  $('metrics').innerHTML = sc ? m('Cost', sc.cost + 'g') + m('Cycles', sc.cycles) + m('Area', sc.area) + m('Instructions', sc.instr) + m('Sum', sc.sum, 'sum')
    : `<span class="note">No solution for this puzzle yet.</span>`;
  $('via').textContent = S.play.sol ? S.play.via : '';
}
function renderTapes() {
  const rt = S.play.rt;
  if (!rt || !S.play.sol) { $('tapes').innerHTML = ''; return; }
  $('tapes').innerHTML = rt.arms.map((a, i) => {
    const cells = [];
    for (let j = 0; j < rt.period; j++) cells.push(`<i data-arm="${i}" data-j="${j}" class="${j >= a.tape.length ? 'blank' : ''}" title="${OM.INSTR[a.tape[j]] || ''}">${tapeGlyph(a.tape[j])}</i>`);
    return `<div class="tape"><span class="lbl">${OM.ARMS[a.type].label}${a.start ? ' +' + a.start : ''}</span>${cells.join('')}</div>`;
  }).join('');
}
const TAPE_GLYPH = { a: '↺', d: '↻', q: '⟲', e: '⟳', w: '+', s: '−', g: '»', t: '«', f: 'G', r: 'D', O: '·' };
const tapeGlyph = (c) => (c ? TAPE_GLYPH[c] || c : '');
function highlightTape(cycle) {
  const rt = S.play.rt; if (!rt) return;
  for (const el of $('tapes').querySelectorAll('i.now')) el.classList.remove('now');
  rt.arms.forEach((a, i) => {
    if (!a.tape.length || cycle < a.start) return;
    const j = (cycle - a.start) % rt.period;
    const el = $('tapes').querySelector(`i[data-arm="${i}"][data-j="${j}"]`); if (el) el.classList.add('now');
  });
}

// ---------------------------------------------------------------- canvas board
const mainCv = $('cv'); let cv = mainCv, ctx = cv.getContext('2d');
function computeBounds(rt, frames, sol) {
  let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
  const add = (u, v) => { const [x, y] = OM.toXY(u, v); minX = Math.min(minX, x); maxX = Math.max(maxX, x); minY = Math.min(minY, y); maxY = Math.max(maxY, y); };
  for (const k of rt.footprint) add(OM.keyU(k), OM.keyV(k));
  for (const f of frames || []) for (const a of f.atoms) add(a.u, a.v);
  for (const a of rt.arms) for (let d = 0; d < 6; d++) add(a.u + OM.DIRS[d][0] * (a.piston ? 3 : a.len), a.v + OM.DIRS[d][1] * (a.piston ? 3 : a.len));
  // never zoom in further than ~8 hexes across, so small machines keep a sense of scale
  const cx = (minX + maxX) / 2, cy = (minY + maxY) / 2;
  const hw = Math.max((maxX - minX) / 2 + 0.8, 4), hh = Math.max((maxY - minY) / 2 + 0.8, 2.6);
  return { minX: cx - hw, maxX: cx + hw, minY: cy - hh, maxY: cy + hh };
}
function elColor(el) {
  const dark = css('--bg').startsWith('#1');
  const T = {
    1: ['#e9e4d6', '#8f8a7c'], 2: ['#a9dcef', '#4e93ad'], 3: ['#9fca8a', '#4f7f3c'], 4: ['#f08a6a', '#a8432a'], 5: ['#7fa7ef', '#3a5fae'],
    6: ['#d9dde3', '#7c848f'], 7: ['#f2cf5b', '#a07d14'], 8: ['#c9d1da', '#77818d'], 9: ['#e3955a', '#93501f'], 10: ['#a9a4a0', '#5f5a55'],
    11: ['#b9c4bf', '#6a7772'], 12: ['#7d8088', '#43464d'],
    13: ['#f4b6c9', '#a3506c'], 14: ['#8d7fa3', '#4b3f5e'], 16: ['#f3eefc', '#8b78b8'],
  }[el] || ['#ccc', '#888'];
  return { fill: T[0], edge: dark ? '#0b0f0e' : T[1], text: '#1a1d1c' };
}
function draw() {
  const r = cv.getBoundingClientRect(); const dpr = window.devicePixelRatio || 1;
  if (cv.width !== Math.round(r.width * dpr) || cv.height !== Math.round(r.height * dpr)) { cv.width = Math.round(r.width * dpr); cv.height = Math.round(r.height * dpr); }
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  const W = r.width, H = r.height;
  ctx.clearRect(0, 0, W, H);
  const P = S.play;
  const b = P.bounds || { minX: -4, maxX: 4, minY: -3, maxY: 3 };
  const scale = Math.min(W / (b.maxX - b.minX), H / (b.maxY - b.minY));
  const ox = W / 2 - ((b.minX + b.maxX) / 2) * scale, oy = H / 2 + ((b.minY + b.maxY) / 2) * scale;
  const X = (x) => ox + x * scale, Y = (y) => oy - y * scale;
  const HX = (u, v) => { const [x, y] = OM.toXY(u, v); return [X(x), Y(y)]; };
  // hex grid
  ctx.strokeStyle = css('--grid'); ctx.lineWidth = 1;
  const R = scale / Math.sqrt(3);
  const [u0, v0] = OM.fromXY(b.minX, b.minY), [u1, v1] = OM.fromXY(b.maxX, b.maxY);
  for (let v = Math.min(v0, v1) - 2; v <= Math.max(v0, v1) + 2; v++) for (let u = Math.min(u0, u1) - 4; u <= Math.max(u0, u1) + 4; u++) {
    const [x, y] = HX(u, v); if (x < -R || x > W + R || y < -R || y > H + R) continue; hexPath(x, y, R * 0.97); ctx.stroke();
  }
  if (!P.rt || !P.frames || !P.frames.length) return;
  const rt = P.rt, sol = P.sol;
  // glyphs
  const gcol = { bonder: '--glyph-bond', multi: '--glyph-bond', triplex: '--glyph-bond', unbonder: '--glyph-unbond', calc: '--glyph-calc', dup: '--glyph-calc', proj: '--glyph-proj', purif: '--glyph-proj', anim: '--glyph-conv', disp: '--glyph-conv', unif: '--glyph-conv', disposal: '--glyph-disp' };
  for (const g of rt.glyphs) {
    ctx.fillStyle = css(gcol[g.type]);
    for (const [u, v] of g.cells) { const [x, y] = HX(u, v); hexPath(x, y, R * 0.9); ctx.fill(); }
    if (g.cells.length === 2) { const [x0, y0] = HX(...g.cells[0]), [x1, y1] = HX(...g.cells[1]); ctx.strokeStyle = css(gcol[g.type]); ctx.lineWidth = scale * 0.5; ctx.beginPath(); ctx.moveTo(x0, y0); ctx.lineTo(x1, y1); ctx.stroke(); }
    const [x, y] = HX(...g.cells[0]);
    ctx.fillStyle = css('--ink'); ctx.font = `600 ${Math.max(9, scale * 0.2)}px IBM Plex Sans, sans-serif`; ctx.textAlign = 'center';
    ctx.globalAlpha = 0.55; ctx.fillText(OM.GLYPHS[g.type].label.slice(0, 5).toUpperCase(), x, y + scale * 0.42); ctx.globalAlpha = 1;
  }
  // tracks
  for (const a of rt.arms) if (a.track) { ctx.strokeStyle = css('--muted'); ctx.lineWidth = scale * 0.12; ctx.beginPath(); a.track.hexes.forEach(([u, v], i) => { const [x, y] = HX(u, v); i ? ctx.lineTo(x, y) : ctx.moveTo(x, y); }); if (a.track.loop) ctx.closePath(); ctx.stroke(); }
  // inputs / outputs
  for (const inp of rt.inputs) for (const c of inp.cells) { const [x, y] = HX(c.u, c.v); ctx.setLineDash([4, 4]); ctx.strokeStyle = css('--accent'); ctx.lineWidth = 1.5; hexPath(x, y, R * 0.85); ctx.stroke(); ctx.setLineDash([]); }
  for (const o of rt.outputs) {
    for (const c of o.cells) { const [x, y] = HX(c.u, c.v); ctx.strokeStyle = css('--brass'); ctx.lineWidth = 2; hexPath(x, y, R * 0.85); ctx.stroke();
      ctx.globalAlpha = 0.35; ctx.fillStyle = elColor(c.el).fill; ctx.beginPath(); ctx.arc(x, y, scale * 0.3, 0, Math.PI * 2); ctx.fill(); ctx.globalAlpha = 1; }
  }
  // frame interpolation
  const total = P.frames.length;
  const ci = Math.min(total - 1, Math.floor(P.t)), frac = Math.min(1, P.t - ci);
  const ease = frac < 0.5 ? 2 * frac * frac : 1 - Math.pow(-2 * frac + 2, 2) / 2;
  const f = P.frames[ci];
  const mv = f.moves;
  const pos = new Map();
  for (const a of f.atoms) {
    let [x, y] = OM.toXY(a.u, a.v);
    const m = mv && mv.atoms.get(a.id);
    if (m) {
      if (m.kind === 'rot') { const ang = m.k * ease * Math.PI / 3, cs = Math.cos(ang), sn = Math.sin(ang), rx = x - m.px, ry = y - m.py; x = m.px + rx * cs - ry * sn; y = m.py + rx * sn + ry * cs; }
      else { x += m.dx * ease; y += m.dy * ease; }
    }
    pos.set(a.u * 10000 + a.v, [X(x), Y(y), a]);
  }
  // arms
  rt.arms.forEach((arm, i) => {
    const s = f.arms[i];
    const up = mv && mv.arms.find((q) => q.i === i);
    let rot = s.rot, len = s.len, bu = s.u, bv = s.v;
    let [bx, by] = OM.toXY(bu, bv);
    if (up) { if (up.rot) rot += up.rot * ease; if (up.len) len += up.len * ease; if (up.du !== undefined) { const [dx, dy] = OM.toXY(up.du, up.dv); bx += dx * ease; by += dy * ease; } }
    const grab = f.grab ? f.grab[i] : s.grabbing;
    ctx.strokeStyle = css('--ink'); ctx.lineCap = 'round';
    for (const g of arm.grips) {
      const ang = (rot + g) * Math.PI / 3;
      const tx = bx + Math.cos(ang) * len, ty = by + Math.sin(ang) * len;
      ctx.lineWidth = scale * 0.16; ctx.globalAlpha = 0.8; ctx.beginPath(); ctx.moveTo(X(bx), Y(by)); ctx.lineTo(X(tx), Y(ty)); ctx.stroke(); ctx.globalAlpha = 1;
      ctx.lineWidth = 2.5; ctx.beginPath(); ctx.arc(X(tx), Y(ty), scale * (grab ? 0.2 : 0.27), 0, Math.PI * 2); ctx.stroke();
    }
    ctx.fillStyle = css('--ink'); ctx.beginPath(); ctx.arc(X(bx), Y(by), scale * OM.BASE_R * 1.1, 0, Math.PI * 2); ctx.fill();
  });
  // bonds then atoms
  ctx.lineCap = 'butt';
  for (const [, [x, y, a]] of pos) {
    for (let d = 0; d < 3; d++) {
      const tri = a.t ? (a.t >>> (3 * d)) & 7 : 0;
      if (!(a.b & (1 << d)) && !tri) continue;
      const n = pos.get((a.u + OM.DIRS[d][0]) * 10000 + a.v + OM.DIRS[d][1]); if (!n) continue;
      if (tri) { // triplex: one thin stroke per colour component present
        const cols = ['#c8372d', '#d8a31a', '#222']; let k = 0;
        for (let c = 0; c < 3; c++) if (tri & (1 << c)) {
          const off = (k++ - 1) * scale * 0.07, nx = -(n[1] - y), ny = n[0] - x, L = Math.hypot(nx, ny) || 1;
          ctx.strokeStyle = cols[c]; ctx.lineWidth = scale * 0.045; ctx.beginPath(); ctx.moveTo(x + nx / L * off, y + ny / L * off); ctx.lineTo(n[0] + nx / L * off, n[1] + ny / L * off); ctx.stroke();
        }
        continue;
      }
      ctx.strokeStyle = css('--ink'); ctx.globalAlpha = 0.7; ctx.lineWidth = scale * 0.12; ctx.beginPath(); ctx.moveTo(x, y); ctx.lineTo(n[0], n[1]); ctx.stroke(); ctx.globalAlpha = 1;
    }
  }
  const ar = scale * OM.ATOM_R;
  ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
  for (const [, [x, y, a]] of pos) {
    const c = elColor(a.el);
    ctx.fillStyle = c.fill; ctx.strokeStyle = c.edge; ctx.lineWidth = 1.5; ctx.beginPath(); ctx.arc(x, y, ar, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
    ctx.fillStyle = c.text; ctx.font = `500 ${Math.max(8, ar * 0.8)}px IBM Plex Mono, monospace`; ctx.fillText(OM.EL_INFO[a.el].sym, x, y + 0.5);
  }
  ctx.textBaseline = 'alphabetic';
  if (cv === mainCv) {
    $('cyc').textContent = `cycle ${f.cycle} / ${P.score ? P.score.cycles : total} · outputs ${f.out.reduce((s, x) => s + x, 0)}`;
    highlightTape(f.cycle);
  }
}
function hexPath(x, y, r) { ctx.beginPath(); for (let i = 0; i < 6; i++) { const a = Math.PI / 6 + i * Math.PI / 3; const px = x + r * Math.cos(a), py = y + r * Math.sin(a); i ? ctx.lineTo(px, py) : ctx.moveTo(px, py); } ctx.closePath(); }
// draw a replay onto another canvas (used by the Training tab)
function drawOn(canvas, play) {
  const sc = cv, sx = ctx, sp = S.play;
  cv = canvas; ctx = canvas.getContext('2d'); S.play = play;
  try { draw(); } finally { cv = sc; ctx = sx; S.play = sp; }
}
function makePlay(p, sol) {
  const ev = OM.evaluate(p, sol, { record: true });
  return { frames: ev.rec, rt: ev.rt, sol, score: ev.ok ? ev.score : null, t: 0, playing: true, last: 0, bounds: computeBounds(ev.rt, ev.rec, sol) };
}
function frameLoop(ts) {
  const P = S.play; const dt = P.last ? Math.min(0.1, (ts - P.last) / 1000) : 0; P.last = ts;
  if (P.frames && P.playing) { P.t += dt * (+$('speed').value); if (P.t >= P.frames.length + 0.6) P.t = 0; }
  draw();
  requestAnimationFrame(frameLoop);
}

// ---------------------------------------------------------------- misc ui
function esc(s) { return String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c])); }
function fmt(n) { return n >= 10000 ? (n / 1000).toFixed(0) + 'k' : String(n); }
let toastT = null;
function toast(msg) { let el = document.querySelector('.toast'); if (!el) { el = document.createElement('div'); el.className = 'toast'; el.setAttribute('role', 'status'); document.body.appendChild(el); } el.textContent = msg; el.hidden = false; clearTimeout(toastT); toastT = setTimeout(() => { el.hidden = true; }, 2200); }
async function copy(text, label) {
  try { await navigator.clipboard.writeText(text); toast(label + ' copied'); }
  catch (e) { const ta = document.createElement('textarea'); ta.value = text; document.body.appendChild(ta); ta.select(); try { document.execCommand('copy'); toast(label + ' copied'); } catch (_) { toast('Copy blocked — select the text manually'); } ta.remove(); }
}
// ---------------------------------------------------------------- control panel
function renderPanel() {
  const L = lineup();
  const chips = L.map((r) => `<button class="chip" data-r="${r.id}" aria-pressed="${!!S.enabled[r.id]}" title="${esc(r.desc)}"><i class="dot" style="background:${r.color}"></i>${r.name}</button>`).join('');
  const cmp = S.compare ? `<span class="note">Comparing ${FAM_NAMES[S.compare] || S.compare} versions</span><button class="chip" id="cmp-exit">Exit compare</button>` : '';
  const util = S.uptime > 0 && S.threadsInUse ? Math.min(100, 100 * S.busy / (S.uptime * S.threadsInUse)) : 0;
  const html = `<div class="chips" role="group" aria-label="Solvers">${chips}<button class="chip ghost" id="all-on">All on</button><button class="chip ghost" id="all-off">All off</button>${cmp}</div>
    <div class="knobs">
      <label class="field" for="threads">Threads <input id="threads" type="number" min="1" max="${S.info ? S.info.maxThreads : 64}" value="${S.threadsInUse}"></label>
      <button class="chip ghost" id="threads-auto" aria-pressed="${!S.threads}">Auto</button>
      <span class="note mono">${S.running ? S.threadsInUse : 0} workers · ${S.cores} cores · ${Math.round(S.rate).toLocaleString()} sims/s · ${util.toFixed(0)}% busy</span>
      <span class="note">${S.saved} results saved</span>
      <button class="chip ghost" id="forget">${S.forgetArmed ? 'Click again to clear' : 'Forget saved'}</button>
    </div>`;
  const panelEl = $('panel');
  const active = document.activeElement && document.activeElement.id === 'threads';
  if (panelEl.dataset.html === html || active) return; // keep focus / buttons stable while unchanged
  panelEl.dataset.html = html; panelEl.innerHTML = html;
  for (const b of panelEl.querySelectorAll('button[data-r]')) b.onclick = () => control({ enabled: { [b.dataset.r]: !S.enabled[b.dataset.r] } });
  $('all-on').onclick = () => control({ enabled: Object.fromEntries(L.map((r) => [r.id, true])) });
  $('all-off').onclick = () => control({ enabled: Object.fromEntries(L.map((r) => [r.id, false])) });
  if (S.compare) $('cmp-exit').onclick = () => control({ compare: null });
  $('threads').onchange = () => control({ threads: Math.max(1, +$('threads').value | 0) });
  $('threads-auto').onclick = () => control({ threads: 0 });
  $('forget').onclick = () => {
    if (!S.forgetArmed) { S.forgetArmed = true; panelEl.dataset.html = ''; renderPanel(); setTimeout(() => { S.forgetArmed = false; panelEl.dataset.html = ''; renderPanel(); }, 4000); return; }
    S.forgetArmed = false; S.results = {}; S.stats = {}; control({ forget: true }); toast('Saved results cleared');
  };
}
function renderAll() { renderPanel(); renderList(); renderRecipe(); renderRace(); refreshPlayback(true); }

// ---------------------------------------------------------------- tabs
function setTab(t) {
  S.tab = t;
  $('tab-race').setAttribute('aria-pressed', t === 'race'); $('tab-train').setAttribute('aria-pressed', t === 'training');
  for (const el of document.querySelectorAll('.race-only')) el.hidden = t !== 'race';
  $('training').hidden = t !== 'training';
  if (location.hash !== (t === 'training' ? '#training' : '')) history.replaceState(null, '', t === 'training' ? '#training' : location.pathname);
  if (window.OLTrain) window.OLTrain.visible(t === 'training');
  if (t === 'race') { poll(); draw(); }
}
$('tab-race').onclick = () => setTab('race');
$('tab-train').onclick = () => setTab('training');
window.addEventListener('hashchange', () => setTab(location.hash === '#training' ? 'training' : 'race'));
window.OL = { drawOn, makePlay, api, esc, fmt, toast, css, molSVG, TAPE_GLYPH, summaryOf, loadFull, full: S.full, state: S };

// ---------------------------------------------------------------- controls
$('run').onclick = () => control({ running: !S.running });
$('mode-focus').onclick = () => control({ mode: 'focus' });
$('mode-sweep').onclick = () => control({ mode: 'sweep' });
$('set-lb').onclick = () => { listSig = ''; control({ set: 'lb' }); };
$('set-gen').onclick = () => { listSig = ''; control({ set: 'gen' }); };
$('unsup').onchange = () => { S.showUnsupported = $('unsup').checked; store.set('opuslab.local.unsup', S.showUnsupported); renderList(); };
$('play').onclick = () => { S.play.playing = !S.play.playing; $('play').textContent = S.play.playing ? 'Pause' : 'Play'; };
$('import').onchange = async (e) => {
  for (const f of Array.from(e.target.files || [])) {
    try {
      const buf = new Uint8Array(await f.arrayBuffer()); let bin = ''; for (const b of buf) bin += String.fromCharCode(b);
      const r = await api('/api/import', { name: f.name, data: btoa(bin) });
      S.info = await api('/api/info'); S.sets = S.info.sets; listSig = '';
      await select(r.id); toast(`Imported ${f.name}`);
    } catch (err) { toast(`${f.name}: ${err.message}`); }
  }
  e.target.value = '';
};
$('copy-json').onclick = () => { if (!S.play.sol) return toast('No solution to copy yet'); copy(JSON.stringify({ puzzle: (S.full[S.sel] || {}).name, score: S.play.score, solution: S.play.sol }, null, 1), 'Solution JSON'); };
$('copy-sol').onclick = () => {
  const { who } = S.view !== 'best' ? { who: S.view } : bestOf(S.sel);
  if (!who) return toast('No solution yet');
  const a = document.createElement('a'); a.href = `/api/solution?rid=${encodeURIComponent(who)}&pid=${encodeURIComponent(S.sel)}`; a.download = ''; document.body.appendChild(a); a.click(); a.remove();
};
window.addEventListener('resize', () => draw());

// ---------------------------------------------------------------- boot
(async function boot() {
  try {
    S.info = await api('/api/info');
  } catch (e) { $('panel').innerHTML = '<span class="err">Cannot reach the local server. Start it with <span class="mono">opus-lab serve</span>.</span>'; return; }
  S.sets = S.info.sets;
  for (const r of S.info.runners) {
    const famSize = S.info.runners.filter((x) => x.family === r.family).length;
    const latest = Math.max(...S.info.runners.filter((x) => x.family === r.family).map((x) => x.version));
    RUNNERS[r.id] = { id: r.id, fam: r.family, v: r.version, latest: r.version === latest, desc: r.desc.replace(/^[^:]+:\s*/, ''), name: (FAM_NAMES[r.family] || r.family) + (famSize > 1 ? ` v${r.version}` : ''), color: `var(--c-${r.family}-${r.version})`, colorVar: `--c-${r.family}-${r.version}` };
    S.results[r.id] = {}; S.stats[r.id] = {};
  }
  for (const r of Object.values(RUNNERS)) { let f = FAMILIES.find((x) => x.id === r.fam); if (!f) { f = { id: r.fam, versions: [] }; FAMILIES.push(f); } f.versions.push({ v: r.v }); }
  for (const f of FAMILIES) f.versions.sort((a, b) => a.v - b.v);
  $('unsup').checked = S.showUnsupported;
  await poll();
  if (S.sel) { await loadFull(S.sel); const st = await api('/api/state'); if (S.sel !== st.config.focus) control({ focus: S.sel }); }
  renderAll();
  requestAnimationFrame(frameLoop);
  setInterval(() => { if (S.tab === 'race') poll(); }, 700);
  setTab(location.hash === '#training' ? 'training' : 'race');
})();
})();
