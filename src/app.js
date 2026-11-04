(function () {
'use strict';
const OM = window.OM;
// Solver families and their versions. The newest version of each family races by default; "Compare"
// runs a family's versions against each other with everything else switched off.
const FAMILIES = [
  { id: 'planner', name: 'Planner', versions: [
    { v: 1, desc: 'Uniform random hub layouts + A* over cyclic programs' },
    { v: 2, desc: 'Learned hub layouts (policy pulled toward the best layouts) + A* over cyclic programs' },
    { v: 3, desc: 'v2 + the hub arm may ride a straight track (up to three rings of stations), A* with track moves, deeper search' } ] },
  { id: 'evolution', name: 'Evolution', versions: [
    { v: 1, desc: 'Genetic algorithm from scratch: reach-anchored layouts, macro tapes, 17 mutations' },
    { v: 2, desc: 'Islands + adaptive mutation, station-aware route tapes, tracks, reaction-progress fitness, memetic polish' } ] },
  { id: 'hybrid', name: 'Hybrid', versions: [{ v: 1, desc: 'Planner seeds → neighbourhood descent + GA polish' }] },
  { id: 'nrpa', name: 'Monte Carlo', versions: [{ v: 1, desc: 'NRPA: nested playouts with a learned policy; warm-starts from a planner seed when playouts find nothing' }] },
];
const RUNNERS = {};
for (const f of FAMILIES) for (const x of f.versions) {
  const id = `${f.id}@${x.v}`, latest = x.v === f.versions[f.versions.length - 1].v;
  RUNNERS[id] = { id, fam: f.id, v: x.v, latest, desc: x.desc, name: f.name + (f.versions.length > 1 ? ` v${x.v}` : ''), color: `var(--c-${f.id}-${x.v})`, colorVar: `--c-${f.id}-${x.v}` };
}
const $ = (id) => document.getElementById(id);
const css = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
const store = { get(k, d) { try { const v = localStorage.getItem(k); return v == null ? d : JSON.parse(v); } catch (e) { return d; } }, set(k, v) { try { localStorage.setItem(k, JSON.stringify(v)); } catch (e) { /* ignore */ } } };
const CORES = Math.max(1, navigator.hardwareConcurrency || 4);

const S = {
  seed: store.get('opuslab.seed', 7), puzzles: [], imported: [], sel: null, running: false, mode: 'focus', view: 'best',
  results: {}, stats: {}, wres: {}, wstats: {}, pools: {}, compare: null, restored: {},
  set: store.get('opuslab.set', 'lb'), showUnsupported: store.get('opuslab.unsup', false), lb: [],
  enabled: store.get('opuslab.enabled3', {}),
  threads: store.get('opuslab.threads', 0), sweepS: store.get('opuslab.sweepS', 3), inPageOnly: false,
  play: { frames: null, rt: null, t: 0, playing: true, last: 0, key: null, sol: null, score: null, via: '' },
};
for (const id of Object.keys(RUNNERS)) { S.results[id] = {}; S.stats[id] = {}; S.wres[id] = {}; S.wstats[id] = {}; if (S.enabled[id] === undefined) S.enabled[id] = true; }

// runners in the race right now: newest of every family, or every version of the family being compared
function lineup() {
  if (S.compare) { const f = FAMILIES.find((x) => x.id === S.compare); return f.versions.slice().reverse().map((x) => RUNNERS[`${f.id}@${x.v}`]); }
  return FAMILIES.map((f) => RUNNERS[`${f.id}@${f.versions[f.versions.length - 1].v}`]);
}
const active = (id) => lineup().some((r) => r.id === id) && S.enabled[id];
function threadsPer() {
  if (S.inPageOnly) return 1;
  const n = Math.max(1, lineup().filter((r) => S.enabled[r.id]).length);
  return S.threads > 0 ? S.threads : Math.max(1, Math.floor(CORES / n));
}

// ---------------------------------------------------------------- worker pools (several workers per runner)
const SRC = document.getElementById('om-src').textContent;
const WORKER_BOOT = '\n;(function(){var d=OMSolvers.createDriver(function(m){postMessage(m);});onmessage=function(e){d.onMessage(e.data);};})();';
let workerURL = null, serial = 0;
// every worker gets a unique id: results are keyed by it, so a stopped worker's slot being reused
// can never overwrite (and so "reset") what an earlier worker found
function spawn(rid) {
  const uid = ++serial;
  try {
    workerURL = workerURL || URL.createObjectURL(new Blob([SRC + WORKER_BOOT], { type: 'text/javascript' }));
    const w = new Worker(workerURL);
    w.onmessage = (e) => onMsg(e.data);
    w.onerror = (e) => { console.warn('worker failed, running on the page instead', e.message); S.inPageOnly = true; killPool(rid); syncPools(); };
    return { uid, post: (m) => w.postMessage(m), stop: () => w.terminate() };
  } catch (e) {
    S.inPageOnly = true;
    const d = window.OMSolvers.createDriver((m) => setTimeout(() => onMsg(m), 0), { slice: 14, schedule: (f) => setTimeout(f, 6) });
    let alive = true;
    return { uid, post: (m) => { if (alive) d.onMessage(m); }, stop: () => { alive = false; d.onMessage({ type: 'run', on: false }); } };
  }
}
function killPool(rid) { for (const w of S.pools[rid] || []) w.stop(); S.pools[rid] = []; }
function savedFor(rid, pid) {
  const r = S.results[rid][pid]; if (!r || !r.best) return null;
  const st = S.stats[rid][pid];
  return { best: r.best, history: r.history, elapsed: st ? st.elapsed : 0 };
}
function seedWorker(rid, w) {
  for (const pid of Object.keys(S.results[rid])) { const sv = savedFor(rid, pid); if (sv) w.post({ type: 'seed', pid, saved: sv }); }
}
function initWorker(rid, w, wid, nw) {
  w.post({ type: 'init', approach: rid, seed: S.seed, wid, nw, uid: w.uid });
  w.post({ type: 'puzzles', puzzles: visiblePuzzles().filter(supported), reset: true });
  seedWorker(rid, w); // new threads continue from the best known result instead of starting cold
  w.post({ type: 'focus', pid: S.sel });
  w.post({ type: 'mode', mode: S.mode, sweepMs: S.sweepS * 1000 });
}
// make every pool match the wanted size and run state
function syncPools() {
  const want = threadsPer();
  for (const rid of Object.keys(RUNNERS)) {
    const pool = S.pools[rid] || (S.pools[rid] = []);
    const on = S.running && active(rid);
    if (on) {
      while (pool.length > want) { pool.pop().stop(); }
      while (pool.length < want) { const w = spawn(rid); pool.push(w); initWorker(rid, w, pool.length - 1, want); }
      pool.forEach((w, i) => w.post({ type: 'pool', nw: pool.length, wid: i }));
    }
    for (const w of pool) w.post({ type: 'run', on });
  }
  renderPanel();
}
function broadcast(m) { for (const rid of Object.keys(S.pools)) for (const w of S.pools[rid]) w.post(m); }
const pending = new Set(); let rafQueued = false;
function queue(what) {
  pending.add(what);
  if (rafQueued) return; rafQueued = true;
  requestAnimationFrame(() => {
    rafQueued = false; const w = new Set(pending); pending.clear();
    if (w.has('list')) renderList(); if (w.has('race')) renderRace(); if (w.has('play')) refreshPlayback();
  });
}
function mergeHistory(hs) {
  const pts = []; for (const h of hs) if (h) for (const p of h) pts.push(p);
  pts.sort((a, b) => a.t - b.t);
  const out = []; let best = Infinity;
  for (const p of pts) if (p.sum < best) { best = p.sum; out.push(p); }
  return out;
}
function onMsg(m) {
  const rid = m.approach; if (!RUNNERS[rid]) return;
  const key = m.uid != null ? m.uid : m.wid;
  if (m.type === 'best') {
    const per = S.wres[rid][m.pid] || (S.wres[rid][m.pid] = {});
    per[key] = { best: m.best, history: m.history };
    const prev = S.results[rid][m.pid];
    let best = prev ? prev.best : null; // a solver's best never gets worse
    for (const x of Object.values(per)) if (!best || x.best.score.sum < best.score.sum) best = x.best;
    S.results[rid][m.pid] = { best, history: mergeHistory([prev && prev.history].concat(Object.values(per).map((x) => x.history))) };
    Save.mark(rid, m.pid);
    queue('list'); if (m.pid === S.sel) { queue('race'); queue('play'); }
  } else if (m.type === 'stats') {
    const per = S.wstats[rid][m.pid] || (S.wstats[rid][m.pid] = {});
    per[key] = m;
    const base = (S.restored[rid] && S.restored[rid][m.pid]) || 0;
    const agg = { elapsed: base, stats: {}, supported: m.supported, reason: m.reason, workers: (S.pools[rid] || []).length };
    for (const x of Object.values(per)) {
      agg.elapsed = Math.max(agg.elapsed, x.elapsed);
      for (const [k, v] of Object.entries(x.stats || {})) {
        if (typeof v === 'number') agg.stats[k] = (agg.stats[k] || 0) + v; else if (agg.stats[k] === undefined) agg.stats[k] = v;
      }
    }
    S.stats[rid][m.pid] = agg; S.stats[rid].active = m.active;
    if (m.pid === S.sel || S.mode === 'sweep') queue('race');
  } else if (m.type === 'error') { console.error(m.message); toast('A solver crashed — see the console'); }
}

// ---------------------------------------------------------------- saved results
// Best solutions, their history and the search time per solver and puzzle are kept in the viewer's
// private storage (the page's database when available, otherwise this browser) and fed back into
// the solvers as seeds on the next visit.
// fingerprint of a puzzle's chemistry, so saved results only return to an identical puzzle
function puzzleSig(p) {
  if (!p) return null;
  if (p._sig) return p._sig;
  const str = JSON.stringify([p.reagents, p.products, p.outputScale || 1]);
  let h = 2166136261; for (let i = 0; i < str.length; i++) { h ^= str.charCodeAt(i); h = Math.imul(h, 16777619); }
  return (p._sig = (h >>> 0).toString(36) + ':' + str.length);
}
const Save = {
  mode: 'none', db: null, col: null, dirty: new Set(), count: 0, flushing: false, LKEY: 'opuslab.results.v1',
  key: (rid, pid) => `r~${rid}~${pid}`.replace(/[^A-Za-z0-9_\-.~:@+]/g, '_'),
  body(rid, pid) {
    const sv = savedFor(rid, pid); if (!sv) return null;
    const p = puzzleById(pid);
    return { rid, pid, puzzle: p ? p.name : pid, sig: puzzleSig(p), best: sv.best, history: (sv.history || []).slice(-60), elapsed: Math.round(sv.elapsed || 0), updated: Date.now(), engine: 3 };
  },
  mark(rid, pid) { if (this.mode !== 'none') this.dirty.add(rid + '\u0001' + pid); },
  restore(b) {
    if (!b || !RUNNERS[b.rid] || !b.best || !b.best.sol) return false;
    const p = puzzleById(b.pid);
    if (!p || b.sig !== puzzleSig(p)) return false; // only onto the very same puzzle
    const cur = S.results[b.rid][b.pid];
    if (!cur || b.best.score.sum < cur.best.score.sum) S.results[b.rid][b.pid] = { best: b.best, history: b.history || [] };
    (S.restored[b.rid] || (S.restored[b.rid] = {}))[b.pid] = b.elapsed || 0;
    if (!S.stats[b.rid][b.pid]) S.stats[b.rid][b.pid] = { elapsed: b.elapsed || 0, stats: {}, workers: 0 };
    return true;
  },
  afterRestore() {
    this.count = 0; for (const rid of Object.keys(S.results)) this.count += Object.keys(S.results[rid]).length;
    for (const rid of Object.keys(S.pools)) for (const w of S.pools[rid]) seedWorker(rid, w);
    renderPanel(); queue('list'); queue('race'); queue('play');
  },
  async init() {
    // this browser's copy first: instant, and the fallback when the page database is unavailable
    try { const all = JSON.parse(localStorage.getItem(this.LKEY) || '{}'); for (const b of Object.values(all)) this.restore(b); this.mode = 'local'; } catch (e) { this.mode = 'none'; }
    this.afterRestore();
    try {
      if (!window.claude || !window.claude.use) return;
      const [db, user] = await Promise.all([window.claude.use('db'), window.claude.use('user')]);
      const id = user ? await user.id() : null;
      if (!db || !id) return;
      this.col = db.collection('data/users/' + id);
      const snap = await Promise.race([this.col.limit(1000).get(), new Promise((_, rej) => setTimeout(() => rej(new Error('timeout')), 10000))]);
      for (const d of snap.docs) if (d.id.startsWith('r~')) this.restore(d.data());
      this.mode = 'db';
      for (const rid of Object.keys(S.results)) for (const pid of Object.keys(S.results[rid])) this.mark(rid, pid); // upload what this browser had
      this.afterRestore();
    } catch (e) { console.warn('saved results: page database unavailable, using this browser', e && e.message); }
  },
  async flush() {
    if (this.flushing || !this.dirty.size) return;
    this.flushing = true;
    const keys = [...this.dirty]; this.dirty.clear();
    try {
      if (this.mode === 'db') {
        for (const k of keys) { const [rid, pid] = k.split('\u0001'); const b = this.body(rid, pid); if (b) await this.col.doc(this.key(rid, pid)).set(b); }
      }
      // always keep this browser's copy too
      const all = JSON.parse(localStorage.getItem(this.LKEY) || '{}');
      for (const k of keys) { const [rid, pid] = k.split('\u0001'); const b = this.body(rid, pid); if (b) { b.history = b.history.slice(-30); all[this.key(rid, pid)] = b; } }
      localStorage.setItem(this.LKEY, JSON.stringify(all));
    } catch (e) {
      console.warn('saving results failed', e && (e.code || e.message));
      if (e && e.code === 'quota_exceeded') toast('Saved-results storage is full; use "Forget saved" to clear old results');
      for (const k of keys) this.dirty.add(k);
    } finally {
      this.flushing = false;
      let n = 0; for (const rid of Object.keys(S.results)) n += Object.keys(S.results[rid]).length; this.count = n;
    }
  },
  async forget() {
    for (const rid of Object.keys(S.results)) { S.results[rid] = {}; S.wres[rid] = {}; S.wstats[rid] = {}; S.stats[rid] = {}; }
    S.restored = {}; this.dirty.clear();
    try { localStorage.removeItem(this.LKEY); } catch (e) { /* ignore */ }
    if (this.mode === 'db') {
      try { const snap = await this.col.limit(1000).get(); for (const d of snap.docs) if (d.id.startsWith('r~')) await this.col.doc(d.id).delete(); } catch (e) { toast('Could not clear all saved results'); }
    }
    broadcast({ type: 'reset' }); this.count = 0; renderAll(); toast('Saved results cleared');
  },
};
setInterval(() => {
  // keep accumulated search time current for what is being worked on
  if (S.running) for (const r of lineup()) if (S.results[r.id][S.sel]) Save.mark(r.id, S.sel);
}, 20000);
setInterval(() => Save.flush(), 4000);
window.addEventListener('pagehide', () => { Save.flush(); });

// ---------------------------------------------------------------- puzzles
const allPuzzles = () => S.imported.concat(S.puzzles, S.lb);
const puzzleById = (id) => allPuzzles().find((p) => p.id === id);
const supported = (p) => (p._an || (p._an = OM.analyzePuzzle(p))).supported;
// the puzzles shown in the list (and swept through), in display order
function visiblePuzzles() {
  const base = S.set === 'lb' ? S.lb : S.puzzles;
  return S.imported.concat(base.filter((p) => S.showUnsupported || supported(p)));
}
function loadLeaderboard() {
  const data = window.OM_LEADERBOARD || [];
  S.lb = [];
  for (const x of data) {
    try {
      const bin = atob(x.file); const buf = new Uint8Array(bin.length); for (let i = 0; i < bin.length; i++) buf[i] = bin.charCodeAt(i);
      const p = OM.parsePuzzleFile(buf.buffer, x.id);
      p.id = 'lb:' + x.id; p.fileId = x.id; p.name = x.name; p.category = x.group; p.lb = x;
      S.lb.push(p);
    } catch (e) { console.warn('could not parse', x.id, e); }
  }
}
function sendPuzzles(reset) { broadcast({ type: 'puzzles', puzzles: visiblePuzzles().filter(supported), reset: !!reset }); }
function age(date) {
  if (!date) return '';
  const days = (Date.now() - new Date(date + 'T00:00:00Z').getTime()) / 86400000;
  return days > 365 ? (days / 365.25).toFixed(1) + ' y' : Math.round(days) + ' d';
}
function loadMix(seed) {
  S.seed = seed; store.set('opuslab.seed', seed);
  S.puzzles = OM.generatePuzzles(seed, 24);
  for (const id of Object.keys(RUNNERS)) for (const tbl of [S.results, S.wres, S.wstats, S.stats]) for (const k of Object.keys(tbl[id])) if (k.startsWith('g')) delete tbl[id][k];
  if (!S.sel || !puzzleById(S.sel)) S.sel = visiblePuzzles()[0].id;
  broadcast({ type: 'focus', pid: S.sel });
  sendPuzzles(false);
  renderAll();
}

function bestOf(pid) {
  let best = null, who = null;
  for (const a of lineup()) { const r = S.results[a.id][pid]; if (r && r.best && (!best || r.best.score.sum < best.score.sum)) { best = r.best; who = a.id; } }
  return { best, who };
}

// ---------------------------------------------------------------- rendering: list
// Lists and cards are built once per structure change and then updated in place: rebuilding them on
// every worker message replaced the buttons several times a second, so real (slow) clicks got lost.
let listSig = '';
function renderList() {
  const vis = visiblePuzzles(), L = lineup();
  const sig = vis.map((p) => p.id).join(',') + '|' + L.map((r) => r.id).join(',');
  const ol = $('plist');
  if (sig !== listSig) {
    listSig = sig; ol.innerHTML = '';
    for (const p of vis) {
      const an = p._an || (p._an = OM.analyzePuzzle(p));
      const li = document.createElement('li');
      const b = document.createElement('button');
      b.dataset.pid = p.id;
      const rec = p.lb ? `<span class="pz-rec">record <b>${p.lb.record.sum}</b> · ${p.lb.date ? 'since ' + p.lb.date + ' (' + age(p.lb.date) + ')' : 'date unknown'}</span>` : '';
      b.innerHTML = `<span class="pz-name">${esc(p.name)}</span><span class="pz-cat">${an.supported ? esc(p.category || '') : '<span class="err">unsupported</span>'}</span>${rec}${an.supported ? '<span class="pz-sums"></span>' : `<span class="pz-rec err">${esc(an.reason)}</span>`}`;
      b.onclick = () => select(p.id);
      li.appendChild(b); ol.appendChild(li);
    }
  }
  const solved = {}; L.forEach((a) => { solved[a.id] = 0; });
  for (const b of ol.querySelectorAll('button[data-pid]')) {
    const pid = b.dataset.pid;
    b.setAttribute('aria-current', pid === S.sel ? 'true' : 'false');
    const box = b.querySelector('.pz-sums'); if (!box) continue;
    const { who } = bestOf(pid);
    const html = L.map((a) => {
      const r = S.results[a.id][pid];
      if (r && r.best) solved[a.id]++;
      const v = r && r.best ? r.best.score.sum : '–';
      return `<span class="${who === a.id ? 'win' : ''}" title="${a.name}"><i class="dot" style="background:${a.color}"></i>${who === a.id ? '<b>' + v + '</b>' : v}</span>`;
    }).join('');
    if (box.innerHTML !== html) box.innerHTML = html;
  }
  const nSup = vis.filter(supported).length;
  $('setnote').textContent = S.set === 'lb'
    ? `${S.lb.filter(supported).length} of ${S.lb.length} leaderboard puzzles can be simulated · oldest Sum record first`
    : `${S.puzzles.length} generated puzzles · seed ${S.seed}`;
  $('tally').title = `solved out of ${nSup}`;
  const th = L.map((a) => `<span title="${a.name} solved"><i class="dot" style="background:${a.color}"></i>${solved[a.id]}</span>`).join('');
  if ($('tally').innerHTML !== th) $('tally').innerHTML = th;
}
function select(id) {
  S.sel = id; store.set('opuslab.sel', id); broadcast({ type: 'focus', pid: id });
  renderAll();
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
  const p = puzzleById(S.sel); if (!p) return;
  const an = p._an || (p._an = OM.analyzePuzzle(p));
  const parts = (list) => list.map((m) => `<span class="mol">${molSVG(m)}</span>`).join('');
  const needs = an.supported ? Object.keys(an.needs).filter((k) => an.needs[k]).map((k) => OM.GLYPHS[k].label).join(', ') || 'no glyphs' : '';
  $('recipe').innerHTML = `${parts(p.reagents)}<span class="arrow">→</span>${parts(p.products)}
    <span class="note">${an.supported ? `${esc(p.name)} · needs ${needs} · ${6 * (p.outputScale || 1)} outputs` : `<span class="err">Not supported: ${esc(an.reason)}</span>`}</span>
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
      const fam = FAMILIES.find((f) => f.id === a.fam);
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
    for (const b of box.querySelectorAll('button.cmp')) b.onclick = () => setCompare(b.dataset.fam);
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
  const p = puzzleById(S.sel); if (!p || !p.lb) return '';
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
  const pz = puzzleById(pid), rec = pz && pz.lb ? pz.lb.record.sum : null;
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
  const p = puzzleById(S.sel);
  const { best, who } = currentBest();
  const key = best ? S.sel + ':' + who + ':' + best.score.sum + ':' + JSON.stringify(best.sol) : null;
  if (!force && key === S.play.key) return;
  S.play.key = key;
  if (!best) {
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
const cv = $('cv'), ctx = cv.getContext('2d');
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
  $('cyc').textContent = `cycle ${f.cycle} / ${P.score ? P.score.cycles : total} · outputs ${f.out.reduce((s, x) => s + x, 0)}`;
  highlightTape(f.cycle);
}
function hexPath(x, y, r) { ctx.beginPath(); for (let i = 0; i < 6; i++) { const a = Math.PI / 6 + i * Math.PI / 3; const px = x + r * Math.cos(a), py = y + r * Math.sin(a); i ? ctx.lineTo(px, py) : ctx.moveTo(px, py); } ctx.closePath(); }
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
function renderAll() { renderPanel(); renderList(); renderRecipe(); renderRace(); refreshPlayback(true); }
function setRunning(on) {
  S.running = on; $('run').textContent = on ? 'Pause' : (S.everRan ? 'Resume' : 'Start'); if (on) S.everRan = true;
  syncPools(); renderRace();
}
function setMode(m) { S.mode = m; $('mode-focus').setAttribute('aria-pressed', m === 'focus'); $('mode-sweep').setAttribute('aria-pressed', m === 'sweep'); broadcast({ type: 'mode', mode: m, sweepMs: S.sweepS * 1000 }); }
function setCompare(fam) {
  S.compare = fam || null; S.view = 'best';
  if (fam) { // default: newest and previous version on
    const vs = FAMILIES.find((f) => f.id === fam).versions;
    vs.forEach((x, i) => { S.enabled[`${fam}@${x.v}`] = i >= vs.length - 2; });
  } else for (const f of FAMILIES) S.enabled[`${f.id}@${f.versions[f.versions.length - 1].v}`] = true;
  store.set('opuslab.enabled3', S.enabled);
  syncPools(); renderAll();
  toast(fam ? `Comparing ${FAMILIES.find((f) => f.id === fam).name} versions` : 'Back to the full race');
}
function setEnabled(ids, on) { for (const id of ids) S.enabled[id] = on; store.set('opuslab.enabled3', S.enabled); syncPools(); renderAll(); }
// the small control panel: solver switches, all on/off, compare state, threads and sweep pacing
function renderPanel() {
  const L = lineup();
  const chips = L.map((r) => `<button class="chip" data-r="${r.id}" aria-pressed="${!!S.enabled[r.id]}" title="${esc(r.desc)}"><i class="dot" style="background:${r.color}"></i>${r.name}</button>`).join('');
  const cmp = S.compare ? `<span class="note">Comparing ${FAMILIES.find((f) => f.id === S.compare).name} versions</span><button class="chip" id="cmp-exit">Exit compare</button>` : '';
  const nOn = L.filter((r) => S.enabled[r.id]).length, per = threadsPer();
  $('panel').innerHTML = `<div class="chips" role="group" aria-label="Solvers">${chips}<button class="chip ghost" id="all-on">All on</button><button class="chip ghost" id="all-off">All off</button>${cmp}</div>
    <div class="knobs">
      <label class="field" for="threads">Threads per solver <input id="threads" type="number" min="1" max="${CORES}" value="${per}"></label>
      <button class="chip ghost" id="threads-auto" aria-pressed="${!S.threads}">Auto</button>
      <label class="field" for="sweeps">Sweep s/puzzle <input id="sweeps" type="number" min="1" max="60" value="${S.sweepS}"></label>
      <span class="note mono">${S.inPageOnly ? 'workers unavailable, running on the page' : `${S.running ? nOn * per : 0} workers · ${CORES} logical cores`}</span>
      <span class="note">${Save.mode === 'db' ? `${Save.count} results saved to your account` : Save.mode === 'local' ? `${Save.count} results saved in this browser` : 'results are not saved'}</span>
      <button class="chip ghost" id="forget">${S.forgetArmed ? 'Click again to clear' : 'Forget saved'}</button>
    </div>`;
  for (const b of $('panel').querySelectorAll('button[data-r]')) b.onclick = () => setEnabled([b.dataset.r], !S.enabled[b.dataset.r]);
  $('all-on').onclick = () => setEnabled(L.map((r) => r.id), true);
  $('all-off').onclick = () => setEnabled(L.map((r) => r.id), false);
  if (S.compare) $('cmp-exit').onclick = () => setCompare(null);
  $('threads').onchange = () => { S.threads = Math.max(1, Math.min(CORES, +$('threads').value | 0)); store.set('opuslab.threads', S.threads); syncPools(); };
  $('threads-auto').onclick = () => { S.threads = 0; store.set('opuslab.threads', 0); syncPools(); };
  $('forget').onclick = () => {
    if (!S.forgetArmed) { S.forgetArmed = true; renderPanel(); setTimeout(() => { S.forgetArmed = false; renderPanel(); }, 4000); return; }
    S.forgetArmed = false; Save.forget();
  };
  $('sweeps').onchange = () => { S.sweepS = Math.max(1, Math.min(60, +$('sweeps').value | 0)); store.set('opuslab.sweepS', S.sweepS); broadcast({ type: 'sweepMs', ms: S.sweepS * 1000 }); };
}

$('run').onclick = () => setRunning(!S.running);
function setSet(v) {
  S.set = v; store.set('opuslab.set', v);
  $('set-lb').setAttribute('aria-pressed', v === 'lb'); $('set-gen').setAttribute('aria-pressed', v === 'gen');
  $('genctl').hidden = v !== 'gen';
  const vis = visiblePuzzles(); if (!vis.some((p) => p.id === S.sel)) S.sel = (vis.find(supported) || vis[0]).id;
  sendPuzzles(false); broadcast({ type: 'focus', pid: S.sel }); renderAll();
}
$('set-lb').onclick = () => setSet('lb');
$('set-gen').onclick = () => setSet('gen');
$('unsup').onchange = () => { S.showUnsupported = $('unsup').checked; store.set('opuslab.unsup', S.showUnsupported); renderList(); };
$('mode-focus').onclick = () => setMode('focus');
$('mode-sweep').onclick = () => setMode('sweep');
$('regen').onclick = () => { const v = Math.max(1, (+$('seed').value | 0) || 1); const next = v === S.seed ? v + 1 : v; $('seed').value = next; S.sel = null; loadMix(next); };
$('seed').onchange = () => { const v = Math.max(1, (+$('seed').value | 0) || 1); S.sel = null; loadMix(v); };
$('play').onclick = () => { S.play.playing = !S.play.playing; $('play').textContent = S.play.playing ? 'Pause' : 'Play'; };
$('import').onchange = async (e) => {
  const files = Array.from(e.target.files || []); let ok = 0;
  for (const f of files) {
    try {
      const p = OM.parsePuzzleFile(await f.arrayBuffer(), f.name.replace(/\.puzzle$/i, ''));
      p.name = p.name || f.name; S.imported = S.imported.filter((q) => q.id !== p.id); S.imported.unshift(p); ok++;
    } catch (err) { toast(`${f.name}: ${err.message}`); }
  }
  if (ok) { sendPuzzles(false); select(S.imported[0].id); toast(`Imported ${ok} puzzle${ok > 1 ? 's' : ''}`); }
  e.target.value = '';
};
$('copy-json').onclick = () => { if (!S.play.sol) return toast('No solution to copy yet'); copy(JSON.stringify({ puzzle: puzzleById(S.sel).name, score: S.play.score, solution: S.play.sol }, null, 1), 'Solution JSON'); };
$('copy-sol').onclick = () => {
  if (!S.play.sol) return toast('No solution to copy yet');
  const bytes = OM.writeSolutionFile(puzzleById(S.sel), S.play.sol, 'Opus Lab ' + S.play.score.sum, S.play.score);
  let bin = ''; for (const b of bytes) bin += String.fromCharCode(b);
  copy(btoa(bin), '.solution (base64)');
};
setInterval(() => { if (S.running) renderChart(); }, 1000);
window.addEventListener('resize', () => draw());

// ---------------------------------------------------------------- boot
$('seed').value = S.seed;
S.puzzles = OM.generatePuzzles(S.seed, 24);
loadLeaderboard();
if (!S.lb.length) S.set = 'gen';
$('unsup').checked = S.showUnsupported;
$('set-lb').setAttribute('aria-pressed', S.set === 'lb'); $('set-gen').setAttribute('aria-pressed', S.set === 'gen'); $('genctl').hidden = S.set !== 'gen';
{ const keep = store.get('opuslab.sel', null); S.sel = (keep && visiblePuzzles().some((p) => p.id === keep)) ? keep : (visiblePuzzles().find(supported) || visiblePuzzles()[0]).id; }
renderAll();
requestAnimationFrame(frameLoop);
Save.init();
// start right away so the page is doing something the moment it opens
setRunning(true);
})();
