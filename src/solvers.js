/* Opus Lab solvers: Planner (hub layout + weighted A* over cyclic programs), Evolution (GA), Hybrid. */
(function (root) {
'use strict';
const OM = root.OM;
const { RNG, DIRS, ARMS, GLYPHS, hexKey, rotHex, mod6, compileSolution, initState, cloneState, step,
  components, prepProduct, matchComponent, evaluate } = OM;
const now = () => (typeof performance !== 'undefined' ? performance.now() : Date.now());
const clone = (x) => JSON.parse(JSON.stringify(x));

// ---------------------------------------------------------------- layout helpers
const ARM_WEIGHT = { arm1: 4, piston: 1.2, arm2: 2, arm3: 1.5, arm6: 1.5 };
function reachList(arm) {
  const def = ARMS[arm.type];
  const lens = def.piston ? [1, 2, 3] : [arm.len];
  const bases = arm.track && arm.track.hexes ? arm.track.hexes : [[arm.u, arm.v]];
  const out = [], seen = new Set(), own = new Set(bases.map(([u, v]) => hexKey(u, v)));
  for (const [bu, bv] of bases) for (const l of lens) for (let d = 0; d < 6; d++) {
    const u = bu + DIRS[d][0] * l, v = bv + DIRS[d][1] * l, k = hexKey(u, v);
    if (!seen.has(k) && !own.has(k)) { seen.add(k); out.push([u, v]); }
  }
  return out;
}
function straightTrack(rng, arm, n) {
  const d = DIRS[rng.int(6)], hexes = [];
  for (let i = 0; i < n; i++) hexes.push([arm.u + d[0] * i, arm.v + d[1] * i]);
  return { hexes };
}
function partCells(kind, puzzle, part) {
  if (kind === 'input') return puzzle.reagents[part.idx].atoms.map((a) => [a.u, a.v]);
  if (kind === 'output') return puzzle.products[part.idx].atoms.map((a) => [a.u, a.v]);
  return GLYPHS[part.type].cells;
}
function cellsAt(cells, u, v, rot) { return cells.map(([cu, cv]) => { const [ru, rv] = rotHex(cu, cv, rot); return [u + ru, v + rv]; }); }
function placeAnchored(rng, cells, anchors, occ, tries, anchorSet, wantTwo) {
  for (let t = 0; t < (tries || 40); t++) {
    const rot = rng.int(6);
    const rc = cellsAt(cells, 0, 0, rot);
    const ci = rng.int(rc.length);
    const a = rng.pick(anchors);
    const u = a[0] - rc[ci][0], v = a[1] - rc[ci][1];
    const abs = cellsAt(cells, u, v, rot);
    if (abs.some(([x, y]) => occ.has(hexKey(x, y)))) continue;
    if (wantTwo && anchorSet && abs.filter(([x, y]) => anchorSet.has(hexKey(x, y))).length < 2) continue;
    for (const [x, y] of abs) occ.add(hexKey(x, y));
    return { u, v, rot };
  }
  return null;
}
function occupiedBy(puzzle, sol, skip) {
  const occ = new Set();
  for (const a of sol.arms) { occ.add(hexKey(a.u, a.v)); if (a.track && a.track.hexes) for (const [u, v] of a.track.hexes) occ.add(hexKey(u, v)); }
  const add = (kind, list) => list.forEach((p) => { if (p === skip) return; for (const [x, y] of cellsAt(partCells(kind, puzzle, p), p.u, p.v, p.rot)) occ.add(hexKey(x, y)); });
  add('input', sol.inputs); add('output', sol.outputs); add('glyph', sol.glyphs);
  return occ;
}
function allParts(sol) {
  return [...sol.inputs.map((p) => ['input', p]), ...sol.outputs.map((p) => ['output', p]), ...sol.glyphs.map((p) => ['glyph', p])];
}
function pickArmType(rng, an) {
  const types = an.armTypes.length ? an.armTypes : ['arm1'];
  return rng.weighted(types.map((t) => [t, ARM_WEIGHT[t] || 1]));
}
function glyphList(rng, an, extraBonder) {
  const out = [];
  for (const g of OM.GLYPH_ORDER.concat(['multi'])) if (an.needs[g]) out.push(g);
  if (an.needs.bonder && extraBonder && rng.chance(extraBonder)) out.push('bonder');
  return out;
}
function layoutAround(puzzle, an, rng, arms, opts) {
  opts = opts || {};
  const sol = { arms, glyphs: [], inputs: [], outputs: [] };
  const anchors = []; const anchorSet = new Set();
  for (const a of arms) for (const h of reachList(a)) { const k = hexKey(h[0], h[1]); if (!anchorSet.has(k)) { anchorSet.add(k); anchors.push(h); } }
  const occ = new Set(arms.map((a) => hexKey(a.u, a.v)));
  for (const a of arms) if (a.track && a.track.hexes) for (const [u, v] of a.track.hexes) occ.add(hexKey(u, v));
  const free = opts.freeP || 0;
  const place = (cells, two) => {
    if (free && rng.chance(free)) {
      const fakeAnchors = []; for (let i = 0; i < 8; i++) fakeAnchors.push([rng.range(-4, 4), rng.range(-4, 4)]);
      return placeAnchored(rng, cells, fakeAnchors, occ, 20);
    }
    return placeAnchored(rng, cells, anchors, occ, 40, anchorSet, two);
  };
  for (const i of an.reagentsUsed) {
    const pos = place(puzzle.reagents[i].atoms.map((a) => [a.u, a.v]));
    if (!pos) return null; sol.inputs.push({ idx: i, ...pos });
  }
  for (const g of glyphList(rng, an, opts.extraBonder)) {
    const two = g === 'bonder' && rng.chance(0.5);
    const pos = place(GLYPHS[g].cells, two) || (two ? place(GLYPHS[g].cells, false) : null);
    if (!pos) return null; sol.glyphs.push({ type: g, ...pos });
  }
  for (let i = 0; i < puzzle.products.length; i++) {
    const pos = place(puzzle.products[i].atoms.map((a) => [a.u, a.v]));
    if (!pos) return null; sol.outputs.push({ idx: i, ...pos });
  }
  return sol;
}
function hubLayout(puzzle, an, rng, type, len, trackN) {
  type = type || pickArmType(rng, an);
  if (!len) len = ARMS[type].piston ? rng.weighted([[1, 3], [2, 1]]) : rng.weighted([[1, 6], [2, 3], [3, 1]]);
  const arm = { type, u: 0, v: 0, rot: 0, len, start: 0, tape: '' };
  if (trackN && an.allowed.track !== false) arm.track = { hexes: Array.from({ length: trackN }, (_, i) => [i, 0]) };
  return layoutAround(puzzle, an, rng, [arm], { extraBonder: 0.15 });
}

// ---------------------------------------------------------------- weighted A* for a cyclic single-arm program
class Heap {
  constructor() { this.a = []; }
  get size() { return this.a.length; }
  push(n) { const a = this.a; a.push(n); let i = a.length - 1; while (i > 0) { const p = (i - 1) >> 1; if (a[p].f <= n.f) break; a[i] = a[p]; i = p; } a[i] = n; }
  pop() {
    const a = this.a, top = a[0], last = a.pop();
    if (a.length) {
      let i = 0; const n = a.length;
      for (;;) { let l = 2 * i + 1, r = l + 1, m = i; let mf = last.f;
        if (l < n && a[l].f < mf) { m = l; mf = a[l].f; }
        if (r < n && a[r].f < mf) m = r;
        if (m === i) break; a[i] = a[m]; i = m; }
      a[i] = last;
    }
    return top;
  }
}
function boardKey(st) {
  const parts = [];
  for (const a of st.atoms.values()) parts.push(a.u * 4096 * 64 + a.v * 4096 + a.el * 128 + a.b * 2 + (a.g ? 1 : 0));
  parts.sort((x, y) => x - y);
  let s = '';
  for (const r of st.arms) s += r.u + ',' + r.v + ',' + mod6(r.rot) + ',' + r.len + ',' + (r.grabbing ? 1 : 0) + '|';
  return s + parts.join(',');
}
// Everything needed to search for a cyclic single-arm program on a fixed layout: the start state,
// the goal test (all products made + board back to its start), a progress heuristic and the legal moves.
function cycleCtx(puzzle, sol) {
  const rt = compileSolution(puzzle, sol, { allowEmpty: true });
  if (rt.err) return null;
  const s0 = initState(rt);
  const key0 = boardKey(s0);
  const s0set = new Set(); for (const a of s0.atoms.values()) s0set.add(hexKey(a.u, a.v) * 1024 + a.el * 64 + a.b);
  const nOut = rt.outputs.length, full = (1 << nOut) - 1;
  const preps = rt.outputs.map((o) => prepProduct(puzzle.products[o.idx]));
  const arm = rt.arms[0];
  const heur = (st, mask) => {
    if (mask === full) {
      const s = st.arms[0], r = mod6(s.rot - arm.rot);
      let stray = 0; for (const a of st.atoms.values()) if (!s0set.has(hexKey(a.u, a.v) * 1024 + a.el * 64 + a.b)) stray++;
      return Math.min(r, 6 - r) + Math.abs(s.len - arm.len) + Math.abs((s.trackIdx | 0) - (arm.trackIdx | 0)) + (s.grabbing ? 1 : 0) + 2 * stray;
    }
    const comps = components(st);
    let h = 0;
    for (let i = 0; i < nOut; i++) {
      if (mask & (1 << i)) continue;
      let best = 0; for (const c of comps) { const m = matchComponent(c, preps[i]); if (m > best) best = m; }
      h += (preps[i].size - best) * 2.5 + 2;
    }
    return h;
  };
  const maskOf = (st) => { let m = 0; for (let i = 0; i < nOut; i++) if (st.outCount[i] > 0) m |= 1 << i; return m; };
  const acts = (st) => {
    const s = st.arms[0], out = ['a', 'd'];
    if (!s.grabbing) {
      for (let gi = 0; gi < arm.grips.length; gi++) { const [u, v] = OM.gripPos(arm, s, gi); if (st.atoms.has(hexKey(u, v))) { out.push('f'); break; } }
    } else {
      out.push('r');
      if (s.held.some((h) => h && (h.b || h.t || arm.grips.length > 1))) out.push('q', 'e');
    }
    if (arm.piston) { if (s.len < 3) out.push('w'); if (s.len > 1) out.push('s'); }
    if (arm.track) { const n = arm.track.hexes.length; if (arm.track.loop || s.trackIdx < n - 1) out.push('g'); if (arm.track.loop || s.trackIdx > 0) out.push('t'); }
    return out;
  };
  const override = rt.arms.map(() => 'O');
  const apply = (st, act) => { const n = cloneState(st); override[0] = act; step(rt, n, override); return n; };
  return { rt, s0, key0, full, nOut, heur, maskOf, acts, apply };
}

// ---------------------------------------------------------------- learned policies (NRPA-style softmax over decision codes)
function choose(cands, pol, rng, seq, want) {
  if (want) {
    const k = cands.findIndex((c) => c.code === want);
    if (k >= 0) { if (seq) seq.push({ code: cands[k].code, legal: cands.map((c) => c.code) }); return cands[k]; }
  }
  let z = 0; const w = new Array(cands.length);
  for (let i = 0; i < cands.length; i++) { w[i] = Math.exp(pol ? pol.get(cands[i].code) || 0 : 0); z += w[i]; }
  let r = rng.next() * z, k = 0;
  for (; k < cands.length - 1; k++) { if ((r -= w[k]) < 0) break; }
  if (seq) seq.push({ code: cands[k].code, legal: cands.map((c) => c.code) });
  return cands[k];
}
function adapt(pol, seq, alpha) {
  const next = new Map(pol);
  for (const { code, legal } of seq) {
    let z = 0; for (const c of legal) z += Math.exp(pol.get(c) || 0);
    next.set(code, (next.get(code) || 0) + alpha);
    for (const c of legal) next.set(c, (next.get(c) || 0) - alpha * Math.exp(pol.get(c) || 0) / z);
  }
  return next;
}
// Hub layout where every choice (arm type/length, each part's exact placement) is drawn from a policy.
function sampleHubLayout(puzzle, an, rng, pol, seq, force, opts) {
  opts = opts || {};
  const armCands = [];
  for (const t of (an.armTypes.length ? an.armTypes : ['arm1'])) for (const l of (ARMS[t].piston ? [1, 2] : [1, 2, 3])) armCands.push({ code: `A:${t}:${l}`, t, l });
  const fa = force && force.arms[0];
  const ac = choose(armCands, pol, rng, seq, fa && `A:${fa.type}:${fa.len}`);
  const arm = { type: ac.t, u: 0, v: 0, rot: 0, len: ac.l, start: 0, tape: '' };
  if (opts.tracks && an.allowed.track !== false) {
    const ft = force && force.arms[0].track ? `T:${force.arms[0].track.hexes.length}` : (force ? 'T:0' : null);
    const tc = choose([{ code: 'T:0', n: 0 }, { code: 'T:2', n: 2 }, { code: 'T:3', n: 3 }, { code: 'T:4', n: 4 }], pol, rng, seq, ft);
    if (tc.n) arm.track = { hexes: Array.from({ length: tc.n }, (_, i) => [i, 0]) };
  }
  const sol = { arms: [arm], glyphs: [], inputs: [], outputs: [] };
  const anchors = reachList(arm);
  const occ = new Set([hexKey(0, 0)]);
  if (arm.track) for (const [u, v] of arm.track.hexes) occ.add(hexKey(u, v));
  const items = [];
  for (const i of an.reagentsUsed) items.push(['input', { idx: i }]);
  for (const g of OM.GLYPH_ORDER.concat(['multi'])) if (an.needs[g]) items.push(['glyph', { type: g }]);
  const wantXB = force ? (force.glyphs.filter((g) => g.type === 'bonder').length > 1 ? 'XB:1' : 'XB:0') : null;
  if (an.needs.bonder && choose([{ code: 'XB:0' }, { code: 'XB:1' }], pol, rng, seq, wantXB).code === 'XB:1') items.push(['glyph', { type: 'bonder' }]);
  const queue = force ? { input: force.inputs.slice(), output: force.outputs.slice(), glyph: force.glyphs.slice() } : null;
  for (let i = 0; i < puzzle.products.length; i++) items.push(['output', { idx: i }]);
  items.forEach(([kind, part], j) => { part._j = j; part._kind = kind; });
  for (const [kind, part] of items) {
    const cells = partCells(kind, puzzle, part);
    const seen = new Set(), cands = [];
    for (const a of anchors) for (let rot = 0; rot < 6; rot++) {
      const rc = cellsAt(cells, 0, 0, rot);
      for (const c of rc) {
        const u = a[0] - c[0], v = a[1] - c[1];
        const code = `P:${kind}:${part.idx != null ? part.idx : part.type}:${part._j}:${u},${v},${rot}`;
        if (seen.has(code)) continue; seen.add(code);
        if (cellsAt(cells, u, v, rot).some(([x, y]) => occ.has(hexKey(x, y)))) continue;
        cands.push({ code, u, v, rot });
      }
    }
    if (!cands.length) return null;
    let want = null;
    if (queue) {
      const q = queue[kind], ti = q.findIndex((x) => (kind === 'glyph' ? x.type === part.type : x.idx === part.idx));
      if (ti >= 0) { const t = q.splice(ti, 1)[0]; want = `P:${kind}:${part.idx != null ? part.idx : part.type}:${part._j}:${t.u},${t.v},${t.rot}`; }
    }
    const c = choose(cands, pol, rng, seq, want);
    for (const [x, y] of cellsAt(cells, c.u, c.v, c.rot)) occ.add(hexKey(x, y));
    const placed = kind === 'glyph' ? { type: part.type, u: c.u, v: c.v, rot: c.rot } : { idx: part.idx, u: c.u, v: c.v, rot: c.rot };
    (kind === 'input' ? sol.inputs : kind === 'output' ? sol.outputs : sol.glyphs).push(placed);
  }
  return sol;
}

function planCycle(puzzle, sol, opts) {
  const ctx = cycleCtx(puzzle, sol);
  if (!ctx) return { tape: null, expansions: 0 };
  const { rt, s0, key0, full } = ctx;
  const W = opts.W || 1.5, maxDepth = opts.maxDepth || 40, budget = opts.budget || 3000;
  const heur = ctx.heur;
  const maskOf = ctx.maskOf;
  const heap = new Heap();
  const seen = new Map();
  heap.push({ st: s0, g: 0, f: 0, path: '' });
  seen.set(key0 + '#0', 0);
  let exp = 0;
  while (heap.size && exp < budget) {
    const node = heap.pop(); exp++;
    if (node.g >= maxDepth) continue;
    for (const act of ctx.acts(node.st)) {
      const st = ctx.apply(node.st, act);
      if (st.err) continue;
      const mask = maskOf(st);
      const k = boardKey(st);
      if (mask === full && k === key0) return { tape: node.path + act, expansions: exp };
      const fk = k + '#' + mask, g = node.g + 1;
      const prev = seen.get(fk);
      if (prev !== undefined && prev <= g) continue;
      seen.set(fk, g);
      heap.push({ st, g, f: g + W * heur(st, mask), path: node.path + act });
    }
  }
  return { tape: null, expansions: exp };
}

// ---------------------------------------------------------------- shared bookkeeping
class BaseSolver {
  constructor(puzzle, seed) {
    this.p = puzzle; this.an = OM.analyzePuzzle(puzzle); this.rng = new RNG(seed);
    this.best = null; this.history = []; this.elapsed = 0; this.stats = { evals: 0 };
    this.target = 6 * (puzzle.outputScale || 1);
  }
  record(sol, score, how) {
    if (this.best && this.best.score.sum <= score.sum) return false;
    this.best = { sol: clone(sol), score, at: this.elapsed, how };
    this.history.push({ t: this.elapsed, sum: score.sum });
    return true;
  }
  iterate(ms) {
    const t0 = now(), end = t0 + ms;
    if (!this.an.supported) { this.elapsed += ms; return; }
    do { this.work(end); } while (now() < end);
    this.elapsed += now() - t0;
  }
  progress() { return { ...this.stats }; }
  // continue from a saved result: re-check it against the current simulator, keep its history and time
  adopt(saved) {
    if (saved.elapsed > this.elapsed) this.elapsed = saved.elapsed;
    if (saved.history && !this.history.length) this.history = saved.history.slice();
    const ev = evaluate(this.p, saved.best.sol);
    if (!ev.ok) return null;
    const entry = { sol: clone(saved.best.sol), score: ev.score };
    if (!this.best || ev.score.sum < this.best.score.sum) {
      this.best = { sol: entry.sol, score: ev.score, at: saved.best.at || 0, how: (saved.best.how || '') + ' (restored)' };
      const last = this.history[this.history.length - 1];
      if (!last || last.sum !== ev.score.sum) this.history.push({ t: this.elapsed, sum: ev.score.sum });
    }
    return entry;
  }
}

// ---------------------------------------------------------------- Approach 1: Planner
class PlannerSolver extends BaseSolver {
  constructor(puzzle, seed) {
    super(puzzle, seed);
    this.pool = []; this.budget = 1500; this.fails = 0; this.lpol = new Map(); this.tracks = false; this.maxDepth = 44;
    Object.assign(this.stats, { layouts: 0, plans: 0, expansions: 0, budget: this.budget, learned: 0, policyUpdates: 0 });
  }
  adopt(saved) {
    const e = super.adopt(saved);
    if (e && e.sol.arms.length === 1) { this.pool.push(e); this.pool.sort((a, b) => a.score.sum - b.score.sum); }
    return e;
  }
  perturb(src) {
    const rng = this.rng, sol = clone(src);
    sol.arms[0].tape = '';
    const r = rng.next();
    if (r < 0.55) {
      const parts = allParts(sol); const [kind, part] = rng.pick(parts);
      const occ = occupiedBy(this.p, sol, part);
      const anchors = reachList(sol.arms[0]);
      const pos = placeAnchored(rng, partCells(kind, this.p, part), anchors, occ, 40);
      if (!pos) return null; Object.assign(part, pos);
      return sol;
    } else if (r < 0.75) {
      const parts = allParts(sol); const [kind, part] = rng.pick(parts);
      const old = { u: part.u, v: part.v, rot: part.rot };
      part.rot = mod6(part.rot + (rng.chance(0.5) ? 1 : -1));
      const occ = occupiedBy(this.p, sol, part);
      if (cellsAt(partCells(kind, this.p, part), part.u, part.v, part.rot).some(([x, y]) => occ.has(hexKey(x, y)))) { Object.assign(part, old); return null; }
      return sol;
    }
    // new layout with the same arm (and track) choice
    return hubLayout(this.p, this.an, rng, sol.arms[0].type, rng.chance(0.5) ? sol.arms[0].len : 0, sol.arms[0].track ? sol.arms[0].track.hexes.length : 0);
  }
  work(end) {
    const rng = this.rng;
    // Layout source: 35% local perturbation of a good layout, 40% the learned layout policy, 25% uniform exploration.
    let sol = null, seq = null;
    const r = rng.next();
    if (this.pool.length && r < 0.35) sol = this.perturb(this.pool[Math.min(this.pool.length - 1, rng.int(Math.min(4, this.pool.length)))].sol);
    else if (r < 0.75 && this.learned !== false) { seq = []; sol = sampleHubLayout(this.p, this.an, rng, this.lpol, seq, null, { tracks: this.tracks }); this.stats.learned++; }
    else sol = hubLayout(this.p, this.an, rng, null, 0, this.tracks && rng.chance(this.trackP || 0.6) ? rng.range(2, 4) : 0);
    this.stats.layouts++;
    if (!sol) return;
    const res = planCycle(this.p, sol, { budget: this.budget, W: rng.pick([1.2, 1.6, 2.4]), maxDepth: this.maxDepth });
    this.stats.expansions += res.expansions;
    if (!res.tape) {
      if (++this.fails > 30 && this.budget < 40000) { this.budget = Math.round(this.budget * 1.6); this.fails = 0; this.stats.budget = this.budget; }
      return;
    }
    this.fails = 0; this.stats.plans++;
    sol.arms[0].tape = res.tape;
    const prevBest = this.best ? this.best.score.sum : Infinity;
    const sc = this.consider(sol);
    // reward-weighted policy update: pull the layout policy toward layouts that came out near the best
    if (seq && sc && sc.sum <= prevBest * 1.08) { this.lpol = adapt(this.lpol, seq, sc.sum < prevBest ? 1.0 : 0.4); this.stats.policyUpdates++; }
  }
  consider(sol) {
    let ev = evaluate(this.p, sol); this.stats.evals++;
    if (!ev.ok) return null;
    // prune glyphs that turned out to be unnecessary
    for (let i = sol.glyphs.length - 1; i >= 0; i--) {
      const t = clone(sol); t.glyphs.splice(i, 1);
      const e2 = evaluate(this.p, t); this.stats.evals++;
      if (e2.ok && e2.score.sum < ev.score.sum) { sol = t; ev = e2; }
    }
    const entry = { sol: clone(sol), score: ev.score };
    if (!this.pool.some((p) => p.score.sum === entry.score.sum && JSON.stringify(p.sol) === JSON.stringify(entry.sol))) {
      this.pool.push(entry); this.pool.sort((a, b) => a.score.sum - b.score.sum); if (this.pool.length > 16) this.pool.pop();
    }
    this.record(sol, ev.score, 'planner');
    return ev.score;
  }
}

// ---------------------------------------------------------------- Approach 2: Evolution (steady-state GA)
const TAPE_W = [['f', 2], ['r', 2], ['a', 2.2], ['d', 2.2], ['q', 0.6], ['e', 0.6], ['O', 0.5]];
const PISTON_W = [['w', 1], ['s', 1]];
function randInstr(rng, arm) { return rng.weighted(ARMS[arm.type].piston ? TAPE_W.concat(PISTON_W) : TAPE_W); }
function randomTape(rng, arm) { const n = rng.range(4, 12); let t = ''; for (let i = 0; i < n; i++) t += randInstr(rng, arm); return rng.chance(0.6) ? t + 'X' : t; }
// a "move" macro: optional turn to a pick-up spot, grab, turn k (maybe pivot / extend), drop
function macro(rng, arm) {
  const turn = (k) => (k > 0 ? 'a' : 'd').repeat(Math.abs(k));
  let m = rng.chance(0.4) ? turn(rng.pick([-2, -1, 1, 2])) : '';
  m += 'f';
  if (ARMS[arm.type].piston && rng.chance(0.4)) m += rng.pick(['w', 's']);
  m += turn(rng.pick([-3, -2, -1, 1, 2, 3]));
  if (rng.chance(0.25)) m += rng.pick(['q', 'e']);
  return m + 'r';
}
function macroTape(rng, arm) { let t = ''; const n = rng.weighted([[1, 3], [2, 3], [3, 1]]); for (let i = 0; i < n; i++) t += macro(rng, arm); return t + 'X'; }
const MUT_OPS = [
  ['tapePoint', 4], ['tapeInsert', 2.2], ['tapeDelete', 2.2], ['tapeSwap', 1], ['tapeDup', 0.6],
  ['partReanchor', 2], ['partShift', 1], ['partRotate', 1], ['armShift', 0.5], ['armRot', 0.7], ['armLen', 0.7],
  ['armType', 0.5], ['start', 0.6], ['toggleReset', 0.6], ['addArm', 0.12], ['removeArm', 0.15], ['macroInsert', 1.2],
];
class EvoSolver extends BaseSolver {
  constructor(puzzle, seed, opts) {
    super(puzzle, seed);
    this.opts = opts || {};
    this.N = this.opts.popSize || 60;
    this.pop = [];
    this.stagnant = 0; this.lastBestFit = -Infinity;
    Object.assign(this.stats, { generations: 0, restarts: 0, bestFitness: 0, solvedInPop: 0 });
  }
  randomSolution() {
    const rng = this.rng, an = this.an;
    const nArms = an.armTypes.some((t) => t !== 'arm1') || an.armTypes.length ? rng.weighted([[1, 6], [2, 3]]) : 1;
    const arms = [];
    for (let i = 0; i < nArms; i++) {
      const type = pickArmType(rng, an);
      let u = 0, v = 0;
      if (i > 0) { do { u = rng.range(-3, 3); v = rng.range(-3, 3); } while (arms.some((a) => a.u === u && a.v === v) || OM.hexDist(u, v) < 2 || OM.hexDist(u, v) > 4); }
      const len = ARMS[type].piston ? rng.range(1, 2) : rng.weighted([[1, 5], [2, 3], [3, 1]]);
      arms.push({ type, u, v, rot: rng.int(6), len, start: 0, tape: '' });
    }
    const sol = layoutAround(this.p, an, rng, arms, { freeP: 0.12, extraBonder: 0.15 });
    if (!sol) return null;
    for (const a of sol.arms) a.tape = rng.chance(0.6) ? macroTape(rng, a) : randomTape(rng, a);
    return sol;
  }
  fitness(ev) {
    if (ev.ok) return 1e6 - ev.score.sum;
    if (ev.compileError) return -1;
    return 5000 * ev.outFrac + 300 * ev.bestOut + 200 * ev.bestAsm + (ev.err && !/early|finish/.test(ev.err) ? 0 : 25) + Math.min(ev.cycles, 40) * 0.25;
  }
  adopt(saved) {
    const e = super.adopt(saved);
    if (!e) return null;
    if (this.inited) this.inject(e); else this.opts.seeds = (this.opts.seeds || []).concat([e]);
    return e;
  }
  evalSol(sol) {
    const rt0 = sol.arms.reduce((m, a) => Math.max(m, OM.expandTape(a, ARMS[a.type]).tape.length), 1);
    const maxCycles = Math.min(900, rt0 * (this.target + 3) + 60);
    const ev = evaluate(this.p, sol, { progress: true, maxCycles, earlyStop: rt0 * 3 + 40 });
    this.stats.evals++;
    const fit = this.fitness(ev);
    if (ev.ok) this.record(sol, ev.score, this.opts.tag || 'evolution');
    return { sol, fit, ok: ev.ok, sum: ev.ok ? ev.score.sum : null };
  }
  init(seeds) {
    this.pop = [];
    if (seeds && seeds.length) {
      for (const s of seeds) this.pop.push(this.evalSol(clone(s.sol || s)));
      let guard = 0;
      while (this.pop.length < this.N && guard++ < this.N * 4) {
        const base = this.rng.pick(seeds); const c = clone(base.sol || base);
        const n = 1 + this.rng.int(2); for (let i = 0; i < n; i++) this.mutate(c);
        this.pop.push(this.evalSol(c));
      }
    }
    let guard = 0;
    while (this.pop.length < this.N && guard++ < this.N * 10) { const s = this.randomSolution(); if (s) this.pop.push(this.evalSol(s)); }
    this.inited = true;
  }
  tournament(k) { let b = null; for (let i = 0; i < k; i++) { const c = this.rng.pick(this.pop); if (!b || c.fit > b.fit) b = c; } return b; }
  crossover(a, b) {
    const rng = this.rng, c = clone(a.sol);
    if (a.sol.arms.length === b.sol.arms.length) {
      c.arms.forEach((arm, i) => {
        if (rng.chance(0.5)) {
          const o = b.sol.arms[i];
          if (rng.chance(0.5)) c.arms[i] = clone(o);
          else { // one-point tape crossover
            const x = rng.int(arm.tape.length + 1), y = rng.int(o.tape.length + 1);
            arm.tape = (arm.tape.slice(0, x) + o.tape.slice(y)).slice(0, 40);
          }
        }
      });
    }
    for (const key of ['inputs', 'outputs', 'glyphs']) {
      c[key].forEach((p, i) => { const q = b.sol[key][i]; if (q && rng.chance(0.3)) Object.assign(p, { u: q.u, v: q.v, rot: q.rot }); });
    }
    return c;
  }
  mutate(sol) {
    const rng = this.rng, op = rng.weighted(MUT_OPS);
    const arm = rng.pick(sol.arms);
    switch (op) {
      case 'tapePoint': if (arm.tape.length) { const i = rng.int(arm.tape.length); arm.tape = arm.tape.slice(0, i) + randInstr(rng, arm) + arm.tape.slice(i + 1); } break;
      case 'tapeInsert': if (arm.tape.length < 40) { const i = rng.int(arm.tape.length + 1); arm.tape = arm.tape.slice(0, i) + randInstr(rng, arm) + arm.tape.slice(i); } break;
      case 'tapeDelete': if (arm.tape.length > 1) { const i = rng.int(arm.tape.length); arm.tape = arm.tape.slice(0, i) + arm.tape.slice(i + 1); } break;
      case 'tapeSwap': if (arm.tape.length > 1) { const i = rng.int(arm.tape.length - 1); const t = arm.tape.split(''); [t[i], t[i + 1]] = [t[i + 1], t[i]]; arm.tape = t.join(''); } break;
      case 'tapeDup': if (arm.tape.length > 2 && arm.tape.length < 30) { const i = rng.int(arm.tape.length - 1), l = 1 + rng.int(Math.min(4, arm.tape.length - i)); arm.tape = arm.tape.slice(0, i + l) + arm.tape.slice(i, i + l) + arm.tape.slice(i + l); } break;
      case 'partReanchor': case 'partShift': case 'partRotate': {
        const [kind, part] = rng.pick(allParts(sol));
        const occ = occupiedBy(this.p, sol, part);
        const cells = partCells(kind, this.p, part);
        if (op === 'partReanchor') {
          const anchors = []; for (const a of sol.arms) anchors.push(...reachList(a));
          const pos = placeAnchored(rng, cells, anchors, occ, 30); if (pos) Object.assign(part, pos);
        } else {
          const cand = { u: part.u, v: part.v, rot: part.rot };
          if (op === 'partShift') { const d = DIRS[rng.int(6)]; cand.u += d[0]; cand.v += d[1]; } else cand.rot = mod6(cand.rot + (rng.chance(0.5) ? 1 : -1));
          if (!cellsAt(cells, cand.u, cand.v, cand.rot).some(([x, y]) => occ.has(hexKey(x, y)))) Object.assign(part, cand);
        }
        break;
      }
      case 'armShift': { const d = DIRS[rng.int(6)]; const u = arm.u + d[0], v = arm.v + d[1]; const occ = occupiedBy(this.p, sol); if (!occ.has(hexKey(u, v))) { arm.u = u; arm.v = v; } break; }
      case 'armRot': arm.rot = mod6(arm.rot + (rng.chance(0.5) ? 1 : -1)); break;
      case 'armLen': arm.len = Math.max(1, Math.min(3, arm.len + (rng.chance(0.5) ? 1 : -1))); break;
      case 'armType': { const t = pickArmType(rng, this.an); if (!ARMS[t].piston) arm.tape = arm.tape.replace(/[ws]/g, ''); arm.type = t; break; }
      case 'start': arm.start = Math.max(0, (arm.start | 0) + (rng.chance(0.5) ? 1 : -1)); break;
      case 'toggleReset': arm.tape = arm.tape.endsWith('X') ? arm.tape.slice(0, -1) : arm.tape + 'X'; break;
      case 'addArm': if (sol.arms.length < 3) {
        const occ = occupiedBy(this.p, sol);
        for (let t = 0; t < 20; t++) {
          const u = rng.range(-4, 4), v = rng.range(-4, 4);
          if (occ.has(hexKey(u, v))) continue;
          const type = pickArmType(rng, this.an);
          const a = { type, u, v, rot: rng.int(6), len: rng.range(1, 2), start: 0, tape: '' };
          a.tape = macroTape(rng, a); sol.arms.push(a); break;
        }
        break;
      }
      case 'macroInsert': { const t = arm.tape.replace(/X$/, ''); const i = rng.int(t.length + 1); arm.tape = (t.slice(0, i) + macro(rng, arm) + t.slice(i)).slice(0, 40) + (arm.tape.endsWith('X') ? 'X' : ''); break; }
      case 'removeArm': if (sol.arms.length > 1) sol.arms.splice(rng.int(sol.arms.length), 1); break;
    }
    if (!arm.tape.length) arm.tape = randInstr(rng, arm);
  }
  work(end) {
    if (!this.inited) { this.init(this.opts.seeds); return; }
    const rng = this.rng;
    for (let it = 0; it < 8; it++) {
      const a = this.tournament(3);
      const child = rng.chance(0.35) ? this.crossover(a, this.tournament(3)) : clone(a.sol);
      const n = 1 + (rng.chance(0.4) ? rng.int(3) : 0);
      for (let i = 0; i < n; i++) this.mutate(child);
      const ind = this.evalSol(child);
      // replace the worst of a random sample
      let wi = -1; for (let k = 0; k < 4; k++) { const j = rng.int(this.pop.length); if (wi < 0 || this.pop[j].fit < this.pop[wi].fit) wi = j; }
      if (ind.fit >= this.pop[wi].fit) this.pop[wi] = ind;
    }
    this.stats.generations = Math.floor(this.stats.evals / this.N);
    let bf = -Infinity, solved = 0; for (const p of this.pop) { if (p.fit > bf) bf = p.fit; if (p.ok) solved++; }
    this.stats.bestFitness = Math.round(bf); this.stats.solvedInPop = solved;
    if (bf > this.lastBestFit + 1e-9) { this.lastBestFit = bf; this.stagnant = 0; } else this.stagnant++;
    if (this.stagnant > 400) { // restart: keep a few elites
      this.pop.sort((x, y) => y.fit - x.fit);
      const keep = this.pop.slice(0, 4);
      this.inited = false; this.init(this.opts.reseed ? this.opts.reseed() : null);
      this.pop.splice(0, 4, ...keep);
      this.stagnant = 0; this.stats.restarts++;
    }
  }
  inject(entry) {
    const ind = this.evalSol(clone(entry.sol));
    let wi = 0; for (let j = 1; j < this.pop.length; j++) if (this.pop[j].fit < this.pop[wi].fit) wi = j;
    if (this.pop.length) this.pop[wi] = ind; else this.pop.push(ind);
  }
}

// ---------------------------------------------------------------- systematic neighbourhood (variable neighbourhood descent)
function* neighbourhood(puzzle, an, sol) {
  const types = an.armTypes.length ? an.armTypes : ['arm1'];
  for (let ai = 0; ai < sol.arms.length; ai++) {
    const t = sol.arms[ai].tape;
    for (let i = 0; i < t.length; i++) { const c = clone(sol); c.arms[ai].tape = t.slice(0, i) + t.slice(i + 1); if (c.arms[ai].tape) yield c; }
    for (let i = 0; i + 1 < t.length; i++) { if (t[i] === t[i + 1]) continue; const c = clone(sol); const a = t.split(''); [a[i], a[i + 1]] = [a[i + 1], a[i]]; c.arms[ai].tape = a.join(''); yield c; }
    for (let i = 0; i + 1 < t.length; i++) { // merge "turn there, turn back" pairs into nothing / flip turn direction of a run
      const pair = t[i] + t[i + 1];
      if (pair === 'ad' || pair === 'da' || pair === 'qe' || pair === 'eq') { const c = clone(sol); c.arms[ai].tape = t.slice(0, i) + t.slice(i + 2); if (c.arms[ai].tape) yield c; }
    }
    { const c = clone(sol); c.arms[ai].tape = t.endsWith('X') ? t.slice(0, -1) : t + 'X'; if (c.arms[ai].tape) yield c; }
    for (const ty of types) { if (ty === sol.arms[ai].type) continue; const c = clone(sol); c.arms[ai].type = ty; if (!ARMS[ty].piston) c.arms[ai].tape = c.arms[ai].tape.replace(/[ws]/g, '') || 'a'; yield c; }
    for (const dl of [-1, 1]) { const l = sol.arms[ai].len + dl; if (l < 1 || l > 3) continue; const c = clone(sol); c.arms[ai].len = l; yield c; }
    if (sol.arms.length > 1) { const c = clone(sol); c.arms.splice(ai, 1); yield c; }
  }
  const kinds = ['inputs', 'outputs', 'glyphs'];
  for (const k of kinds) for (let i = 0; i < sol[k].length; i++) {
    for (let d = 0; d < 6; d++) { const c = clone(sol); c[k][i].u += DIRS[d][0]; c[k][i].v += DIRS[d][1]; yield c; }
    for (const dr of [1, -1]) { const c = clone(sol); c[k][i].rot = mod6(c[k][i].rot + dr); yield c; }
  }
  for (let i = 0; i < sol.glyphs.length; i++) { const c = clone(sol); c.glyphs.splice(i, 1); yield c; }
}
class Polisher {
  constructor(puzzle, an) { this.p = puzzle; this.an = an; this.cur = null; this.gen = null; this.done = true; this.evals = 0; this.improvements = 0; }
  reset(entry) { this.cur = { sol: clone(entry.sol), score: entry.score }; this.gen = neighbourhood(this.p, this.an, this.cur.sol); this.done = false; }
  run(end) {
    while (!this.done && now() < end) {
      const n = this.gen.next();
      if (n.done) { this.done = true; return null; }
      const ev = evaluate(this.p, n.value); this.evals++;
      if (ev.ok && ev.score.sum < this.cur.score.sum) {
        this.cur = { sol: n.value, score: ev.score }; this.improvements++;
        this.gen = neighbourhood(this.p, this.an, this.cur.sol);
        return this.cur;
      }
    }
    return null;
  }
}

// ---------------------------------------------------------------- Approach 3: Hybrid (planner seeds -> descent + GA polish)
class HybridSolver extends BaseSolver {
  constructor(puzzle, seed) {
    super(puzzle, seed);
    this.planner = new PlannerSolver(puzzle, seed ^ 0x5bd1e995);
    this.evo = null; this.injected = new Set();
    this.polisher = new Polisher(puzzle, this.an); this.polishedSums = new Set();
    Object.assign(this.stats, { phase: 'planning' });
  }
  adopt(saved) { const e = super.adopt(saved); if (e) this.planner.adopt({ best: { sol: e.sol, score: e.score }, elapsed: 0 }); return e; }
  sync(src, how) { if (src.best) this.record(src.best.sol, src.best.score, how || (src.best.how === 'planner' ? 'planner seed' : 'evolved polish')); }
  work(end) {
    const t = now();
    if (!this.planner.best || (this.planner.pool.length < 3 && this.elapsed < 4000)) {
      this.planner.iterate(Math.max(5, end - t)); this.sync(this.planner); return;
    }
    if (!this.evo) {
      this.evo = new EvoSolver(this.p, this.rng.int(1e9), { popSize: 40, seeds: this.planner.pool.slice(0, 8), tag: 'polish', reseed: () => this.planner.pool.slice(0, 8) });
      this.stats.phase = 'polishing';
    }
    const left = Math.max(6, end - t);
    // 1) descent on the current best (or the next unpolished pool entry)
    if (this.polisher.done) {
      const cands = [this.best, ...this.planner.pool].filter(Boolean);
      const next = cands.find((e) => !this.polishedSums.has(e.score.sum + ':' + JSON.stringify(e.sol)));
      if (next) { this.polishedSums.add(next.score.sum + ':' + JSON.stringify(next.sol)); this.polisher.reset(next); }
    }
    if (!this.polisher.done) {
      const r = this.polisher.run(now() + left * 0.4);
      if (r) { this.record(r.sol, r.score, 'descent'); if (this.evo.inited) this.evo.inject(r); }
    }
    // 2) keep planning for new seeds, 3) GA recombination
    this.planner.iterate(left * 0.3);
    for (const e of this.planner.pool.slice(0, 4)) {
      const k = e.score.sum + ':' + JSON.stringify(e.sol);
      if (!this.injected.has(k) && this.evo.inited) { this.injected.add(k); this.evo.inject(e); }
    }
    this.evo.iterate(Math.max(3, end - now()));
    this.sync(this.planner); this.sync(this.evo);
  }
  progress() {
    return { phase: this.stats.phase, evals: this.planner.stats.evals + (this.evo ? this.evo.stats.evals : 0) + this.polisher.evals, layouts: this.planner.stats.layouts, plans: this.planner.stats.plans, generations: this.evo ? this.evo.stats.generations : 0, descents: this.polisher.improvements };
  }
}


// ---------------------------------------------------------------- Approach 2, version 2: Evolution v2
// Changes from v1:
//  * station-aware route macros: tapes are built as "turn to a part, grab, turn to another part, drop" with
//    the turn counts computed from where the parts actually sit around each arm (grammar-guided variation)
//  * reaction-progress fitness: credit for the projections/bonds/calcifications the recipe needs, so the
//    search gets a signal long before the first product is delivered
//  * island model (4 islands) with migration, per-island adaptive mutation and island restarts
//  * memetic step: periodic neighbourhood descent on the champion to lower Sum
function armStations(puzzle, sol, arm) {
  const owner = new Map();
  const add = (kind, list) => list.forEach((p) => { for (const [x, y] of cellsAt(partCells(kind, puzzle, p), p.u, p.v, p.rot)) owner.set(hexKey(x, y), kind === 'glyph' ? 'glyph:' + p.type : kind); });
  add('input', sol.inputs); add('output', sol.outputs); add('glyph', sol.glyphs);
  const out = [];
  const bases = arm.track && arm.track.hexes ? arm.track.hexes : [[arm.u, arm.v]];
  const i0 = Math.max(0, bases.findIndex(([u, v]) => u === arm.u && v === arm.v));
  bases.forEach(([bu, bv], i) => {
    for (let d = 0; d < 6; d++) {
      const k = hexKey(bu + DIRS[d][0] * arm.len, bv + DIRS[d][1] * arm.len);
      if (owner.has(k)) out.push({ i: i - i0, d, kind: owner.get(k) });
    }
  });
  return out;
}
function routeTape(rng, arm, stations, transfers) {
  if (!stations.length) return macroTape(rng, arm);
  let cur = arm.rot, pos = 0, t = '';
  const turnTo = (st) => {
    const d = st.d === undefined ? st : st.d;
    if (st.i !== undefined) { while (pos < st.i) { t += 'g'; pos++; } while (pos > st.i) { t += 't'; pos--; } }
    let k = mod6(d - cur); if (k > 3) k -= 6; t += (k > 0 ? 'a' : 'd').repeat(Math.abs(k)); cur = d;
  };
  const ins = stations.filter((x) => x.kind === 'input'), mids = stations.filter((x) => x.kind.startsWith('glyph')), outs = stations.filter((x) => x.kind === 'output');
  const n = transfers || rng.weighted([[1, 2], [2, 3], [3, 3], [4, 2], [5, 1]]);
  for (let i = 0; i < n; i++) {
    const from = rng.pick(ins.length && (rng.chance(0.65) || !mids.length) ? ins : (mids.length ? mids : stations));
    const toPool = rng.chance(0.5) && mids.length ? mids : (outs.length && rng.chance(0.6) ? outs : stations);
    const to = rng.pick(toPool);
    turnTo(from); t += 'f';
    if (to.d === from.d && to.i === from.i) t += rng.pick(['a', 'd']) + (rng.chance(0.5) ? '' : 'a');
    turnTo(to);
    if (rng.chance(0.2)) t += rng.pick(['q', 'e']);
    t += 'r';
  }
  return t + 'X';
}
class EvoSolverV2 extends EvoSolver {
  constructor(puzzle, seed, opts) {
    super(puzzle, seed, Object.assign({ popSize: 80 }, opts || {}));
    this.K = 4; this.islands = []; this.cur = 0; this.steps = 0;
    this.polisher = new Polisher(puzzle, this.an); this.lastPolish = 0; this.polishedKey = null;
    // reaction events one product needs (for reaction-progress credit)
    const rec = this.an.recipe || { products: 1, proj: 0, calcs: 0 };
    const k = rec.products || 1;
    this.needEv = {};
    for (const g of ['proj', 'calc', 'purif', 'dup', 'anim', 'disp', 'unif']) if (this.an.needs[g]) this.needEv[g] = Math.max(1, (rec[g] || 0) / k);
    const nb = (kind) => puzzle.products.reduce((s, m) => s + m.bonds.filter((b) => (b[2] === 't') === kind).length, 0) / puzzle.products.length;
    if (this.an.needs.bonder || this.an.needs.multi) this.needEv.bonder = Math.max(1, nb(false));
    if (this.an.needs.triplex) this.needEv.triplex = Math.max(1, nb(true) * 3);
    if (this.an.needs.unbonder) this.needEv.unbonder = 1;
    Object.assign(this.stats, { islands: this.K, migrations: 0, polishGains: 0 });
  }
  stationsNeeded() {
    if (this.nStations == null) {
      let n = this.an.reagentsUsed.length + this.p.products.length;
      for (const g of Object.keys(this.an.needs)) if (this.an.needs[g]) n += GLYPHS[g].cells.length > 1 ? 2 : 1;
      this.nStations = n;
    }
    return this.nStations;
  }
  randomSolution() {
    const rng = this.rng, an = this.an;
    const nArms = rng.weighted([[1, 6], [2, 3]]);
    const arms = [];
    for (let i = 0; i < nArms; i++) {
      const type = pickArmType(rng, an);
      let u = 0, v = 0;
      if (i > 0) { do { u = rng.range(-3, 3); v = rng.range(-3, 3); } while (arms.some((a) => a.u === u && a.v === v) || OM.hexDist(u, v) < 2 || OM.hexDist(u, v) > 4); }
      const len = ARMS[type].piston ? rng.range(1, 2) : rng.weighted([[1, 5], [2, 3], [3, 1]]);
      const arm = { type, u, v, rot: rng.int(6), len, start: 0, tape: '' };
      // more stations than one ring can hold -> usually put the first arm on a track
      if (i === 0 && an.allowed.track !== false && rng.chance(this.stationsNeeded() > 6 ? 0.7 : 0.25)) arm.track = straightTrack(rng, arm, rng.range(2, 4));
      if (i > 0 && arms.some((a) => a.track && a.track.hexes.some(([x, y]) => x === u && y === v))) continue;
      arms.push(arm);
    }
    const sol = layoutAround(this.p, an, rng, arms, { freeP: 0.08, extraBonder: 0.15 });
    if (!sol) return null;
    for (const a of sol.arms) a.tape = rng.chance(0.8) ? routeTape(rng, a, armStations(this.p, sol, a)) : macroTape(rng, a);
    return sol;
  }
  fitness(ev) {
    if (ev.ok) return 1e6 - ev.score.sum;
    if (ev.compileError) return -1;
    let react = 0, nt = 0;
    if (ev.events) for (const [t, n] of Object.entries(this.needEv)) { nt++; react += Math.min(1, (ev.events[t] || 0) / (n * 2)); }
    react = nt ? react / nt : 0;
    return 5000 * ev.outFrac + 300 * ev.bestOut + 200 * ev.bestAsm + 260 * react + (ev.err && !/early|finish/.test(ev.err) ? 0 : 25) + Math.min(ev.cycles, 40) * 0.25;
  }
  mutate(sol) {
    const rng = this.rng;
    if (rng.chance(0.04) && this.an.allowed.track !== false) { // add / remove a straight track under arm 0
      const arm = sol.arms[0];
      if (arm.track) { delete arm.track; arm.tape = arm.tape.replace(/[gt]/g, '') || 'a'; return; }
      const tr = straightTrack(rng, arm, rng.range(2, 4));
      const occ = occupiedBy(this.p, sol);
      occ.delete(hexKey(arm.u, arm.v));
      if (tr.hexes.every(([u, v]) => !occ.has(hexKey(u, v)))) { arm.track = tr; arm.tape = routeTape(rng, arm, armStations(this.p, sol, arm)); }
      return;
    }
    if (rng.chance(0.18)) {
      const arm = rng.pick(sol.arms), st = armStations(this.p, sol, arm);
      if (rng.chance(0.5) || !arm.tape) arm.tape = routeTape(rng, arm, st);
      else { // splice one more transfer into the existing route
        const extra = routeTape(rng, Object.assign({}, arm, { rot: arm.rot }), st, 1).replace(/X$/, '');
        const t = arm.tape.replace(/X$/, ''), i = rng.int(t.length + 1);
        arm.tape = (t.slice(0, i) + extra + t.slice(i)).slice(0, 48) + 'X';
      }
      return;
    }
    super.mutate(sol);
  }
  init(seeds) {
    super.init(seeds);
    const all = this.rng.shuffle(this.pop.slice());
    const size = Math.ceil(all.length / this.K);
    this.islands = [];
    for (let i = 0; i < this.K; i++) this.islands.push({ pop: all.slice(i * size, (i + 1) * size), stagnant: 0, bestFit: -Infinity });
    this.islands = this.islands.filter((x) => x.pop.length);
    this.pop = this.islands[0].pop;
  }
  work(end) {
    if (!this.inited) { this.init(this.opts.seeds); return; }
    const rng = this.rng;
    const isl = this.islands[this.cur]; this.cur = (this.cur + 1) % this.islands.length;
    this.pop = isl.pop;
    const heat = Math.min(5, Math.floor(isl.stagnant / 30));
    for (let it = 0; it < 8; it++) {
      const a = this.tournament(3);
      const child = rng.chance(0.3) ? this.crossover(a, this.tournament(3)) : clone(a.sol);
      const n = 1 + (rng.chance(0.4) ? rng.int(3) : 0) + (heat ? rng.int(heat + 1) : 0);
      for (let i = 0; i < n; i++) this.mutate(child);
      const ind = this.evalSol(child);
      let wi = -1; for (let k = 0; k < 4; k++) { const j = rng.int(this.pop.length); if (wi < 0 || this.pop[j].fit < this.pop[wi].fit) wi = j; }
      if (ind.fit >= this.pop[wi].fit) this.pop[wi] = ind;
    }
    let bf = -Infinity; for (const p of isl.pop) if (p.fit > bf) bf = p.fit;
    if (bf > isl.bestFit + 1e-9) { isl.bestFit = bf; isl.stagnant = 0; } else isl.stagnant++;
    if (isl.stagnant > 250) { // restart this island: keep its 2 best, refill with fresh routes and mutants of the global champion
      isl.pop.sort((x, y) => y.fit - x.fit);
      const keep = isl.pop.slice(0, 2), fresh = [];
      while (fresh.length < isl.pop.length - 2) {
        let s2 = null;
        if (this.best && rng.chance(0.4)) { s2 = clone(this.best.sol); for (let i = 0; i < 2 + rng.int(4); i++) this.mutate(s2); } else s2 = this.randomSolution();
        if (s2) fresh.push(this.evalSol(s2));
      }
      isl.pop.splice(0, isl.pop.length, ...keep, ...fresh);
      isl.stagnant = 0; isl.bestFit = -Infinity; this.stats.restarts++;
    }
    if (++this.steps % 24 === 0 && this.islands.length > 1) { // ring migration of each island's best
      for (let i = 0; i < this.islands.length; i++) {
        const src = this.islands[i].pop, dst = this.islands[(i + 1) % this.islands.length].pop;
        let b = src[0]; for (const p of src) if (p.fit > b.fit) b = p;
        let w = 0; for (let j = 1; j < dst.length; j++) if (dst[j].fit < dst[w].fit) w = j;
        dst[w] = { sol: clone(b.sol), fit: b.fit, ok: b.ok, sum: b.sum };
      }
      this.stats.migrations++;
    }
    // memetic polish of the champion
    if (this.best && this.stats.evals - this.lastPolish > 1500) {
      const key = JSON.stringify(this.best.sol);
      if (this.polisher.done && key !== this.polishedKey) { this.polishedKey = key; this.polisher.reset(this.best); }
      if (!this.polisher.done) {
        const r = this.polisher.run(now() + 15);
        if (r) { if (this.record(r.sol, r.score, 'memetic polish')) this.stats.polishGains++; }
        this.stats.evals += 0;
      } else this.lastPolish = this.stats.evals;
    }
    this.stats.generations = Math.floor(this.stats.evals / this.N);
    let gb = -Infinity, solved = 0; for (const I of this.islands) for (const p of I.pop) { if (p.fit > gb) gb = p.fit; if (p.ok) solved++; }
    this.stats.bestFitness = Math.round(gb); this.stats.solvedInPop = solved;
  }
  inject(entry) { this.pop = this.islands.length ? this.rng.pick(this.islands).pop : this.pop; super.inject(entry); }
}

// Planner v3 = v2 + the hub arm may sit on a straight track (2-4 hexes), so one arm reaches up to
// three rings of stations; A* gains the track moves. Deeper search for the longer programs.
class PlannerSolverV3 extends PlannerSolver {
  constructor(puzzle, seed) {
    super(puzzle, seed);
    this.tracks = true; this.maxDepth = 64;
    // stations the recipe needs (inputs, glyph cells, outputs); a single ring around one arm holds 6
    let n = (this.an.reagentsUsed || []).length + puzzle.products.length;
    for (const g of Object.keys(this.an.needs || {})) if (this.an.needs[g]) n += Math.min(2, GLYPHS[g].cells.length);
    this.stationsNeeded = n;
    this.trackP = n > 6 ? 0.6 : 0.12;
    // prior for the learned layout policy: tracks only when one ring is too small
    if (n <= 6) this.lpol.set('T:0', 2.0); else { this.lpol.set('T:2', 0.6); this.lpol.set('T:3', 0.6); }
    this.stats.stations = n;
  }
}
// Planner v1 = the original uniform-random layout sampler (kept for version comparison)
class PlannerSolverV1 extends PlannerSolver {
  constructor(puzzle, seed) { super(puzzle, seed); this.learned = false; }
}

// ---------------------------------------------------------------- Approach 4: Monte Carlo (Nested Rollout Policy Adaptation)
// Rosin 2011. A playout builds a whole machine decision by decision (arm, each part's placement, then one
// instruction per cycle, colliding moves rejected) from a softmax policy. Level L runs N level-(L-1) searches
// and after each one shifts its policy toward the best sequence seen so far.
function popcount(x) { let c = 0; while (x) { c += x & 1; x >>>= 1; } return c; }
class NRPASolver extends BaseSolver {
  constructor(puzzle, seed) {
    super(puzzle, seed);
    this.level = 3; this.N = 24; this.alpha = 1; this.maxDepth = 36; this.gen = null;
    Object.assign(this.stats, { playouts: 0, solvedPlayouts: 0, runs: 0, level: this.level, warmStarts: 0, phase: 'searching' });
  }
  playout(pol) {
    const rng = this.rng, seq = [];
    this.stats.playouts++;
    const sol = sampleHubLayout(this.p, this.an, rng, pol, seq);
    if (!sol) return { score: -1e9, seq };
    const ctx = cycleCtx(this.p, sol);
    if (!ctx) return { score: -1e9, seq };
    let st = ctx.s0, path = '', minH = ctx.heur(st, 0), seenMask = 0;
    for (let t = 0; t < this.maxDepth; t++) {
      const g = st.arms[0].grabbing ? 1 : 0;
      let cands = ctx.acts(st).map((a) => ({ a, code: `S:${t}:${g}:${a}` }));
      let next = null;
      while (cands.length) {
        const c = choose(cands, pol, rng, null);
        const n = ctx.apply(st, c.a);
        if (!n.err) { seq.push({ code: c.code, legal: cands.map((x) => x.code) }); next = n; path += c.a; break; }
        cands = cands.filter((x) => x !== c); // illegal (collision): reject and resample
      }
      if (!next) break;
      st = next;
      const mask = ctx.maskOf(st);
      if (mask === ctx.full && boardKey(st) === ctx.key0) {
        sol.arms[0].tape = path;
        const ev = evaluate(this.p, sol); this.stats.evals++;
        if (ev.ok) { this.stats.solvedPlayouts++; this.record(sol, ev.score, 'nrpa playout'); return { score: -ev.score.sum, seq }; }
        break;
      }
      seenMask |= mask;
      const h = ctx.heur(st, mask); if (h < minH) minH = h;
    }
    // unsolved: rank by products made and by how close the board came to the goal
    return { score: -5000 + 400 * popcount(seenMask) - 40 * minH, seq };
  }
  // Turn a known solution into the decision sequence a playout would have made (for policy warm starts).
  seqFor(sol) {
    if (!sol || sol.arms.length !== 1 || /[^adqewsfr]/.test(sol.arms[0].tape)) return null;
    const seq = [];
    const lay = sampleHubLayout(this.p, this.an, this.rng, null, seq, sol);
    if (!lay) return null;
    const ctx = cycleCtx(this.p, lay);
    if (!ctx) return null;
    let st = ctx.s0;
    const tape = sol.arms[0].tape;
    for (let t = 0; t < tape.length; t++) {
      const g = st.arms[0].grabbing ? 1 : 0, legal = ctx.acts(st);
      if (legal.indexOf(tape[t]) < 0) return null;
      seq.push({ code: `S:${t}:${g}:${tape[t]}`, legal: legal.map((a) => `S:${t}:${g}:${a}`) });
      st = ctx.apply(st, tape[t]);
      if (st.err) return null;
    }
    return seq;
  }
  *nrpa(level, pol, seed) {
    if (level === 0) { const r = this.playout(pol); yield; return r; }
    let best = seed || { score: -Infinity, seq: [] };
    for (let i = 0; i < this.N; i++) {
      const r = yield* this.nrpa(level - 1, pol);
      if (r.score >= best.score) best = r;
      pol = adapt(pol, best.seq, this.alpha);
    }
    return best;
  }
  work(end) {
    if (!this.gen) {
      // After a fruitless first run, borrow a seed from an embedded A* planner (up to ~6 s of planning).
      if (!this.best && this.stats.runs >= 1 && !this.plannerGaveUp) {
        this.planner = this.planner || new PlannerSolver(this.p, this.rng.int(1e9));
        this.stats.phase = 'seeding';
        this.planner.iterate(Math.max(5, end - now()));
        if (!this.planner.best && this.planner.elapsed < 6000) return;
        if (!this.planner.best) this.plannerGaveUp = true;
        else { this.record(this.planner.best.sol, this.planner.best.score, 'planner warm start'); this.stats.warmStarts++; }
      }
      let pol = new Map(), seed = null;
      const seq = this.best ? this.seqFor(this.best.sol) : null;
      if (seq) { pol = adapt(adapt(pol, seq, 1), seq, 1); seed = { score: -this.best.score.sum, seq }; }
      this.stats.phase = seed ? 'searching around best' : 'searching';
      this.gen = this.nrpa(this.level, pol, seed); this.stats.runs++;
    }
    while (now() < end) { if (this.gen.next().done) { this.gen = null; return; } }
  }
}

const SOLVERS = {
  'planner@1': PlannerSolverV1, 'planner@2': PlannerSolver, 'planner@3': PlannerSolverV3,
  'evolution@1': EvoSolver, 'evolution@2': EvoSolverV2,
  'hybrid@1': HybridSolver, 'nrpa@1': NRPASolver,
  // unversioned aliases (tests / older pages) point at the newest version
  planner: PlannerSolverV3, evolution: EvoSolverV2, hybrid: HybridSolver, nrpa: NRPASolver,
};

// ---------------------------------------------------------------- driver (runs inside a worker or on the main thread)
function hashStr(s) { let h = 2166136261; for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 16777619); } return h >>> 0; }
function createDriver(post, opts) {
  opts = opts || {};
  // One driver per worker. A pool of workers can run the same solver: `wid`/`nw` give this worker's slot.
  // Focus mode: every worker searches the focused puzzle with its own seed (independent parallel restarts).
  // Sweep mode: the puzzle list is split between the workers.
  const S = { approach: null, puzzles: {}, solvers: {}, mode: 'focus', focus: null, order: [], rr: 0, sliceStart: 0, running: false, seed: 1, lastStats: 0, wid: 0, nw: 1, sweepMs: 2500, seeds: {} };
  const slice = opts.slice || 60;
  const solverFor = (pid) => {
    if (!S.solvers[pid]) {
      const Cls = SOLVERS[S.approach];
      if (!Cls) throw new Error('unknown solver ' + S.approach);
      S.solvers[pid] = new Cls(S.puzzles[pid], (S.seed ^ hashStr(pid + S.approach) ^ Math.imul(S.wid + 1, 0x9E3779B1)) >>> 0);
      if (S.seeds[pid]) { try { S.solvers[pid].adopt(S.seeds[pid]); } catch (e) { /* stale save: ignore */ } }
    }
    return S.solvers[pid];
  };
  const mine = () => S.order.filter((_, i) => i % S.nw === S.wid);
  const base = (pid, s) => ({ approach: S.approach, wid: S.wid, uid: S.uid, pid });
  function tick() {
    if (!S.running) return;
    let pid = S.focus;
    if (S.mode === 'sweep') {
      const ord = mine();
      const t = now();
      if (t - S.sliceStart > S.sweepMs) { S.rr++; S.sliceStart = t; }
      pid = ord.length ? ord[S.rr % ord.length] : null;
    }
    if (pid && S.puzzles[pid]) {
      const s = solverFor(pid);
      const before = s.best ? s.best.score.sum : Infinity;
      try { s.iterate(slice); } catch (e) { post({ type: 'error', ...base(pid), message: String(e && e.stack || e) }); S.running = false; return; }
      if (s.best && s.best.score.sum < before) post({ type: 'best', ...base(pid), best: s.best, history: s.history });
      const t = now();
      if (t - S.lastStats > 400) {
        S.lastStats = t;
        post({ type: 'stats', ...base(pid), elapsed: s.elapsed, stats: s.progress(), supported: s.an.supported, reason: s.an.reason, active: pid });
      }
    }
    opts.schedule ? opts.schedule(tick) : setTimeout(tick, pid ? 0 : 200);
  }
  return {
    onMessage(m) {
      if (m.type === 'init') { S.approach = m.approach; S.seed = m.seed >>> 0; S.wid = m.wid || 0; S.nw = m.nw || 1; S.uid = m.uid; }
      else if (m.type === 'pool') { S.nw = m.nw; if (m.wid != null) S.wid = m.wid; }
      else if (m.type === 'puzzles') {
        if (m.reset) S.solvers = {};
        for (const p of m.puzzles) S.puzzles[p.id] = p;
        S.order = m.puzzles.map((p) => p.id);
      }
      else if (m.type === 'focus') { S.focus = m.pid; }
      else if (m.type === 'seed') { S.seeds[m.pid] = m.saved; if (S.solvers[m.pid]) { try { S.solvers[m.pid].adopt(m.saved); } catch (e) { /* ignore */ } } }
      else if (m.type === 'mode') { S.mode = m.mode; S.sliceStart = now(); if (m.sweepMs) S.sweepMs = m.sweepMs; }
      else if (m.type === 'sweepMs') { S.sweepMs = m.ms; }
      else if (m.type === 'run') { const was = S.running; S.running = !!m.on; if (S.running && !was) tick(); }
      else if (m.type === 'reset') { if (m.pid) delete S.solvers[m.pid]; else S.solvers = {}; }
    },
  };
}

root.OMSolvers = { PlannerSolver, PlannerSolverV1, EvoSolver, EvoSolverV2, HybridSolver, NRPASolver, sampleHubLayout, cycleCtx, SOLVERS, planCycle, hubLayout, createDriver, reachList };
if (typeof module !== 'undefined' && module.exports) module.exports = root.OMSolvers;
})(typeof globalThis !== 'undefined' ? globalThis : this);
