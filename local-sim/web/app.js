// Opus Lab (local): the web UI of the Rust server. The server runs the solvers on every core; this
// page polls /api/state, replays solutions with the JS engine (/engine.js) and sends control changes.
(function () {
'use strict';
const OM = window.OM;
const $ = (id) => document.getElementById(id);
const css = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
const store = { get(k, d) { try { const v = localStorage.getItem(k); return v == null ? d : JSON.parse(v); } catch (e) { return d; } }, set(k, v) { try { localStorage.setItem(k, JSON.stringify(v)); } catch (e) { /* ignore */ } } };
const FAM_NAMES = { orbit: 'Orbit', planner: 'Planner', evolution: 'Evolution', hybrid: 'Hybrid', nrpa: 'Monte Carlo', width: 'Width', pipeline: 'Pipeline', foundry: 'Foundry', repair: 'Repair' };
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
let motionRevision = -1, loadingMotions = false;
function motionGlyph(moves) {
  if (moves.startsWith('station-')) return '<code title="' + esc(moves) + '">station ' + esc(moves.slice(-8)) + '</code>';
  const [a, delay, b] = moves.split('|');
  const tape = m => esc([...m].map(tapeGlyph).join(' '));
  const pair = b ? ' &amp; ' + tape(b) + ' (+' + esc(delay) + ' ticks)' : '';
  return '<code title="' + esc(moves) + '">' + tape(a) + pair + '</code>';
}
function motionEvent(e) {
  const generation = e.lineage?.generation;
  const label = generation ? 'G' + generation + ' · ' + esc(e.lineage.method) + ' · ' : '';
  const name = label + esc(e.title) + ' ' + motionGlyph(e.moves) + ' · ' + esc(e.source);
  if (e.kind !== 'transfer') return '<b>' + (e.kind === 'restored' ? 'Restored' : generation ? 'Evolved' : 'Found') + '</b> ' + name;
  const gain = e.before == null ? 'first solve · ' + e.after : e.before + ' → ' + e.after;
  return '<i>Transferred</i> ' + name + ' → ' + esc(e.target) + ' · ' + esc(gain);
}
function motionFamilies(entries) {
  if (!entries.length) return 'Waiting for a mutation or combination to improve a machine.';
  return [...entries].sort((a,b) => b.lineage.generation - a.lineage.generation || b.wins - a.wins).slice(0, 100)
    .map(e => `<div><b>G${e.lineage.generation}</b> · ${esc(e.lineage.method)} · ${e.lineage.parents.map(motionGlyph).join(' + ')} → <strong>${motionGlyph(e.moves)}</strong> · ${e.wins} wins</div>`).join('');
}
function motionPlot(events) {
  if (!events.length) return '';
  const first = events[0], last = events.at(-1);
  const x = i => (i + 1) * 298 / events.length;
  const y = n => 49 - 44 * n / Math.max(last.discovered, last.transfers, 1);
  const line = (key, color) => {
    const initial = first[key] - Number((key === 'transfers') === (first.kind === 'transfer'));
    const path = events.map((e, i) => 'H' + x(i) + 'V' + y(e[key])).join('');
    return `<path d="M0 ${y(initial)}${path}H300" fill="none" stroke="var(--${color})" stroke-width="2" vector-effect="non-scaling-stroke"/>`;
  };
  const markers = events.map((e, i) => e.kind === 'found' && e.lineage?.generation
    ? `<circle cx="${x(i)}" cy="${y(e.discovered)}" r="2.5" fill="var(--ink)"/>` : '').join('');
  const hover = events.map((e, i) => `<rect x="${x(i-1)}" width="${298/events.length}" height="54" fill="transparent"><title>#${e.seq} · ${esc(e.title)} · ${esc(e.target || e.source)} · ${e.discovered} motions · ${e.transfers} transfers</title></rect>`).join('');
  return `<svg role="img" aria-label="Cumulative motions and transfers, events ${first.seq} to ${last.seq}" viewBox="0 0 300 54" preserveAspectRatio="none">${line('discovered','accent')}${line('transfers','brass')}${markers}${hover}</svg>`;
}
async function refreshMotions(st) {
  $('motion-trials').textContent = (st.motionTrials || 0).toLocaleString() + ' candidate replays';
  if (loadingMotions || st.motionRevision === motionRevision) return;
  loadingMotions = true;
  try {
    const b = await api('/api/techniques');
    const recent = b.events.slice().reverse();
    $('motion-count').innerHTML = `<b>${b.count}/${b.limit} active</b> · ${b.evolved || 0} evolved · <i>${b.transfers} transfers</i>`;
    $('motion-families').innerHTML = motionFamilies(b.ancestry || []);
    $('motion-inventory').textContent = (b.paired || 0) + ' two-arm techniques active · ' + (b.replacements || 0) + ' replacements';
    $('motion-plot').innerHTML = motionPlot(b.events);
    $('motion-latest').innerHTML = recent.length ? motionEvent(recent[0]) + '<br>' + b.firsts + ' first solves · ' + b.saved + ' sum points saved' : 'Waiting for a working machine. Try Sweep to share motions across puzzles.';
    $('motion-log').innerHTML = recent.map(e => `<div>${esc(new Date(e.time * 1000).toLocaleString())} · ${esc(e.runner)} · ${motionEvent(e)}</div>`).join('');
    $('motions').hidden = S.tab !== 'race';
    motionRevision = b.seq;
  } catch (e) { $('motions').hidden = true; }
  finally { loadingMotions = false; }
}
let polling = false;
async function poll() {
  if (polling) return; polling = true;
  try {
    const st = await api('/api/state?pid=' + encodeURIComponent(S.sel || ''));
    void refreshMotions(st);
    const c = st.config;
    S.running = c.running; S.mode = c.mode; S.enabled = c.enabled; S.lineupIds = c.lineup; S.compare = c.compare; S.threads = c.threads; S.set = c.set;
    // A lifetime average divided by today's worker count jumps when Auto resizes.
    const interval = st.uptime - S.uptime;
    S.workerBusy = S.running && S.uptime && interval > 0 && S.threadsInUse === st.threadsInUse
      ? Math.min(100, Math.max(0, 100 * (st.busySeconds - S.busy) / (interval * st.threadsInUse))) : null;
    S.localTraining = !!st.localTraining;
    S.threadsInUse = st.threadsInUse; S.cores = st.cores; S.rate = st.evalsPerSec; S.busy = st.busySeconds; S.uptime = st.uptime; S.saved = st.saved;
    if (!S.sel) { S.sel = c.focus; }
    S.listSums = st.list || {};
    for (const rid of Object.keys(RUNNERS)) {
      const r = st.runners[rid];
      S.results[rid] = S.results[rid] || {}; S.stats[rid] = S.stats[rid] || {};
      if (r) { S.results[rid][st.pid] = { best: r.best, history: r.history }; S.stats[rid][st.pid] = { elapsed: r.elapsed, stats: r.stats, workers: r.replicas }; }
    }
    renderRunBar();
    $('mode-focus').setAttribute('aria-pressed', S.mode === 'focus'); $('mode-sweep').setAttribute('aria-pressed', S.mode === 'sweep');
    $('set-lb').setAttribute('aria-pressed', S.set === 'lb'); $('set-seed').setAttribute('aria-pressed', S.set === 'seed'); $('set-seed').hidden = !(S.sets.seed || []).length; $('set-gen').setAttribute('aria-pressed', S.set === 'gen');
    renderPanel(); renderList(); renderRace(); refreshPlayback();
  } catch (e) { $('panel').innerHTML = `<span class="err">Cannot reach the local server (${esc(e.message)}). Is <span class="mono">opus-lab serve</span> running?</span>`; }
  polling = false;
}
function renderRunBar() {
  const n = lineup().filter((r) => S.enabled[r.id]).length;
  const what = S.mode === 'focus' ? 'on this puzzle' : 'through all puzzles';
  const bar = document.querySelector('.racebar');
  bar.classList.toggle('on', S.running && n > 0); bar.classList.toggle('off', !S.running || !n);
  $('rb-state').innerHTML = !S.running ? `⏸ Paused · nothing is computing` : n ? `<i class="pulse"></i>Running ${what} · ${n} solver${n === 1 ? '' : 's'}` : `⏸ No solver is switched on`;
  const b = $('run'); b.textContent = S.running ? '⏸ Pause' : '▶ Resume'; b.className = 'btn ' + (S.running ? 'hold' : 'go');
}
// One short explanation per solver family, and what each version adds.
const STRATEGY = {
  orbit: ['Build around a pickup', 'Starts arms at their inputs and searches for repeatable programs. Later versions coordinate feeders and build track-based factories.'],
  planner: ['Plan first, then search', 'Picks where the parts go, then looks for the shortest list of moves, the way a sat-nav finds a route. Good at small clean machines, runs out of breath on long ones.'],
  evolution: ['Breed working machines', 'Keeps a zoo of machines that work, mixes and mutates them, and keeps the better children. Slow to start, very good at squeezing a machine that already works.'],
  hybrid: ['Plan, then polish', 'Lets the Planner find a machine, then makes many small changes and keeps each one that helps.'],
  nrpa: ['Try, remember, try again', 'Plays thousands of random attempts and nudges its dice towards the choices of the best attempt so far.'],
  width: ['Reach milestones in order', 'Splits the puzzle into milestones, such as "this bond exists", and searches from one to the next. Spreads the work over several arms.'],
  pipeline: ['Build it like a factory', 'Does not search for a program. It works out the steps and builds the product atom by atom, like an assembly line. Solves almost everything, but slowly: long machines with a high Sum.'],
  foundry: ['Build, then time it exactly', 'Builds machines like Pipeline and breeds them like Evolution, then solves the timing of every machine exactly: each arm starts as early as the others let it, so arms work in parallel. Hands carries of the busiest arm to new arms. Solves every leaderboard puzzle it can balance, also those the others call impossible.'],
  repair: ['Break one piece, mend it', 'Builds nothing itself. It takes machines that already work, such as the leaderboard\'s on the seeded puzzles, changes one piece, and when that breaks the machine it repairs the spot where the simulator reported the failure. Keeps count of which kind of change pays per second.'],
};
const VERSION_NOTE = {
  'orbit@4': 'Synchronises a carrier with feeder arms.',
  'orbit@8': 'Builds on v7. Starts arms closer to pickup, trims unused track, and tries shorter paths between operations. Every improvement must pass replay.',
  "orbit@9": "Builds on v8. Tries alternating feeders, shared bonders, multi-gripper carriers and separate startup and finishing moves.",
  "orbit@10": "Adds multi-bonders, intact reagent fragments, mixed grippers, phase search and paired production stations to v9.",
  "orbit@11": "Invents machines, searches backwards from outputs, repairs cheaper layouts and compresses programs across different architectures.",
  "orbit@12": "Builds around rotating centres, reuses bonding stations and evolves partially assembled products.",
  "evolution@7": "Keeps promising unfinished machines, exchanges arm motions and tries temporary bonds alongside the v6 archive.",
  'orbit@7': 'Shortens straight tracks and adjusts every arm journey and station placement together. Replays edits before accepting a lower Sum.',
  'orbit@6': 'Optimises several arms together. It tries cheaper grippers, shorter return paths and earlier handoffs, then replays the complete machine.',
  'orbit@5': 'Two trained networks choose how much time to spend on compact assembly and rank factory layouts. The simulator verifies every machine after scheduling.',
  'planner@1': 'Random layouts.', 'planner@2': 'Adds layouts learned from good results.', 'planner@3': 'Adds tracks and a deeper search.', 'planner@4': 'Adds search in stages, for long programs.',
  'evolution@1': 'The plain version, from scratch.', 'evolution@2': 'Adds separate groups, tracks and a score for partial progress.', 'evolution@3': 'Keeps many different machines, and copies arms to work in parallel.', 'evolution@4': 'Swaps an arm for one with more grippers to save empty walks.', 'evolution@5': 'Starts from machines of every other solver.', 'evolution@6': 'Removes hand-offs and pointless walks.',
  'nrpa@1': 'Starts from a Planner result.', 'nrpa@2': 'Longer attempts, with tracks.',
  'width@1': 'Several arms working one after another.', 'width@2': 'Mixed arm kinds and up to 5 arms.',
  'pipeline@1': 'One piston on a long track.', 'pipeline@2': 'Several pistons hand atoms along like a relay.', 'pipeline@3': 'Adds Evolution on every new best machine, and builds polymers.',
  'foundry@1': 'Construction, Evolution with exact retiming, new arms for long carries.',
  'repair@1': 'Breaks one piece of a working machine and mends it where the simulator reports the failure.',
};
function explainSolver(a) {
  const st = STRATEGY[a.fam] || [a.name, a.desc];
  const note = VERSION_NOTE[a.id];
  modal({ title: `${a.name}: ${st[0]}`, html: `<p>${esc(st[1])}</p>${note ? `<p><b>This version:</b> ${esc(note)}</p>` : ''}`, actions: [{ label: 'Close' }] });
}
// ---------------------------------------------------------------- modal
function modal({ title, html, actions, onOpen }) {
  const back = document.createElement('div'); back.className = 'modal-back';
  const close = () => { back.remove(); document.removeEventListener('keydown', key); };
  const key = (e) => { if (e.key === 'Escape') close(); };
  back.innerHTML = `<div class="modal" role="dialog" aria-modal="true"><h3>${esc(title)}</h3>${html}<div class="m-btns"></div></div>`;
  for (const a of actions || [{ label: 'Close' }]) {
    const b = document.createElement('button'); b.className = 'btn ' + (a.cls || ''); b.textContent = a.label;
    b.onclick = () => { if (a.fn && a.fn(back) === false) return; close(); };
    back.querySelector('.m-btns').appendChild(b);
  }
  back.onclick = (e) => { if (e.target === back) close(); };
  document.addEventListener('keydown', key); document.body.appendChild(back);
  if (onOpen) onOpen(back);
  return back;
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
  $('setnote').textContent = `${machines} of ${all.length} puzzles have a machine · ${all.filter((p) => p.supported).length} can be attempted` + (S.set === 'lb' ? ' · oldest Sum record first' : S.set === 'seed' ? ' · every solver starts from the leaderboard\'s machines' : '');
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
        <div class="name"><i class="dot" style="background:${a.color}"></i>${a.name}<button class="qm strat" data-a="${a.id}" aria-label="How ${a.name} works">?</button><span class="pills"></span></div>
        <div class="best" style="color:${a.color}">–</div>
        <div class="desc">${esc(a.desc)}</div>
        <div class="breakdown"></div>
        <div class="stats">&nbsp;</div>
        <div class="cardbtns"><button class="view show" data-a="${a.id}" aria-pressed="false" disabled>Show this solution</button>${cmp}</div>
      </div>`;
    }).join('');
    for (const b of box.querySelectorAll('button.strat')) b.onclick = () => explainSolver(RUNNERS[b.dataset.a]);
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
function sumChart(series, box, o) {
  const { W, H, L, R, T, B, clip } = o;
  const X = (t) => L + ((t - box.t0) / (box.t1 - box.t0)) * (W - L - R), Y = (v) => T + (1 - (v - box.y0) / (box.y1 - box.y0)) * (H - T - B);
  const grid = css('--grid'), muted = css('--muted'), ink = css('--ink');
  let s = `<svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${o.label}"><defs><clipPath id="${clip}"><rect x="${L}" y="${T}" width="${W - L - R}" height="${H - T - B}"/></clipPath></defs>`;
  for (const v of niceTicks(box.y0, box.y1, o.ticks)) s += `<line x1="${L}" x2="${W - R}" y1="${Y(v)}" y2="${Y(v)}" stroke="${grid}"/><text x="${L - 5}" y="${Y(v) + 3.5}" text-anchor="end" font-size="9.5" fill="${muted}" font-family="IBM Plex Mono, monospace">${v}</text>`;
  if (o.times) for (const v of niceTicks(box.t0 / 1000, box.t1 / 1000, 4)) s += `<text x="${X(v * 1000)}" y="${H - 6}" text-anchor="middle" font-size="9.5" fill="${muted}" font-family="IBM Plex Mono, monospace">${v}s</text>`;
  if (o.rec != null && o.rec >= box.y0 && o.rec <= box.y1) s += `<line x1="${L}" x2="${W - R}" y1="${Y(o.rec)}" y2="${Y(o.rec)}" stroke="${ink}" stroke-dasharray="4 3"/>` + (o.times ? `<text x="${W - R}" y="${Y(o.rec) - 4}" text-anchor="end" font-size="9.5" fill="${ink}" font-family="IBM Plex Sans, sans-serif">record ${o.rec}</text>` : '');
  s += `<g clip-path="url(#${clip})">`;
  for (const { a, h, end } of series) {
    const col = css(a.colorVar);
    let d = `M${X(h[0].t)},${Y(h[0].sum)}`;
    for (let i = 1; i < h.length; i++) d += `H${X(h[i].t)}V${Y(h[i].sum)}`;
    d += `H${X(end)}`;
    s += `<path d="${d}" fill="none" stroke="${col}" stroke-width="${o.stroke}"/>`;
    if (o.times) s += `<circle cx="${X(end)}" cy="${Y(h[h.length - 1].sum)}" r="3" fill="${col}"/>`;
  }
  s += '</g>';
  if (o.zoom) { const z = o.zoom, x = X(z.t0), y = Y(z.y1); s += `<rect x="${x}" y="${y}" width="${X(z.t1) - x}" height="${Y(z.y0) - y}" fill="${css('--accent')}" fill-opacity=".1" stroke="${css('--accent')}"/>`; }
  return s + '</svg>';
}
function renderChart() {
  const pid = S.sel;
  const series = lineup().map((a) => ({ a, h: (S.results[a.id][pid] && S.results[a.id][pid].history) || [] })).filter((s) => s.h.length);
  if (!series.length) { $('chart').innerHTML = `<p class="note">Best Sum over solver time appears here once a solver finds a solution.</p>`; $('legend').innerHTML = ''; return; }
  let tMax = 1000, yMin = Infinity, yMax = -Infinity;
  for (const s of series) {
    const st = S.stats[s.a.id][pid];
    s.end = Math.max(st ? st.elapsed : 0, s.h[s.h.length - 1].t); s.now = s.h[s.h.length - 1].sum;
    tMax = Math.max(tMax, s.end);
    for (const p of s.h) { yMin = Math.min(yMin, p.sum); yMax = Math.max(yMax, p.sum); }
  }
  const pz = S.full[pid], rec = pz && pz.lb && pz.lb.record ? pz.lb.record.sum : null;
  if (rec != null) { yMin = Math.min(yMin, rec); yMax = Math.max(yMax, rec); }
  const all = { t0: 0, t1: tMax, y0: Math.max(0, Math.floor(yMin * 0.95)), y1: Math.ceil(yMax * 1.03) };
  // the fight as it stands now: from the best Sum to the worst solver still in it, without the steep start
  const nows = series.map((s) => s.now).sort((a, b) => a - b);
  let lo = rec != null ? Math.min(rec, nows[0]) : nows[0], hi = nows[nows.length - 1];
  hi = Math.min(hi, nows[0] * 1.6); hi = Math.max(hi, lo * 1.08, lo + 6);
  const top = hi + (hi - lo) * 0.25;
  let t0 = tMax;
  for (const s of series) { const i = s.h.findIndex((p) => p.sum <= top); if (i >= 0) t0 = Math.min(t0, s.h[Math.max(0, i - 1)].t); }
  t0 = Math.max(0, t0 - (tMax - t0) * 0.05);
  const zoom = { t0, t1: tMax, y0: Math.max(0, Math.floor(lo - (hi - lo) * 0.1)), y1: Math.ceil(top) };
  const base = { W: 300, L: 34, R: 8, T: 8, rec };
  $('chart').innerHTML = sumChart(series, zoom, { ...base, H: 136, B: 20, clip: 'c-now', ticks: 4, times: true, stroke: 2, label: 'Best Sum per solver, recent' })
    + sumChart(series, all, { ...base, H: 52, B: 4, T: 4, clip: 'c-all', ticks: 2, stroke: 1.2, zoom, label: 'Best Sum per solver, whole run' });
  $('legend').innerHTML = `<span>Lower is better. Top: where the solvers stand now. Bottom: the whole run, the box marks the part shown on top.</span>`;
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
    S.play.frames = null; S.play.rt = null; S.play.sol = null; S.play.bounds = null; showProduction(null); renderMetrics(); renderTapes();
    $('cyc').textContent = 'cycle –';
    $('empty').textContent = S.running ? 'No solution for this puzzle yet. The solvers are working on it; the best machine found appears here.' : 'Press Start. The solvers begin on the selected puzzle and the best machine found so far is replayed here.';
    $('empty').hidden = false; draw(); return;
  }
  const ev = OM.evaluate(p, best.sol, { indexReplay: true, maxCycles: 30000 });
  showProduction(ev);
  S.play.frames = ev.index; S.play.rt = ev.rt; S.play.sol = best.sol; S.play.score = ev.ok ? ev.score : best.score; S.play.t = 0;
  S.play.via = `${RUNNERS[who].name}${best.how ? ' · ' + best.how : ''} · found at ${(best.at / 1000).toFixed(1)} s`;
  S.play.bounds = ev.index ? computeBounds(ev.rt, null, best.sol, ev.index.area) : null;
  $('empty').hidden = true;
  renderMetrics(); renderTapes();
}
function showProduction(ev) {
  $('production').hidden = !ev;
  if (!ev) return;
  $('seek').hidden = !ev.index;
  $('delivery-list').innerHTML = '';
  if (!ev.index) {
    $('production-summary').textContent = 'Replay unavailable · ' + ev.err;
    return;
  }
  $('seek').max = ev.cycles;
  $('seek').value = 0;
  const { deliveries, arms } = ev.index;
  const firstSet = Math.max(0, ...deliveries.map(times => times[0] || 0));
  $('production-summary').textContent = ev.ok
    ? `Production · first complete set at ${firstSet} · ${ev.cycles - firstSet} more cycles to finish`
    : `Partial replay · stopped at ${ev.cycles} · ${ev.err}`;
  const jump = (cycle, label) => `<button class="btn" data-cycle="${cycle}" title="Pause at cycle ${cycle}">${label}</button>`;
  const rows = deliveries.map((times, i) => {
    const gaps = times.slice(1).map((t, j) => t - times[j]);
    const cadence = gaps.length && gaps.every(g => g === gaps[0]) && gaps[0] > 0
      ? ' · every ' + gaps[0] + ' cycles' : gaps.length ? ' · longest gap ' + Math.max(...gaps) : '';
    return `<div>Output ${i + 1} · ${times.length}/${ev.rt.target}${cadence}<br>${[...new Set(times)].map(t => jump(t, t)).join('')}</div>`;
  });
  rows.push('<div>Track travel across the replay · teal carries atoms · gold runs empty · grey covers all other cycles</div>');
  const width = n => 100 * n / Math.max(1, ev.cycles);
  arms.forEach((a, i) => {
    const longest = a.longest ? jump(a.start, 'Longest empty run · ' + a.longest + ' cycles') : '';
    rows.push(`<div>Arm ${i + 1} · ${width(a.active).toFixed(1)}% active · ${a.loaded} loaded · ${a.empty} empty ${longest}
      <div class="travel"><i style="width:${width(a.loaded)}%"></i><i style="width:${width(a.empty)}%"></i></div></div>`);
  });
  $('delivery-list').innerHTML = rows.join('');
}
function seekReplay(cycle) {
  const p = S.play;
  if (!p.frames) return;
  p.t = Math.max(0, Math.min(cycle, p.frames.length - 1));
  p.playing = false;
  $('play').textContent = 'Play';
  draw();
}
$('seek').oninput = e => seekReplay(+e.target.value);
$('delivery-list').onclick = e => {
  const button = e.target.closest('button[data-cycle]');
  if (button) seekReplay(+button.dataset.cycle);
};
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
    for (let j = 0; j < rt.period; j++) cells.push(`<i data-arm="${i}" data-j="${j}" class="${j >= a.tape.length ? 'blank' : ''}" data-k="${TAPE_KIND[a.tape[j]] || ''}" title="${OM.INSTR[a.tape[j]] || ''}">${tapeGlyph(a.tape[j])}</i>`);
    return `<div class="tape"><span class="lbl">${OM.ARMS[a.type].label}${a.start ? ' +' + a.start : ''}</span>${cells.join('')}</div>`;
  }).join('');
}
const TAPE_GLYPH = { a: '↺', d: '↻', q: '⟲', e: '⟳', w: '+', s: '−', g: '»', t: '«', f: 'G', r: 'D', O: '·' };
const TAPE_KIND = { a: 'rot', d: 'rot', q: 'pvt', e: 'pvt', w: 'ext', s: 'ext', g: 'trk', t: 'trk', f: 'grab', r: 'grab', O: 'other' };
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
function computeBounds(rt, frames, sol, area) {
  let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
  const add = (u, v) => { const [x, y] = OM.toXY(u, v); minX = Math.min(minX, x); maxX = Math.max(maxX, x); minY = Math.min(minY, y); maxY = Math.max(maxY, y); };
  for (const k of area || rt.footprint) add(OM.keyU(k), OM.keyV(k));
  for (const f of frames || []) for (const a of f.atoms) add(a.u, a.v);
  for (const a of rt.arms) for (let d = 0; d < 6; d++) add(a.u + OM.DIRS[d][0] * (a.piston ? 3 : a.len), a.v + OM.DIRS[d][1] * (a.piston ? 3 : a.len));
  // never zoom in further than ~8 hexes across, so small machines keep a sense of scale
  const cx = (minX + maxX) / 2, cy = (minY + maxY) / 2;
  const hw = Math.max((maxX - minX) / 2 + 0.8, 4), hh = Math.max((maxY - minY) / 2 + 0.8, 2.6);
  return { minX: cx - hw, maxX: cx + hw, minY: cy - hh, maxY: cy + hh };
}
// Elements: [light, base, dark]. The board is always dark, like a workbench, in both page themes.
const EL_COL = {
  1: ['#fff8e6', '#e8dcc0', '#9a8a68'], 2: ['#e2f6ff', '#8fd0ea', '#3f86a6'], 3: ['#e1f5cf', '#94c673', '#4d7c34'], 4: ['#ffd9b8', '#ee7f4f', '#a53a1c'], 5: ['#d6e6ff', '#6f9fee', '#2e54a6'],
  6: ['#ffffff', '#c6ccd6', '#6d7581'], 7: ['#fff1a8', '#eec23e', '#96700e'], 8: ['#f6f9fc', '#c4ced9', '#6f7a87'], 9: ['#ffd2ab', '#dd8a4c', '#8a4719'], 10: ['#d8d3ce', '#9c958f', '#55504b'],
  11: ['#e4ece8', '#adbab4', '#5f6d67'], 12: ['#a9acb5', '#6d7079', '#35373e'], 13: ['#ffe0ea', '#f09db8', '#a03f62'], 14: ['#c0b2d6', '#7e6d99', '#3f3353'], 16: ['#ffffff', '#e4dbf8', '#8870bd'],
};
function elColor(el) {
  const c = EL_COL[el] || ['#eee', '#bbb', '#777'];
  return { fill: c[1], edge: c[2], text: '#221a10', light: c[0] };
}
const BOARD = { table: '#1b1510', cell: '#261e16', edge: '#3a2e20', brass: '#c79a4b', hi: '#f2d38c', lo: '#6f5121', steel: '#2c2620', text: '#f1e4c8' };
const GLYPH = { // inlay colour and a mark for each kind of part
  bonder: ['#d9a93f', '+'], multi: ['#e2b84d', '++'], triplex: ['#d8603f', '≡'], unbonder: ['#8c93a0', '×'], calc: ['#7fb3c9', '△'], dup: ['#7fc9b0', '⧉'],
  proj: ['#b08ade', '↑'], purif: ['#c9a2e0', '⇈'], anim: ['#e08aa8', '☾'], disp: ['#a884d8', '✶'], unif: ['#c9b8f0', '✦'], disposal: ['#c96a4f', '∅'],
  reject: ['#9fb0a8', '−'], divide: ['#d08a5a', '÷'], prolif: ['#a8c86a', '⁂'],
};
// an atom is drawn once per element and size, then copied: boards can hold hundreds
const sprites = new Map();
function atomSprite(el, r, dpr) {
  const key = el + ':' + Math.round(r * dpr);
  let c = sprites.get(key);
  if (c) return c;
  if (sprites.size > 120) sprites.clear();
  const pad = 3, size = Math.ceil((r + pad) * 2 * dpr);
  c = document.createElement('canvas'); c.width = c.height = size;
  const g = c.getContext('2d'); g.scale(dpr, dpr);
  const m = r + pad, col = EL_COL[el] || EL_COL[1];
  const grad = g.createRadialGradient(m - r * 0.35, m - r * 0.4, r * 0.08, m, m, r);
  grad.addColorStop(0, col[0]); grad.addColorStop(0.55, col[1]); grad.addColorStop(1, col[2]);
  g.fillStyle = grad; g.beginPath(); g.arc(m, m, r, 0, Math.PI * 2); g.fill();
  g.strokeStyle = 'rgba(20,12,4,.65)'; g.lineWidth = Math.max(1, r * 0.06); g.stroke();
  g.fillStyle = '#221a10'; g.textAlign = 'center'; g.textBaseline = 'middle';
  g.font = `600 ${Math.max(8, r * 0.82)}px Cinzel, Georgia, serif`;
  g.fillText(OM.EL_INFO[el] ? OM.EL_INFO[el].sym : '?', m, m + r * 0.05);
  sprites.set(key, c);
  return c;
}
function draw() {
  const r = cv.getBoundingClientRect(); const dpr = window.devicePixelRatio || 1;
  if (cv.width !== Math.round(r.width * dpr) || cv.height !== Math.round(r.height * dpr)) { cv.width = Math.round(r.width * dpr); cv.height = Math.round(r.height * dpr); }
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  const W = r.width, H = r.height;
  ctx.fillStyle = BOARD.table; ctx.fillRect(0, 0, W, H);
  const P = S.play;
  const b = P.bounds || { minX: -4, maxX: 4, minY: -3, maxY: 3 };
  const scale = Math.min(W / (b.maxX - b.minX), H / (b.maxY - b.minY));
  const ox = W / 2 - ((b.minX + b.maxX) / 2) * scale, oy = H / 2 + ((b.minY + b.maxY) / 2) * scale;
  const X = (x) => ox + x * scale, Y = (y) => oy - y * scale;
  const HX = (u, v) => { const [x, y] = OM.toXY(u, v); return [X(x), Y(y)]; };
  const R = scale / Math.sqrt(3);
  const [u0, v0] = OM.fromXY(b.minX, b.minY), [u1, v1] = OM.fromXY(b.maxX, b.maxY);
  ctx.lineWidth = 1; ctx.strokeStyle = BOARD.edge; ctx.fillStyle = BOARD.cell;
  for (let v = Math.min(v0, v1) - 2; v <= Math.max(v0, v1) + 2; v++) for (let u = Math.min(u0, u1) - 4; u <= Math.max(u0, u1) + 4; u++) {
    const [x, y] = HX(u, v); if (x < -R || x > W + R || y < -R || y > H + R) continue; hexPath(x, y, R * 0.93); ctx.fill(); ctx.stroke();
  }
  if (!P.rt || !P.frames || !P.frames.length) return;
  const rt = P.rt;
  // glyphs: brass plates with a coloured inlay
  ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
  for (const g of rt.glyphs) {
    const [col, mark] = GLYPH[g.type] || ['#999', '?'];
    const pts = g.cells.map(([u, v]) => HX(u, v));
    ctx.strokeStyle = BOARD.lo; ctx.lineCap = 'round'; ctx.lineWidth = scale * 0.62; ctx.beginPath(); pts.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y))); ctx.stroke();
    ctx.strokeStyle = BOARD.brass; ctx.lineWidth = scale * 0.5; ctx.stroke();
    for (const [x, y] of pts) {
      ctx.fillStyle = BOARD.brass; ctx.beginPath(); ctx.arc(x, y, scale * 0.42, 0, Math.PI * 2); ctx.fill();
      ctx.fillStyle = BOARD.table; ctx.beginPath(); ctx.arc(x, y, scale * 0.35, 0, Math.PI * 2); ctx.fill();
      ctx.fillStyle = col; ctx.globalAlpha = 0.85; ctx.beginPath(); ctx.arc(x, y, scale * 0.3, 0, Math.PI * 2); ctx.fill(); ctx.globalAlpha = 1;
    }
    ctx.fillStyle = BOARD.table; ctx.font = `600 ${Math.max(9, scale * 0.3)}px IBM Plex Sans, sans-serif`;
    ctx.fillText(mark, pts[0][0], pts[0][1]);
  }
  // tracks: two rails and sleepers
  for (const a of rt.arms) if (a.track) {
    const line = () => { ctx.beginPath(); a.track.hexes.forEach(([u, v], i) => { const [x, y] = HX(u, v); i ? ctx.lineTo(x, y) : ctx.moveTo(x, y); }); if (a.track.loop) ctx.closePath(); };
    ctx.lineCap = 'round'; line();
    ctx.strokeStyle = BOARD.lo; ctx.lineWidth = scale * 0.3; ctx.stroke();
    ctx.strokeStyle = BOARD.table; ctx.lineWidth = scale * 0.2; ctx.stroke();
    ctx.strokeStyle = BOARD.brass; ctx.lineWidth = scale * 0.04; ctx.setLineDash([scale * 0.06, scale * 0.14]); ctx.lineCap = 'butt'; line(); ctx.stroke(); ctx.setLineDash([]);
  }
  // inputs and outputs: rings, with the expected atoms as ghosts
  const ring = (x, y, col, dash) => { ctx.strokeStyle = col; ctx.lineWidth = Math.max(1.5, scale * 0.05); if (dash) ctx.setLineDash([scale * 0.12, scale * 0.09]); ctx.beginPath(); ctx.arc(x, y, scale * 0.44, 0, Math.PI * 2); ctx.stroke(); ctx.setLineDash([]); };
  for (const inp of rt.inputs) for (const c of inp.cells) { const [x, y] = HX(c.u, c.v); ring(x, y, '#6fc2b4', true); }
  for (const o of rt.outputs) for (const c of o.cells) {
    const [x, y] = HX(c.u, c.v);
    ctx.globalAlpha = 0.3; ctx.fillStyle = elColor(c.el).fill; ctx.beginPath(); ctx.arc(x, y, scale * 0.34, 0, Math.PI * 2); ctx.fill(); ctx.globalAlpha = 1;
    ring(x, y, BOARD.hi, false);
  }
  // frame interpolation
  const total = P.frames.length;
  const ci = Math.min(total - 1, Math.floor(P.t)), frac = Math.min(1, P.t - ci);
  const ease = frac < 0.5 ? 2 * frac * frac : 1 - Math.pow(-2 * frac + 2, 2) / 2;
  const f = P.frames.at(ci);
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
  const ar = scale * OM.ATOM_R;
  // arms
  rt.arms.forEach((arm, i) => {
    const st = f.arms[i];
    const up = mv && mv.arms.find((q) => q.i === i);
    let rot = st.rot, len = st.len;
    let [bx, by] = OM.toXY(st.u, st.v);
    if (up) { if (up.rot) rot += up.rot * ease; if (up.len) len += up.len * ease; if (up.du !== undefined) { const [dx, dy] = OM.toXY(up.du, up.dv); bx += dx * ease; by += dy * ease; } }
    const grab = f.grab ? f.grab[i] : st.grabbing;
    const hub = scale * OM.BASE_R * 1.15;
    ctx.lineCap = 'round';
    for (const g of arm.grips) {
      const ang = (rot + g) * Math.PI / 3;
      const tx = bx + Math.cos(ang) * len, ty = by + Math.sin(ang) * len;
      ctx.strokeStyle = 'rgba(0,0,0,.4)'; ctx.lineWidth = scale * 0.2; ctx.beginPath(); ctx.moveTo(X(bx) + 2, Y(by) + 3); ctx.lineTo(X(tx) + 2, Y(ty) + 3); ctx.stroke();
      ctx.strokeStyle = BOARD.lo; ctx.lineWidth = scale * 0.18; ctx.beginPath(); ctx.moveTo(X(bx), Y(by)); ctx.lineTo(X(tx), Y(ty)); ctx.stroke();
      ctx.strokeStyle = BOARD.brass; ctx.lineWidth = scale * 0.1; ctx.stroke();
      ctx.strokeStyle = grab ? BOARD.hi : BOARD.brass; ctx.lineWidth = grab ? scale * 0.09 : scale * 0.06;
      ctx.beginPath(); ctx.arc(X(tx), Y(ty), scale * (grab ? 0.17 : 0.24), 0, Math.PI * 2); ctx.stroke();
    }
    const grad = ctx.createRadialGradient(X(bx) - hub * 0.3, Y(by) - hub * 0.3, hub * 0.1, X(bx), Y(by), hub);
    grad.addColorStop(0, BOARD.hi); grad.addColorStop(0.7, BOARD.brass); grad.addColorStop(1, BOARD.lo);
    ctx.fillStyle = grad; ctx.beginPath(); ctx.arc(X(bx), Y(by), hub, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = BOARD.table; ctx.beginPath(); ctx.arc(X(bx), Y(by), hub * 0.35, 0, Math.PI * 2); ctx.fill();
  });
  // bonds and atoms on top, so that every element stays readable
  ctx.fillStyle = 'rgba(0,0,0,.35)';
  for (const [, [x, y]] of pos) { ctx.beginPath(); ctx.arc(x + ar * 0.1, y + ar * 0.16, ar, 0, Math.PI * 2); ctx.fill(); }
  ctx.lineCap = 'butt';
  for (const [, [x, y, a]] of pos) {
    for (let d = 0; d < 3; d++) {
      const tri = a.t ? (a.t >>> (3 * d)) & 7 : 0;
      if (!(a.b & (1 << d)) && !tri) continue;
      const n = pos.get((a.u + OM.DIRS[d][0]) * 10000 + a.v + OM.DIRS[d][1]); if (!n) continue;
      if (tri) {
        const cols = ['#e2483a', '#f0c030', '#15110c']; let k = 0;
        for (let c = 0; c < 3; c++) if (tri & (1 << c)) {
          const off = (k++ - 1) * scale * 0.09, nx = -(n[1] - y), ny = n[0] - x, L = Math.hypot(nx, ny) || 1;
          ctx.strokeStyle = cols[c]; ctx.lineWidth = scale * 0.06; ctx.beginPath(); ctx.moveTo(x + nx / L * off, y + ny / L * off); ctx.lineTo(n[0] + nx / L * off, n[1] + ny / L * off); ctx.stroke();
        }
        continue;
      }
      ctx.strokeStyle = BOARD.lo; ctx.lineWidth = scale * 0.17; ctx.beginPath(); ctx.moveTo(x, y); ctx.lineTo(n[0], n[1]); ctx.stroke();
      ctx.strokeStyle = BOARD.hi; ctx.lineWidth = scale * 0.06; ctx.stroke();
    }
  }
  const dpx = window.devicePixelRatio || 1;
  for (const [, [x, y, a]] of pos) {
    const sp = atomSprite(a.el, ar, dpx), s = sp.width / dpx;
    ctx.drawImage(sp, x - s / 2, y - s / 2, s, s);
  }
  rt.arms.forEach((arm, i) => {
    const st = f.arms[i], up = mv && mv.arms.find((q) => q.i === i);
    if (!(f.grab ? f.grab[i] : st.grabbing)) return;
    let rot = st.rot, len = st.len, [bx, by] = OM.toXY(st.u, st.v);
    if (up) { if (up.rot) rot += up.rot * ease; if (up.len) len += up.len * ease; if (up.du !== undefined) { const [dx, dy] = OM.toXY(up.du, up.dv); bx += dx * ease; by += dy * ease; } }
    ctx.strokeStyle = BOARD.hi; ctx.lineWidth = Math.max(1.5, scale * 0.05);
    for (const g of arm.grips) { const ang = (rot + g) * Math.PI / 3; ctx.beginPath(); ctx.arc(X(bx + Math.cos(ang) * len), Y(by + Math.sin(ang) * len), ar * 1.08, 0, Math.PI * 2); ctx.stroke(); }
  });
  ctx.textBaseline = 'alphabetic';
  if (cv === mainCv) {
    $('cyc').textContent = `cycle ${f.cycle} / ${P.score ? P.score.cycles : total} · outputs ${f.out.reduce((s, x) => s + x, 0)}`;
    if ($('production').open) $('seek').value = f.cycle;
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
  const util = S.workerBusy == null ? '–' : S.workerBusy.toFixed(0) + '%';
  const html = `<div class="chips" role="group" aria-label="Solvers">${chips}<button class="chip ghost" id="all-on">All on</button><button class="chip ghost" id="all-off">All off</button>${cmp}</div>
    <div class="knobs">
      <label class="field" for="threads">Threads <input id="threads" type="number" min="1" max="${S.info ? S.info.maxThreads : 64}" value="${S.threadsInUse}"></label>
      <button class="chip ghost" id="threads-auto" aria-pressed="${!S.threads}">Auto</button>
      <span class="note mono">${S.running ? S.threadsInUse : 0} workers · ${S.cores} logical CPUs${S.localTraining && !S.threads ? " · Auto sharing with trainer" : ""} · ${Math.round(S.rate).toLocaleString()} sims/s · ${util} busy</span>
      <span class="note">${S.saved} results saved</span>
      <button class="chip danger" id="forget">🗑 Delete saved results…</button>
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
  $('forget').onclick = () => modal({
    title: 'Delete all saved results?',
    html: `<p>This permanently deletes the <b>${S.saved} best machines</b> the solvers have found, on every puzzle, and all race technique history. The solvers then start again from nothing, and the overview goes back to empty.</p><p>Checkpoints stay, but the next trainer start has fewer solver machines to learn from. <b>This cannot be undone.</b></p>`,
    actions: [{ label: 'Cancel' }, { label: 'Delete everything', cls: 'danger', fn: () => { S.results = {}; S.stats = {}; for (const id of Object.keys(RUNNERS)) { S.results[id] = {}; S.stats[id] = {}; } control({ forget: true }); toast('Saved results deleted'); } }],
  });
}
function renderAll() { renderPanel(); renderList(); renderRecipe(); renderRace(); refreshPlayback(true); }

// ---------------------------------------------------------------- tabs
const hashTab = () => location.hash === '#techniques' ? 'techniques' : location.hash === '#training' ? 'training' : 'race';
function setTab(t) {
  S.tab = t;
  $('tab-race').setAttribute('aria-pressed', t === 'race'); $('tab-train').setAttribute('aria-pressed', t === 'training');
  for (const el of document.querySelectorAll('.race-only')) el.hidden = t !== 'race';
  $('training').hidden = t !== 'training';
  $('tab-insights').setAttribute('aria-pressed', t === 'techniques');
  $('insights').hidden = t !== 'techniques';
  window.OLInsights.visible(t === 'techniques');
  const hash = t === 'race' ? '' : '#' + t;
  if (location.hash !== hash) history.replaceState(null, '', location.pathname + location.search + hash);
  if (window.OLTrain) window.OLTrain.visible(t === 'training');
  if (t === 'race') { poll(); draw(); }
}
$('tab-insights').onclick = () => setTab('techniques');
$('tab-race').onclick = () => setTab('race');
$('tab-train').onclick = () => setTab('training');
window.addEventListener('hashchange', () => setTab(hashTab()));
window.OL = { motionGlyph, drawOn, makePlay, api, esc, modal, fmt, toast, css, molSVG, TAPE_GLYPH, summaryOf, loadFull, full: S.full, state: S };

// ---------------------------------------------------------------- controls
$('run').onclick = () => control({ running: !S.running });
$('mode-focus').onclick = () => control({ mode: 'focus' });
$('mode-sweep').onclick = () => control({ mode: 'sweep' });
$('set-lb').onclick = () => { listSig = ''; control({ set: 'lb' }); };
$('set-seed').onclick = () => { listSig = ''; control({ set: 'seed' }); };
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
  setTab(hashTab());
})();
})();
