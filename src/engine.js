/* Opus Lab engine: hex geometry, simulator (modelled on omsim's rules), puzzles, file I/O.
   Runs in the browser main thread, in Web Workers, and in Node (for tests). */
(function (root) {
'use strict';

// ---------------------------------------------------------------- RNG
function mulberry32(a) {
  return function () {
    a |= 0; a = (a + 0x6D2B79F5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
class RNG {
  constructor(seed) { this.f = mulberry32((seed >>> 0) || 1); }
  next() { return this.f(); }
  int(n) { return Math.floor(this.f() * n); }
  range(a, b) { return a + this.int(b - a + 1); }
  pick(a) { return a[this.int(a.length)]; }
  chance(p) { return this.f() < p; }
  weighted(items) {
    let s = 0; for (const it of items) s += it[1];
    let r = this.f() * s;
    for (const it of items) { if ((r -= it[1]) < 0) return it[0]; }
    return items[items.length - 1][0];
  }
  shuffle(a) { for (let i = a.length - 1; i > 0; i--) { const j = this.int(i + 1); const t = a[i]; a[i] = a[j]; a[j] = t; } return a; }
}

// ---------------------------------------------------------------- hex geometry
// Axial (u,v) exactly like the game: direction 0 = (1,0), directions increase counter-clockwise.
const DIRS = [[1, 0], [0, 1], [-1, 1], [-1, 0], [0, -1], [1, -1]];
const SQ3_2 = Math.sqrt(3) / 2;
const ATOM_R = 29 / 82, BASE_R = 20 / 82;
const COLL_AA = 2 * ATOM_R, COLL_AB = ATOM_R + BASE_R;

function mod6(k) { return ((k % 6) + 6) % 6; }
function rotHex(u, v, k) { k = mod6(k); for (let i = 0; i < k; i++) { const t = u; u = -v; v = t + v; } return [u, v]; }
function hexKey(u, v) { return (u + 2048) * 4096 + (v + 2048); }
function keyU(k) { return Math.floor(k / 4096) - 2048; }
function keyV(k) { return (k % 4096) - 2048; }
function toXY(u, v) { return [u + v / 2, v * SQ3_2]; }
function fromXY(x, y) {
  const v = y / SQ3_2, u = x - v / 2, w = -u - v;
  let ru = Math.round(u), rv = Math.round(v), rw = Math.round(w);
  const du = Math.abs(ru - u), dv = Math.abs(rv - v), dw = Math.abs(rw - w);
  if (du > dv && du > dw) ru = -rv - rw; else if (dv > dw) rv = -ru - rw;
  return [ru, rv];
}
function hexDist(du, dv) { return (Math.abs(du) + Math.abs(dv) + Math.abs(du + dv)) / 2; }
function dirOf(du, dv) { for (let d = 0; d < 6; d++) if (DIRS[d][0] === du && DIRS[d][1] === dv) return d; return -1; }
function rotMask(b, k) { k = mod6(k); if (!k) return b; return ((b << k) | (b >> (6 - k))) & 63; }

// ---------------------------------------------------------------- elements & parts
const EL = { SALT: 1, AIR: 2, EARTH: 3, FIRE: 4, WATER: 5, QS: 6, GOLD: 7, SILVER: 8, COPPER: 9, IRON: 10, TIN: 11, LEAD: 12, VITAE: 13, MORS: 14, REPEAT: 15, QUINT: 16 };
const EL_INFO = {
  1: { sym: 'Sa', name: 'salt' }, 2: { sym: 'Ai', name: 'air' }, 3: { sym: 'Ea', name: 'earth' }, 4: { sym: 'Fi', name: 'fire' },
  5: { sym: 'Wa', name: 'water' }, 6: { sym: 'Qs', name: 'quicksilver' }, 7: { sym: 'Au', name: 'gold' }, 8: { sym: 'Ag', name: 'silver' },
  9: { sym: 'Cu', name: 'copper' }, 10: { sym: 'Fe', name: 'iron' }, 11: { sym: 'Sn', name: 'tin' }, 12: { sym: 'Pb', name: 'lead' },
  13: { sym: 'Vi', name: 'vitae' }, 14: { sym: 'Mo', name: 'mors' }, 15: { sym: '··', name: 'repeat' }, 16: { sym: 'Qn', name: 'quintessence' },
};
const isCardinal = (e) => e >= 2 && e <= 5;
const isMetal = (e) => e >= 7 && e <= 12;
const metalLevel = (e) => 12 - e; // lead 0 .. gold 5

const GLYPHS = {
  bonder:   { label: 'Bonder', file: 'bonder', cost: 10, cells: [[0, 0], [1, 0]], bit: 8 },
  unbonder: { label: 'Unbonder', file: 'unbonder', cost: 10, cells: [[0, 0], [1, 0]], bit: 9 },
  triplex:  { label: 'Triplex bonder', file: 'bonder-prisma', cost: 20, cells: [[0, 0], [0, 1], [1, 0]], bit: 11 },
  multi:    { label: 'Multi-bonder', file: 'bonder-speed', cost: 30, cells: [[0, 0], [1, 0], [0, -1], [-1, 1]], bit: 10 },
  calc:     { label: 'Calcification', file: 'glyph-calcification', cost: 10, cells: [[0, 0]], bit: 12 },
  dup:      { label: 'Duplication', file: 'glyph-duplication', cost: 20, cells: [[0, 0], [1, 0]], bit: 13 },
  proj:     { label: 'Projection', file: 'glyph-projection', cost: 20, cells: [[0, 0], [1, 0]], bit: 14 },
  purif:    { label: 'Purification', file: 'glyph-purification', cost: 20, cells: [[0, 0], [1, 0], [0, 1]], bit: 15 },
  anim:     { label: 'Animismus', file: 'glyph-life-and-death', cost: 20, cells: [[0, 0], [1, 0], [0, 1], [1, -1]], bit: 16 },
  disp:     { label: 'Dispersion', file: 'glyph-dispersion', cost: 20, cells: [[0, 0], [1, 0], [1, -1], [0, -1], [-1, 0]], bit: 18 },
  unif:     { label: 'Unification', file: 'glyph-unification', cost: 20, cells: [[0, 0], [0, 1], [-1, 1], [0, -1], [1, -1]], bit: 18 },
  disposal: { label: 'Disposal', file: 'glyph-disposal', cost: 0, cells: [[0, 0], [1, 0], [0, 1], [-1, 1], [-1, 0], [0, -1], [1, -1]], bit: 17 },
  reject:   { label: 'Rejection', file: 'glyph-rejection', cost: 20, cells: [[0, 0], [1, 0]], bit: 19 },
  divide:   { label: 'Division', file: 'glyph-division', cost: 20, cells: [[0, 0], [1, 0], [-1, 0]], bit: 20 },
  // source metal, quicksilver, output, then two cells that only take up room
  prolif:   { label: 'Proliferation', file: 'glyph-proliferation', cost: 40, cells: [[-1, 1], [1, 1], [1, -1], [1, 0], [0, 1], [0, 0]], bit: 21 },
};
// order in which solvers place the glyphs a recipe needs
const GLYPH_ORDER = ['unbonder', 'prolif', 'divide', 'reject', 'disp', 'unif', 'anim', 'dup', 'calc', 'purif', 'proj', 'bonder', 'triplex', 'disposal'];
const ARMS = {
  arm1:   { label: 'Arm', cost: 20, grips: [0], bit: 0 },
  arm2:   { label: 'Bi-arm', cost: 30, grips: [0, 3], bit: 1 },
  arm3:   { label: 'Tri-arm', cost: 30, grips: [0, 2, 4], bit: 1 },
  arm6:   { label: 'Hexa-arm', cost: 30, grips: [0, 1, 2, 3, 4, 5], bit: 1 },
  piston: { label: 'Piston', cost: 40, grips: [0], piston: true, bit: 2 },
  baron:  { label: "Van Berlo's Wheel", cost: 30, grips: [0, 1, 2, 3, 4, 5], wheel: true, bit: 28 },
  ravari: { label: "Ravari's Wheel", cost: 30, grips: [0, 1, 2, 3, 4, 5], wheel: true, bit: 29 },
};
const TRACK_COST = 5;
// Internal instruction chars follow omsim's keyboard letters:
// a/d rotate ccw/cw, q/e pivot ccw/cw, w/s extend/retract, g/t track +/-, f grab, r drop, O noop, X reset.
const INSTR = {
  a: 'rotate ↺', d: 'rotate ↻', q: 'pivot ↺', e: 'pivot ↻', w: 'extend', s: 'retract',
  g: 'track +', t: 'track −', f: 'grab', r: 'drop', O: 'wait', X: 'reset',
};
const MOTION = 'adqewsgt';

// ---------------------------------------------------------------- molecules
// molecule: { atoms:[{el,u,v}], bonds:[[i,j]] or [[i,j,'t']] } (bonds between adjacent atoms; 't' = triplex, a fourth
// value lists its colours when it is partial)
// Placed atoms carry b (6-bit normal-bond mask) and t (18-bit triplex mask: 3 colour bits R,Y,K per direction).
const TRI_FULL = 7;
function rotTri(t, k) { k = mod6(k); if (!k || !t) return t; const s = 3 * k; return ((t << s) | (t >>> (18 - s))) & 0x3FFFF; }
const triDir = (t, d) => (t >>> (3 * d)) & 7;
function molMasks(mol) {
  const masks = mol.atoms.map(() => 0), tri = mol.atoms.map(() => 0);
  for (const [i, j, kind, colors] of mol.bonds) {
    const a = mol.atoms[i], b = mol.atoms[j];
    const d = dirOf(b.u - a.u, b.v - a.v);
    if (d < 0) continue;
    if (kind === 't') { const c = colors === undefined ? TRI_FULL : colors; tri[i] |= c << (3 * d); tri[j] |= c << (3 * ((d + 3) % 6)); }
    else { masks[i] |= 1 << d; masks[j] |= 1 << ((d + 3) % 6); }
  }
  // a polymer's bonds that end on an empty hex, where the next monomer goes: [atom, direction, normal, triplex colours]
  for (const [i, d, normal, colors] of mol.open || []) {
    if (normal) masks[i] |= 1 << d;
    tri[i] |= colors << (3 * d);
  }
  return { masks, tri };
}
function placeMolecule(mol, u0, v0, rot) {
  const { masks, tri } = molMasks(mol);
  return mol.atoms.map((a, i) => {
    const [ru, rv] = rotHex(a.u, a.v, rot);
    return { u: u0 + ru, v: v0 + rv, el: a.el, b: rotMask(masks[i], rot), t: rotTri(tri[i], rot) };
  });
}
// A polymer output is not consumed: the chain stays, and each new monomer that checks out counts (after omsim).
const NO_LIMIT = [-Infinity, Infinity];
function gcd(a, b) { return b === 0 ? a : gcd(b, a % b); }
function makePolymer(cells, u, v) {
  const holder = cells.find((c) => c.el === EL.REPEAT);
  if (!holder) return null;
  const first = cells.filter((c) => c.el !== EL.REPEAT);
  const off = [holder.u - u, holder.v - v], g = Math.abs(gcd(off[0], off[1]));
  if (g === 0 || !first.length) return null;
  const du = [off[0] / g, off[1] / g], dv = [-du[1], du[0] + du[1]];
  const c0 = first.find((c) => c.u === u && c.v === v) || first[0];
  const p = { center: [c0.u, c0.v], origin: [u, v], du, dv, width: 0, atoms: [], n: first.length, minV: 0, rows: [], ends: [] };
  p.width = polyLocal(p, holder.u, holder.v)[0];
  for (let r = 0; r < 6; r++) for (const c of first) p.atoms.push({ ...c, u: c.u + r * off[0], v: c.v + r * off[1] });
  // bonds between monomers are only written on one side
  for (let i = 0; i < p.atoms.length; i++) for (let j = i + 1; j < p.atoms.length; j++) {
    const a = p.atoms[i], b = p.atoms[j], d = dirOf(b.u - a.u, b.v - a.v);
    if (d < 0) continue;
    const e = (d + 3) % 6;
    b.b |= ((a.b >> d) & 1) << e;
    b.t |= triDir(a.t, d) << (3 * e);
  }
  // where the sixth monomer's bonds to the next one point, or one past the chain
  for (const c of first) for (let d = 0; d < 6; d++) {
    if (!(c.b & (1 << d)) && !triDir(c.t, d)) continue;
    const at = [c.u + DIRS[d][0] - off[0], c.v + DIRS[d][1] - off[1]];
    if (first.some((q) => q.u === at[0] && q.v === at[1])) p.ends.push([at[0] + 6 * off[0], at[1] + 6 * off[1]]);
  }
  if (!p.ends.length) p.ends.push([holder.u + 5 * off[0], holder.v + 5 * off[1]]);
  const vs = p.atoms.map((c) => polyLocal(p, c.u, c.v)[1]);
  p.minV = Math.min(...vs);
  p.rows = Array.from({ length: Math.max(...vs) - p.minV + 1 }, () => [Infinity, -Infinity]);
  first.forEach((c0, i) => {
    const a = polyLocal(p, c0.u, c0.v);
    for (const c of first.slice(i + 1)) {
      if (dirOf(c.u - c0.u, c.v - c0.v) < 0) continue;
      const b = polyLocal(p, c.u, c.v);
      const [x, y] = a[1] > b[1] ? [b, a] : [a, b];
      for (let w = x[1] + 1; w < y[1]; w++) {
        const r = p.rows[w - p.minV], k = x[0] + Math.trunc((y[0] - x[0]) * (w - x[1]) / (y[1] - x[1]));
        r[0] = Math.min(r[0], k); r[1] = Math.max(r[1], k);
      }
    }
    const r = p.rows[a[1] - p.minV];
    r[0] = Math.min(r[0], a[0]); r[1] = Math.max(r[1], a[0]);
  });
  // a row with no atom is infinitely wide
  p.rows = p.rows.map((r) => (r[0] === Infinity ? NO_LIMIT : r));
  return p;
}
// Coordinates along and across the chain.
function polyLocal(p, u, v) {
  const x = u - p.origin[0], y = v - p.origin[1];
  return [p.dv[1] * x - p.dv[0] * y, -p.du[1] * x + p.du[0] * y];
}
function polyIgnored(p, u, v, count) {
  const [x, y] = polyLocal(p, u, v);
  if (y < p.minV || y >= p.minV + p.rows.length) return false;
  const r = p.rows[y - p.minV];
  return x < r[0] || (r[1] !== Infinity && x > r[1] + p.width * (count - 1));
}
function polyMatches(p, comp, count) {
  let spare = comp.length - count * p.n;
  if (spare < 0) return false;
  for (const a of comp) {
    if (polyIgnored(p, a.u, a.v, count)) { if (--spare < 0) return false; continue; }
    const [au, av] = polyLocal(p, a.u, a.v);
    let t = null;
    for (let j = 0; j < p.n && !t; j++) {
      const m = p.atoms[j + p.n], [mu, mv] = polyLocal(p, m.u, m.v);
      if (av !== mv || (au - mu) % p.width !== 0) continue;
      const k = 1 + Math.trunc((au - mu) / p.width);
      if (k >= 0 && k < count) t = m;
    }
    if (!t || a.el !== t.el) return false;
    let wrongB = a.b ^ t.b, wrongT = a.t ^ t.t;
    for (let d = 0; d < 6; d++) {
      if (polyIgnored(p, a.u + DIRS[d][0], a.v + DIRS[d][1], count)) { wrongB &= ~(1 << d); wrongT &= ~(7 << (3 * d)); }
    }
    if (wrongB || wrongT) return false;
  }
  return true;
}
function normalizeMol(mol) {
  // translate so that atom 0 sits at the origin (keeps rotation)
  const o = mol.atoms[0];
  return { atoms: mol.atoms.map((a) => ({ el: a.el, u: a.u - o.u, v: a.v - o.v })), bonds: mol.bonds.map((b) => b.slice()) };
}
function molSignature(cells) {
  // canonical string of a placed molecule up to translation
  let mu = Infinity, mv = Infinity;
  for (const c of cells) { if (c.u < mu || (c.u === mu && c.v < mv)) { mu = c.u; mv = c.v; } }
  return cells.map((c) => `${c.u - mu},${c.v - mv},${c.el},${c.b},${c.t}`).sort().join(';');
}
function molIsomorphic(a, b) {
  if (a.atoms.length !== b.atoms.length || a.bonds.length !== b.bonds.length) return false;
  const sa = molSignature(placeMolecule(a, 0, 0, 0));
  for (let r = 0; r < 6; r++) if (molSignature(placeMolecule(b, 0, 0, r)) === sa) return true;
  return false;
}
// can molecule a be laid onto b (same elements, every bond of a also present in b)?
function molEmbeds(a, b) {
  const pb = placeMolecule(b, 0, 0, 0);
  const map = new Map(); for (const c of pb) map.set(hexKey(c.u, c.v), c);
  for (let r = 0; r < 6; r++) {
    const pa = placeMolecule(a, 0, 0, r);
    for (const anchor of pb) {
      const ou = anchor.u - pa[0].u, ov = anchor.v - pa[0].v;
      if (pa.every((c) => { const t = map.get(hexKey(c.u + ou, c.v + ov)); return t && t.el === c.el && (c.b & t.b) === c.b && (c.t & t.t) === c.t; })) return true;
    }
  }
  return false;
}
function molFormula(mol) {
  const c = {};
  for (const a of mol.atoms) c[a.el] = (c[a.el] || 0) + 1;
  return Object.keys(c).sort((x, y) => x - y).map((e) => EL_INFO[e].sym + (c[e] > 1 ? c[e] : '')).join(' ');
}

// ---------------------------------------------------------------- recipe / analysis
function elementCounts(mols, mult) {
  const c = new Array(17).fill(0);
  mols.forEach((m, i) => { const k = mult ? mult[i] : 1; for (const a of m.atoms) c[a.el] += k; });
  return c;
}
// Metals: per level (lead 0 .. gold 5) atoms can be raised by projection (+1, costs a quicksilver) or
// purification (two of a level -> one of the next). Returns the cheapest plan or null.
function metalPlan(avail, need, qsBudget, allow) {
  const memo = new Map();
  const rec = (L, carry, qs) => {
    const key = L * 10000 + carry * 100 + qs;
    if (memo.has(key)) return memo.get(key);
    let res = null;
    const have = avail[L] + carry;
    if (have >= need[L]) {
      const s = have - need[L];
      if (L === 5) res = { cost: 3 * s, proj: 0, purif: 0, waste: s };
      else {
        for (let p = 0; p <= (allow.proj ? Math.min(s, qs) : 0); p++) {
          for (let q = 0; q <= (allow.purif ? Math.floor((s - p) / 2) : 0); q++) {
            const w = s - p - 2 * q;
            const r = rec(L + 1, p + q, qs - p);
            if (!r) continue;
            const c = r.cost + p + q + 3 * w;
            if (!res || c < res.cost) res = { cost: c, proj: r.proj + p, purif: r.purif + q, waste: r.waste + w };
          }
        }
      }
    }
    memo.set(key, res);
    return res;
  };
  return rec(0, 0, Math.max(0, qsBudget));
}
// The two metals division makes from level `l` (omsim: walk down from one below and up from lead until they meet).
function divisionLevels(l) { let a = l - 1, b = 0; while (a > b) { a--; b++; } return [a, b]; }
// Breadth-first over metal counts for glyphs that also lower metals or copy them: the fewest reactions, tried in a
// fixed order so the Rust engine agrees. Waste counts spare metals and quicksilver.
function metalSearch(avail, need, qs, needQs, allow, ravari) {
  const seen = new Set([avail.join() + '|' + qs]);
  let layer = [{ c: avail.slice(), q: qs, n: [0, 0, 0, 0, 0] }];
  for (let depth = 0; depth <= 14; depth++) {
    const next = [];
    for (const s of layer) {
      if (s.c.every((x, l) => x >= need[l]) && s.q >= needQs) {
        const total = s.c.reduce((x, y, l) => x + y - need[l], 0) + s.q - needQs;
        if (total === 0 || allow.disposal) {
          const [proj, purif, rej, div, prol] = s.n;
          return { cost: 0, proj, purif, rej, div, prol, waste: total - (qs - needQs - proj) };
        }
      }
      const push = (c, q, k) => {
        const key = c.join() + '|' + q;
        if (seen.size < 2000 && !seen.has(key)) { seen.add(key); const n = s.n.slice(); n[k]++; next.push({ c, q, n }); }
      };
      for (let l = 0; l < 6; l++) {
        const with_ = (f) => { const c = s.c.slice(); f(c); return c; };
        if (allow.proj && l < 5 && s.c[l] > 0 && s.q > 0) push(with_((c) => { c[l]--; c[l + 1]++; }), s.q - 1, 0);
        if (allow.purif && l < 5 && s.c[l] > 1) push(with_((c) => { c[l] -= 2; c[l + 1]++; }), s.q, 1);
        if (allow.reject && l > 0 && s.c[l] > 0) push(with_((c) => { c[l]--; c[l - 1]++; }), s.q + 1, 2);
        if (allow.divide && l > 0 && s.c[l] > 0) { const [a, b] = divisionLevels(l); push(with_((c) => { c[l]--; c[a]++; c[b]++; }), s.q, 3); }
        if (allow.prolif && (s.c[l] > 0 || ravari) && s.q > 0) push(with_((c) => { c[l]++; }), s.q - 1, 4);
      }
    }
    layer = next;
    if (!layer.length) break;
  }
  return null;
}
// Can `avail` be turned into exactly `need` with the allowed glyphs (waste only with disposal)?
function balance(avail, need, allow, ravari, budget) {
  const Q = EL.QUINT, V = EL.VITAE, M = EL.MORS;
  let best = null;
  const maxD = allow.disp ? Math.min(6, avail[Q]) : 0;
  const cardAvail = Math.min(avail[2], avail[3], avail[4], avail[5]);
  const maxU = allow.unif ? Math.min(6, need[Q] + 1, cardAvail + (allow.dup ? 6 : 0) + (maxD ? 6 : 0)) : 0;
  const maxA = allow.anim ? Math.min(6, Math.max(need[V], need[M])) : 0;
  for (let d = 0; d <= maxD; d++) for (let u = 0; u <= maxU; u++) for (let an = 0; an <= maxA; an++) {
    const a = avail.slice();
    a[Q] += u - d;
    for (let e = 2; e <= 5; e++) a[e] += d - u;
    a[1] -= 2 * an; a[V] += an; a[M] += an;
    if (a[Q] < need[Q] || a[V] < need[V] || a[M] < need[M]) continue;
    let waste = (a[Q] - need[Q]) + (a[V] - need[V]) + (a[M] - need[M]);
    // cardinals and salt: missing cardinals come from duplication (salt -> cardinal), surplus cardinals
    // become salt by calcification or are wasted
    let dup = 0, calc = 0, salt = a[1];
    for (let e = 2; e <= 5; e++) {
      const diff = a[e] - need[e];
      if (diff < 0) { if (!allow.dup) { salt = -Infinity; break; } dup += -diff; salt += diff; }
      else if (diff > 0) { if (allow.calc) { calc += diff; salt += diff; } else waste += diff; }
    }
    if (salt < need[1]) continue;
    waste += salt - need[1];
    const qsBudget = a[6] - need[6];
    if (qsBudget < 0 && !allow.reject) continue;
    const av = [], nd = [];
    for (let L = 0; L <= 5; L++) { av.push(a[12 - L]); nd.push(need[12 - L]); }
    const extra = allow.reject || allow.divide || allow.prolif;
    let mp = qsBudget < 0 ? null : metalPlan(av, nd, qsBudget, allow);
    if (mp && extra && !allow.disposal && mp.waste + qsBudget - mp.proj !== 0) mp = null;
    if (!mp && extra && budget.searches > 0) { budget.searches--; mp = metalSearch(av, nd, a[6], need[6], allow, ravari); }
    if (!mp) continue;
    waste += mp.waste + (qsBudget - mp.proj);
    if (waste > 0 && !allow.disposal) continue;
    const r = { calc, proj: mp.proj, purif: mp.purif, dup, anim: an, disp: d, unif: u, waste, reject: mp.rej || 0, divide: mp.div || 0, prolif: mp.prol || 0 };
    // every extra glyph type costs a part (and layout room): prefer recipes with fewer kinds of reaction
    // weighted by the glyph's size: bigger glyphs need more stations around the arms
    const cells = { calc: 1, proj: 2, purif: 3, dup: 2, anim: 4, disp: 5, unif: 5, reject: 2, divide: 3, prolif: 3 };
    const used = { calc, proj: mp.proj, purif: mp.purif, dup, anim: an, disp: d, unif: u, reject: r.reject, divide: r.divide, prolif: r.prolif };
    let kinds = 0; for (const k of Object.keys(used)) if (used[k] > 0) kinds += 1 + cells[k];
    const score = calc + mp.proj + mp.purif + dup + an + d + u + r.reject + r.divide + r.prolif + 3 * waste + kinds;
    if (!best || score < best.score) best = { ...r, score };
  }
  return best;
}
function analyzePuzzle(p) {
  const res = { supported: true, reason: '', needs: {}, recipe: null, allowed: {} };
  const bits = p.partsAvailable;
  const allow = (bit) => bits == null || ((bits / Math.pow(2, bit)) % 2) >= 1;
  for (const g of Object.keys(GLYPHS)) res.allowed[g] = allow(GLYPHS[g].bit);
  for (const a of Object.keys(ARMS)) res.allowed[a] = allow(ARMS[a].bit);
  res.allowed.track = allow(3);
  if (p.production) { res.supported = false; res.reason = 'production puzzles are not simulated'; return res; }
  if (p.unsupportedFeature) { res.supported = false; res.reason = p.unsupportedFeature; return res; }
  const nr = p.reagents.length, np = p.products.length;
  // identical reagents are interchangeable: search counts per group, represented by its first reagent
  const groups = [];
  p.reagents.forEach((r, i) => { const g = groups.find((x) => molIsomorphic(p.reagents[x.rep], r)); if (g) g.members.push(i); else groups.push({ rep: i, members: [i], size: r.atoms.length, counts: elementCounts([r]) }); });
  let best = null;
  const t0 = Date.now();
  const mult = new Array(groups.length).fill(0);
  // product count vectors to try: equal counts first (k,k,..), then unequal ones (each output only has to reach 6)
  const pmList = [];
  for (let k = 1; k <= 3; k++) pmList.push(new Array(np).fill(k));
  if (np > 1 && np <= 3) {
    const extra = [];
    const recP = (i, cur) => { if (i === np) { if (new Set(cur).size > 1) extra.push(cur.slice()); return; } for (let c = 1; c <= 4; c++) { cur.push(c); recP(i + 1, cur); cur.pop(); } };
    recP(0, []);
    extra.sort((x, y) => x.reduce((a, b) => a + b) - y.reduce((a, b) => a + b));
    pmList.push(...extra);
  }
  for (const pmv of pmList) {
    if (best) break;
    const t0 = Date.now();
    // a fixed amount of work, not time: Rust must reach the same answer, and every product count gets a turn
    const budget = { searches: 200 };
    const k = pmv[0];
    const need = new Array(17).fill(0);
    p.products.forEach((prod, j) => { for (const at of prod.atoms) need[at.el] += pmv[j]; });
    const needAtoms = need.reduce((x, y) => x + y, 0);
    const cap = Math.max(80, needAtoms * 2 + 6);
    // grow the total number of reagent atoms; the first total with a balanced recipe is the cheapest
    for (let T = 1; T <= cap && !best && Date.now() - t0 < 1500; T++) {
      const rec = (gi, left) => {
        if (gi === groups.length) {
          if (left !== 0) return;
          const avail = new Array(17).fill(0);
          groups.forEach((g, j) => { if (mult[j]) for (let e = 0; e < 17; e++) avail[e] += g.counts[e] * mult[j]; });
          const bal = balance(avail, need, res.allowed, res.allowed.ravari, budget);
          if (bal) {
            const score = T + bal.score;
            if (!best || score < best.score) {
              const reagents = new Array(nr).fill(0); groups.forEach((g, j) => { reagents[g.rep] = mult[j]; });
              best = { ...bal, score, reagents, products: k, productCounts: pmv.slice() };
            }
          }
          return;
        }
        const g = groups[gi];
        for (let m = 0; m * g.size <= left; m++) { mult[gi] = m; rec(gi + 1, left - m * g.size); }
        mult[gi] = 0;
      };
      rec(0, T);
    }
  }
  if (!best) { res.supported = false; res.reason = 'no way to balance the elements with the glyphs this puzzle allows'; return res; }
  // keep the old field names used by the solvers
  best.calcs = best.calc;
  res.recipe = best;
  const needs = { bonder: 0, triplex: 0, unbonder: 0 };
  for (const g of ['calc', 'proj', 'purif', 'dup', 'anim', 'disp', 'unif', 'reject', 'divide', 'prolif']) needs[g] = best[g] > 0 ? 1 : 0;
  needs.disposal = best.waste > 0 ? 1 : 0;
  for (const prod of p.products) {
    if (p.reagents.some((r) => molIsomorphic(r, prod))) continue;
    if (prod.bonds.some((b) => b[2] !== 't')) needs.bonder = 1;
    if (prod.bonds.some((b) => b[2] === 't')) needs.triplex = 1;
  }
  p.reagents.forEach((r, i) => {
    if (best.reagents[i] && r.bonds.length && !p.products.some((q) => molEmbeds(r, q))) needs.unbonder = 1;
  });
  // the multi-bonder can stand in for the plain bonder
  if (needs.bonder && !res.allowed.bonder && res.allowed.multi) { needs.bonder = 0; needs.multi = 1; }
  for (const g of Object.keys(needs)) {
    if (needs[g] && !res.allowed[g]) { res.supported = false; res.reason = `needs ${GLYPHS[g].label} which the puzzle forbids`; }
  }
  res.needs = needs;
  res.reagentsUsed = best.reagents.map((m, i) => (m > 0 ? i : -1)).filter((i) => i >= 0);
  res.armTypes = Object.keys(ARMS).filter((a) => res.allowed[a] && !ARMS[a].wheel);
  if (!res.armTypes.length) { res.supported = false; res.reason = 'no arms allowed'; }
  return res;
}

// ---------------------------------------------------------------- compile a solution
// solution: { arms:[{type,u,v,rot,len,start,tape,track?:{hexes:[[u,v]...]}}],
//             glyphs:[{type,u,v,rot}], inputs:[{idx,u,v,rot}], outputs:[{idx,u,v,rot}] }
function expandTape(arm, def) {
  const raw = arm.tape || '';
  const out = [];
  let rot = 0, len = arm.len, grab = false, tp = 0;
  const trackN = arm.track ? arm.track.hexes.length : 0;
  for (const c of raw) {
    if (c === 'X') {
      if (grab) out.push('r');
      while (tp > 0) { out.push('t'); tp--; }
      while (tp < 0) { out.push('g'); tp++; }
      const r = mod6(rot);
      if (r <= 3) for (let i = 0; i < r; i++) out.push('d'); else for (let i = 0; i < 6 - r; i++) out.push('a');
      while (len > arm.len) { out.push('s'); len--; }
      while (len < arm.len) { out.push('w'); len++; }
      rot = 0; grab = false; continue;
    }
    out.push(c);
    if (c === 'f') grab = true; else if (c === 'r') grab = false;
    else if (c === 'a') rot++; else if (c === 'd') rot--;
    else if (c === 'w' && def.piston && len < 3) len++;
    else if (c === 's' && def.piston && len > 1) len--;
    else if (c === 'g' && trackN) tp++;
    else if (c === 't' && trackN) tp--;
  }
  let s = 0; while (s < out.length && out[s] === 'O') s++;
  let e = out.length; while (e > s && out[e - 1] === 'O') e--;
  return { tape: out.slice(s, e), lead: s };
}

// One cell per bonded part of a molecule that has several. Such parts are held together by invisible links.
function disjointRing(cells) {
  const seen = new Set(), ring = [];
  cells.forEach((c0, i) => {
    if (seen.has(i)) return;
    seen.add(i); ring.push(i);
    const stack = [i];
    while (stack.length) {
      const c = cells[stack.pop()];
      for (let d = 0; d < 6; d++) {
        if (!(c.b & (1 << d)) && !triDir(c.t, d)) continue;
        const j = cells.findIndex((x) => x.u === c.u + DIRS[d][0] && x.v === c.v + DIRS[d][1]);
        if (j >= 0 && !seen.has(j)) { seen.add(j); stack.push(j); }
      }
    }
  });
  return ring.length > 1 ? ring : [];
}
function compileSolution(puzzle, sol, opts) {
  opts = opts || {};
  const rt = { puzzle, err: null, arms: [], glyphs: [], inputs: [], outputs: [], footprint: [], target: 6 * (puzzle.outputScale || 1), period: 0 };
  const occ = new Map();
  const claim = (u, v, tag) => {
    const k = hexKey(u, v);
    if (occ.has(k)) { rt.err = `parts overlap at (${u},${v})`; return false; }
    occ.set(k, tag); rt.footprint.push(k); return true;
  };
  for (const inp of sol.inputs) {
    const mol = puzzle.reagents[inp.idx];
    if (!mol) { rt.err = 'bad reagent index'; return rt; }
    const cells = placeMolecule(mol, inp.u, inp.v, inp.rot);
    for (const c of cells) if (!claim(c.u, c.v, 'in')) return rt;
    rt.inputs.push({ cells, ring: disjointRing(cells) });
  }
  for (const o of sol.outputs) {
    const mol = puzzle.products[o.idx];
    if (!mol) { rt.err = 'bad product index'; return rt; }
    const cells = placeMolecule(mol, o.u, o.v, o.rot);
    const poly = makePolymer(cells, o.u, o.v);
    const map = new Map();
    for (const c of cells) { if (c.el === EL.REPEAT) continue; if (!claim(c.u, c.v, 'out')) return rt; map.set(hexKey(c.u, c.v), c); }
    // the rest of the chain is visible on the board but blocks nothing
    if (poly) for (const h of poly.atoms.slice(poly.n).map((c) => [c.u, c.v]).concat(poly.ends)) { const k = hexKey(h[0], h[1]); if (!rt.footprint.includes(k)) rt.footprint.push(k); }
    rt.outputs.push({ cells, map, idx: o.idx, poly });
  }
  if (puzzle.products.length && rt.outputs.length < puzzle.products.length && !opts.partial) {
    const seen = new Set(sol.outputs.map((o) => o.idx));
    if (seen.size < puzzle.products.length) { rt.err = 'every product needs an output'; return rt; }
  }
  for (const g of sol.glyphs) {
    const def = GLYPHS[g.type];
    if (!def) { rt.err = 'unknown glyph'; return rt; }
    const cells = def.cells.map(([cu, cv]) => { const [ru, rv] = rotHex(cu, cv, g.rot); return [g.u + ru, g.v + rv]; });
    for (const [u, v] of cells) if (!claim(u, v, 'glyph')) return rt;
    rt.glyphs.push({ type: g.type, cells, d: mod6(g.rot) });
  }
  const claimedTracks = new Set();
  sol.arms.forEach((a, i) => {
    if (rt.err) return;
    const def = ARMS[a.type];
    if (!def) { rt.err = 'unknown arm'; return; }
    let track = null, trackIdx = -1;
    if (a.track && a.track.hexes && a.track.hexes.length) {
      const hexes = a.track.hexes;
      const index = new Map();
      const sig = hexes.map((h) => h[0] + ',' + h[1]).join(';');
      const shared = claimedTracks.has(sig);
      claimedTracks.add(sig);
      for (let j = 0; j < hexes.length; j++) {
        const [u, v] = hexes[j];
        if (!shared && !claim(u, v, 'track')) return;
        index.set(hexKey(u, v), j);
        if (j > 0 && hexDist(u - hexes[j - 1][0], v - hexes[j - 1][1]) !== 1) { rt.err = 'track is not contiguous'; return; }
      }
      const loop = hexes.length > 2 && hexDist(hexes[0][0] - hexes[hexes.length - 1][0], hexes[0][1] - hexes[hexes.length - 1][1]) === 1;
      track = { hexes, index, loop };
      trackIdx = index.has(hexKey(a.u, a.v)) ? index.get(hexKey(a.u, a.v)) : -1;
      if (trackIdx < 0) { rt.err = 'arm is not on its track'; return; }
    }
    const k = hexKey(a.u, a.v);
    if (occ.has(k) && !(occ.get(k) === 'track' && trackIdx >= 0)) { rt.err = `arm base on another part at (${a.u},${a.v})`; return; }
    if (!occ.has(k)) { occ.set(k, 'arm'); rt.footprint.push(k); }
    const ex = expandTape(a, def);
    const halt = ex.tape.indexOf('B');
    const len = def.piston ? Math.max(1, Math.min(3, a.len | 0)) : Math.max(1, Math.min(3, a.len | 0));
    rt.arms.push({ type: a.type, def, grips: def.grips, piston: !!def.piston, u: a.u, v: a.v, rot: mod6(a.rot), len, start: (a.start | 0) + ex.lead, tape: halt < 0 ? ex.tape : ex.tape.slice(0, halt), halts: halt >= 0, track, trackIdx });
  });
  if (rt.err) return rt;
  for (const a of rt.arms) if (!a.halts && a.tape.length > rt.period) rt.period = a.tape.length;
  if (rt.arms.every((a) => !a.tape.length) && !opts.allowEmpty) rt.err = 'no instructions';
  // normalize so the earliest arm starts at cycle 0 (as the game does)
  if (rt.arms.length) {
    let m = Infinity; for (const a of rt.arms) if (a.tape.length && a.start < m) m = a.start;
    if (m !== Infinity) for (const a of rt.arms) a.start = Math.max(0, a.start - m);
  }
  return rt;
}

// ---------------------------------------------------------------- simulation state
function gripPos(arm, s, gi) {
  const d = DIRS[mod6(s.rot + arm.grips[gi])];
  return [s.u + d[0] * s.len, s.v + d[1] * s.len];
}
function initState(rt, opts) {
  opts = opts || {};
  const st = {
    cycle: 0, atoms: new Map(), nextId: 1, err: null, errAt: null, done: false,
    arms: rt.arms.map((a) => ({ u: a.u, v: a.v, rot: a.rot, len: a.len, trackIdx: a.trackIdx, grabbing: false, held: a.grips.map(() => null) })),
    outCount: rt.outputs.map(() => 0),
    area: opts.area ? new Set(rt.footprint) : null,
    rec: opts.record ? [] : null,
    curMoves: null,
    ev: opts.events ? {} : null,
    producing: [], // conversion-glyph outputs between the two half-cycles
  };
  mountWheels(rt, st);
  spawnInputs(rt, st);
  markArmArea(rt, st);
  return st;
}
function cloneState(st) {
  const atoms = new Map(), remap = new Map();
  for (const [k, a] of st.atoms) { const b = { id: a.id, u: a.u, v: a.v, el: a.el, b: a.b, t: a.t, g: a.g, wheel: a.wheel, link: a.link }; atoms.set(k, b); remap.set(a, b); }
  for (const a of atoms.values()) if (a.link) a.link = remap.get(a.link);
  return {
    cycle: st.cycle, atoms, nextId: st.nextId, err: null, errAt: null, done: st.done,
    arms: st.arms.map((s) => ({ u: s.u, v: s.v, rot: s.rot, len: s.len, trackIdx: s.trackIdx, grabbing: s.grabbing, held: s.held.map((h) => (h ? remap.get(h) : null)) })),
    outCount: st.outCount.slice(), area: null, rec: null, curMoves: null, ev: null,
    producing: st.producing.map((x) => ({ ...x })),
  };
}
function atomAt(st, u, v) { return st.atoms.get(hexKey(u, v)); }
function fail(st, msg, u, v) { if (!st.err) { st.err = msg; st.errAt = u == null ? null : [u, v]; } }
function mark(st, u, v) { if (st.area) st.area.add(hexKey(u, v)); }

// A wheel holds six atoms for good. Only duplication and proliferation can see them, as their source.
function mountWheels(rt, st) {
  rt.arms.forEach((arm, i) => {
    if (!arm.def.wheel) return;
    const s = st.arms[i];
    s.grabbing = true;
    const els = arm.type === 'baron' ? [EL.SALT, EL.WATER, EL.AIR, EL.SALT, EL.FIRE, EL.EARTH] : [EL.TIN, EL.LEAD, EL.GOLD, EL.SILVER, EL.COPPER, EL.IRON];
    els.forEach((el, gi) => {
      const [u, v] = gripPos(arm, s, gi);
      const a = { id: st.nextId++, u, v, el, b: 0, t: 0, g: 1, wheel: true };
      st.atoms.set(hexKey(u, v), a); mark(st, u, v);
      s.held[gi] = a;
    });
  });
}
function spawnInputs(rt, st) {
  for (const inp of rt.inputs) {
    let free = true;
    for (const c of inp.cells) if (st.atoms.has(hexKey(c.u, c.v))) { free = false; break; }
    if (!free) continue;
    for (const c of inp.cells) { st.atoms.set(hexKey(c.u, c.v), { id: st.nextId++, u: c.u, v: c.v, el: c.el, b: c.b, t: c.t, g: 0 }); mark(st, c.u, c.v); }
    inp.ring.forEach((i, k) => {
      const a = inp.cells[i], b = inp.cells[inp.ring[(k + 1) % inp.ring.length]];
      atomAt(st, a.u, a.v).link = atomAt(st, b.u, b.v);
    });
  }
}
function markArmArea(rt, st) {
  if (!st.area) return;
  rt.arms.forEach((a, i) => {
    const s = st.arms[i];
    mark(st, s.u, s.v);
    for (let gi = 0; gi < a.grips.length; gi++) {
      const d = DIRS[mod6(s.rot + a.grips[gi])];
      for (let l = 1; l <= s.len; l++) mark(st, s.u + d[0] * l, s.v + d[1] * l);
    }
  });
}
function component(st, start) {
  const out = [start], seen = new Set([start]);
  for (let i = 0; i < out.length; i++) {
    const a = out[i];
    if (a.link && !seen.has(a.link)) { seen.add(a.link); out.push(a.link); }
    if (!a.b && !a.t) continue;
    for (let d = 0; d < 6; d++) {
      if (!(a.b & (1 << d)) && !triDir(a.t, d)) continue;
      const n = st.atoms.get(hexKey(a.u + DIRS[d][0], a.v + DIRS[d][1]));
      if (n && !seen.has(n)) { seen.add(n); out.push(n); }
    }
  }
  return out;
}
function removeAtom(st, a) { st.atoms.delete(hexKey(a.u, a.v)); }

const evt = (st, k) => { if (st.ev) st.ev[k] = (st.ev[k] || 0) + 1; };
const free = (a) => a && !a.b && !a.t && !a.g && !a.link; // conversion glyphs only see unbonded, ungrabbed atoms
// add a bond between atoms at cells p and q (q = p + direction d); kind 'n' normal or a triplex colour bit
function addBond(st, a, b, d, colour) {
  const e = (d + 3) % 6;
  if (!colour) { if (triDir(a.t, d)) return; if (!(a.b & (1 << d))) evt(st, 'bonder'); a.b |= 1 << d; b.b |= 1 << e; return; }
  if (a.b & (1 << d)) return;
  if (!(triDir(a.t, d) & colour)) evt(st, 'triplex');
  a.t |= colour << (3 * d); b.t |= colour << (3 * e);
}
function applyGlyphs(rt, st, half) {
  // conversion outputs announced in the first half-cycle appear now (after the motion phase)
  if (half === 2 && st.producing.length) {
    for (const p of st.producing) {
      const k = hexKey(p.u, p.v);
      if (st.atoms.has(k)) { fail(st, 'atom moved onto a conversion output', p.u, p.v); return; }
      st.atoms.set(k, { id: st.nextId++, u: p.u, v: p.v, el: p.el, b: 0, t: 0, g: 0 }); mark(st, p.u, p.v);
    }
    st.producing = [];
  }
  const at = (c) => { const a = atomAt(st, c[0], c[1]); return a && !a.wheel ? a : undefined; };
  for (const g of rt.glyphs) {
    const C = g.cells;
    switch (g.type) {
      case 'bonder': { const a = at(C[0]), b = at(C[1]); if (a && b) addBond(st, a, b, g.d, 0); break; }
      case 'multi': {
        const c = at(C[0]); if (!c) break;
        for (let i = 1; i < 4; i++) { const o = at(C[i]); if (o) addBond(st, c, o, dirOf(C[i][0] - C[0][0], C[i][1] - C[0][1]), 0); }
        break;
      }
      case 'triplex': {
        // cells: 0 = ky, 1 = yr, 2 = rk ; pairs get the Y, R and K colour (bits R=1, Y=2, K=4) between fire atoms
        const pairs = [[0, 1, 2], [1, 2, 1], [2, 0, 4]];
        for (const [i, j, col] of pairs) {
          const a = at(C[i]), b = at(C[j]);
          if (a && b && a.el === EL.FIRE && b.el === EL.FIRE) addBond(st, a, b, dirOf(C[j][0] - C[i][0], C[j][1] - C[i][1]), col);
        }
        break;
      }
      case 'unbonder': {
        const a = at(C[0]), b = at(C[1]), d = g.d, e = (d + 3) % 6;
        if (a && b && ((a.b & (1 << d)) || triDir(a.t, d))) { evt(st, 'unbonder'); for (const x of component(st, a)) x.link = null; a.b &= ~(1 << d); b.b &= ~(1 << e); a.t &= ~(7 << (3 * d)); b.t &= ~(7 << (3 * e)); }
        break;
      }
      case 'calc': { const a = at(C[0]); if (a && isCardinal(a.el)) { a.el = EL.SALT; evt(st, 'calc'); } break; }
      case 'dup': { const a = atomAt(st, C[0][0], C[0][1]), b = at(C[1]); if (a && b && isCardinal(a.el) && b.el === EL.SALT) { b.el = a.el; evt(st, 'dup'); } break; }
      case 'proj': {
        const q = at(C[0]), m = at(C[1]);
        if (q && m && q.el === EL.QS && !q.b && !q.t && !q.g && !q.link && isMetal(m.el) && m.el !== EL.GOLD) { removeAtom(st, q); m.el -= 1; evt(st, 'proj'); }
        break;
      }
      case 'disposal': { const a = at(C[0]); if (a && !a.b && !a.t && !a.g && !a.link) { removeAtom(st, a); evt(st, 'disposal'); } break; }
      case 'reject': {
        const a = at(C[0]), c = C[1];
        const free = !st.atoms.has(hexKey(c[0], c[1])) && !st.producing.some((p) => p.u === c[0] && p.v === c[1]);
        if (a && isMetal(a.el) && a.el !== EL.LEAD && free) { st.atoms.set(hexKey(c[0], c[1]), { id: st.nextId++, u: c[0], v: c[1], el: EL.QS, b: 0, t: 0, g: 0 }); mark(st, c[0], c[1]); a.el += 1; evt(st, 'reject'); }
        break;
      }
      default: {
        // conversion glyphs act in the first half-cycle only
        if (half !== 1) break;
        const outFree = (c) => !st.atoms.has(hexKey(c[0], c[1])) && !st.producing.some((p) => p.u === c[0] && p.v === c[1]);
        const consume = (list, outs) => { for (const a of list) removeAtom(st, a); for (const [c, el] of outs) st.producing.push({ u: c[0], v: c[1], el }); evt(st, g.type); };
        if (g.type === 'divide') {
          const a = at(C[0]);
          if (a && !a.b && !a.t && !a.g && !a.link && isMetal(a.el) && a.el !== EL.LEAD && outFree(C[1]) && outFree(C[2])) { const [x, y] = divisionLevels(12 - a.el); consume([a], [[C[1], 12 - x], [C[2], 12 - y]]); }
        } else if (g.type === 'prolif') {
          const m = atomAt(st, C[0][0], C[0][1]), q = at(C[1]);
          if (m && isMetal(m.el) && q && !q.b && !q.t && !q.g && !q.link && q.el === EL.QS && outFree(C[2])) consume([q], [[C[2], m.el]]);
        } else if (g.type === 'purif') {
          const a = at(C[0]), b = at(C[1]);
          if (free(a) && free(b) && a.el === b.el && isMetal(a.el) && a.el !== EL.GOLD && outFree(C[2])) consume([a, b], [[C[2], a.el - 1]]);
        } else if (g.type === 'anim') {
          const a = at(C[0]), b = at(C[1]);
          if (free(a) && free(b) && a.el === EL.SALT && b.el === EL.SALT && outFree(C[2]) && outFree(C[3])) consume([a, b], [[C[2], EL.VITAE], [C[3], EL.MORS]]);
        } else if (g.type === 'disp') {
          const a = at(C[0]);
          if (free(a) && a.el === EL.QUINT && C.slice(1).every(outFree)) consume([a], [[C[1], EL.EARTH], [C[2], EL.WATER], [C[3], EL.FIRE], [C[4], EL.AIR]]);
        } else if (g.type === 'unif') {
          const ins = C.slice(1).map(at);
          if (ins.every(free) && new Set(ins.map((x) => x.el)).size === 4 && ins.every((x) => isCardinal(x.el)) && outFree(C[0])) consume(ins, [[C[0], EL.QUINT]]);
        }
      }
    }
  }
}
function consumeOutputs(rt, st) {
  rt.outputs.forEach((o, i) => {
    if (o.poly) {
      const p = o.poly, a = atomAt(st, p.center[0], p.center[1]);
      if (!a) return;
      const comp = component(st, a), scale = rt.target / 6;
      let count = 1 + Math.floor(st.outCount[i] / scale);
      while (count <= 1000 && polyMatches(p, comp, count)) { st.outCount[i] = count * scale; count++; }
      return;
    }
    const c = o.cells[0];
    const a = atomAt(st, c.u, c.v);
    if (!a || a.wheel) return;
    const comp = component(st, a);
    if (comp.length !== o.cells.length) return;
    for (const x of comp) {
      if (x.g) return;
      const e = o.map.get(hexKey(x.u, x.v));
      if (!e || e.el !== x.el || e.b !== x.b || e.t !== x.t) return;
    }
    for (const x of comp) removeAtom(st, x);
    st.outCount[i]++;
  });
}
function postHalf(rt, st, half) {
  markArmArea(rt, st);
  spawnInputs(rt, st);
  applyGlyphs(rt, st, half);
  if (!st.err) consumeOutputs(rt, st);
}
function instFor(rt, st, i, override) {
  if (override) return override[i] || 'O';
  const a = rt.arms[i];
  if (!a.tape.length) return 'O';
  let idx = st.cycle - a.start;
  if (idx < 0) return 'O';
  // a halted arm plays its tape once; the rest loop
  if (!a.halts) idx %= rt.period;
  return idx < a.tape.length ? a.tape[idx] : 'O';
}

function grabPhase(rt, st, override) {
  for (let i = 0; i < rt.arms.length; i++) {
    const c = instFor(rt, st, i, override);
    const s = st.arms[i], arm = rt.arms[i];
    if (arm.def.wheel) continue;
    if (c === 'f' && !s.grabbing) {
      s.grabbing = true;
      for (let gi = 0; gi < arm.grips.length; gi++) {
        const [u, v] = gripPos(arm, s, gi);
        const a = atomAt(st, u, v);
        if (a && !a.wheel) { a.g++; s.held[gi] = a; }
      }
    } else if (c === 'r' && s.grabbing) {
      s.grabbing = false;
      for (let gi = 0; gi < s.held.length; gi++) { if (s.held[gi]) { s.held[gi].g--; s.held[gi] = null; } }
    }
  }
}

// omsim's record_swing_area: hexes a long arm sweeps when it rotates (counted as area).
function swingArea(st, bu, bv, pu, pv, k) {
  if (!st.area) return;
  let ou = pu - bu, ov = pv - bv;
  if (k === -1) { const t = ou; ou = ou + ov; ov = -t; }
  const len = Math.abs(ou) | Math.abs(ov);
  ou = Math.sign(ou); ov = Math.sign(ov);
  const m = (a, b, c, d) => mark(st, bu + a * ou + b * ov, bv + c * ou + d * ov);
  if (len >= 3) { m(3, -1, 1, 4); m(2, -2, 2, 4); m(1, -3, 3, 4); }
  if (len >= 2) { m(2, -1, 1, 3); m(1, -1, 1, 2); m(1, -2, 2, 3); }
}

// Motion half-cycle, following omsim: every gripper holding an atom produces a movement of its
// molecule; a molecule may be moved twice only by identical movements; an arm that holds a moving
// atom while executing no motion itself fails; then continuous collision checks.
function motionPhase(rt, st, override) {
  const moves = [];
  const atomMove = new Map();
  const armUpdates = [];
  const moved = new Array(rt.arms.length).fill(false);
  const equal = (a, b) => (a.kind === 'tr' && b.kind === 'tr') ? (a.du === b.du && a.dv === b.dv)
    : (a.kind === 'rot' && b.kind === 'rot' && a.k === b.k && a.cu === b.cu && a.cv === b.cv);
  for (let i = 0; i < rt.arms.length; i++) {
    const c = instFor(rt, st, i, override);
    if (MOTION.indexOf(c) < 0) continue;
    const s = st.arms[i], arm = rt.arms[i];
    let tr = null;
    if (c === 'w' || c === 's') {
      if (!arm.piston) { fail(st, 'extend/retract on a non-piston arm', s.u, s.v); return; }
      if ((c === 'w' && s.len >= 3) || (c === 's' && s.len <= 1)) continue;
    } else if (c === 'g' || c === 't') {
      if (!arm.track) { fail(st, 'track move without a track', s.u, s.v); return; }
      const n = arm.track.hexes.length;
      let j = s.trackIdx + (c === 'g' ? 1 : -1);
      if (arm.track.loop) j = (j + n) % n; else if (j < 0 || j >= n) continue;
      const [nu, nv] = arm.track.hexes[j];
      tr = { du: nu - s.u, dv: nv - s.v, j };
    }
    moved[i] = true;
    const k = (c === 'a' || c === 'q') ? 1 : -1;
    for (let gi = 0; gi < arm.grips.length; gi++) {
      const [gu, gv] = gripPos(arm, s, gi);
      if (c === 'a' || c === 'd') swingArea(st, s.u, s.v, gu, gv, k);
      const h = s.held[gi];
      if (!s.grabbing || !h) continue;
      let mv;
      if (c === 'a' || c === 'd') mv = { kind: 'rot', cu: s.u, cv: s.v, k };
      else if (c === 'q' || c === 'e') mv = { kind: 'rot', cu: gu, cv: gv, k };
      else if (c === 'w' || c === 's') { const d = DIRS[mod6(s.rot)], dl = c === 'w' ? 1 : -1; mv = { kind: 'tr', du: d[0] * dl, dv: d[1] * dl }; }
      else mv = { kind: 'tr', du: tr.du, dv: tr.dv };
      const prev = atomMove.get(h);
      if (prev !== undefined) {
        if (!equal(moves[prev], mv)) { fail(st, 'atom moved in two directions simultaneously', h.u, h.v); return; }
        continue;
      }
      mv.idx = moves.length; mv.atoms = []; moves.push(mv);
      for (const a of component(st, h)) if (!atomMove.has(a)) { atomMove.set(a, mv.idx); mv.atoms.push(a); }
    }
    if (c === 'a' || c === 'd') armUpdates.push([i, { rot: k }]);
    else if (c === 'w' || c === 's') armUpdates.push([i, { len: c === 'w' ? 1 : -1 }]);
    else if (tr) armUpdates.push([i, { du: tr.du, dv: tr.dv, trackIdx: tr.j }]);
  }
  // a static arm (no motion instruction this cycle, tape started) holding a moving atom
  for (let j = 0; j < rt.arms.length; j++) {
    const s = st.arms[j];
    if (moved[j] || !s.grabbing) continue;
    const started = !!override || (rt.arms[j].tape.length > 0 && st.cycle >= rt.arms[j].start);
    if (!started) continue;
    for (const h of s.held) if (h && atomMove.has(h)) { fail(st, 'atom moved while being held stationary by another arm', h.u, h.v); return; }
  }
  const applyArms = () => {
    for (const [i, u] of armUpdates) {
      const s = st.arms[i];
      if (u.rot) s.rot = mod6(s.rot + u.rot);
      if (u.len) s.len += u.len;
      if (u.du !== undefined) { s.u += u.du; s.v += u.dv; s.trackIdx = u.trackIdx; }
    }
  };
  const movingBase = armUpdates.some((u) => u[1].du !== undefined);
  if (!moves.length && !movingBase) {
    if (st.rec && armUpdates.length) st.curMoves = { atoms: new Map(), arms: armUpdates.map(([i, u]) => ({ i, ...u })) };
    applyArms(); return;
  }
  // ---- continuous collision check (omsim's sampling: fixed fractions, end point excluded)
  const movers = [];
  let maxRot = 1;
  for (const mv of moves) {
    if (mv.kind === 'rot') { const [px, py] = toXY(mv.cu, mv.cv); mv.px = px; mv.py = py; }
    else { const [dx, dy] = toXY(mv.du, mv.dv); mv.dx = dx; mv.dy = dy; }
    for (const a of mv.atoms) {
      const [x, y] = toXY(a.u, a.v);
      movers.push({ a, mv, x0: x, y0: y });
      if (mv.kind === 'rot') { const d = hexDist(a.u - mv.cu, a.v - mv.cv); if (d > maxRot) maxRot = d; }
    }
  }
  let inc = 0.25 / Math.pow(2, Math.round(Math.log2(maxRot)));
  if (!(inc <= 0.125)) inc = 0.125;
  const bases = rt.arms.map((a, i) => {
    const s = st.arms[i];
    const [x, y] = toXY(s.u, s.v);
    const up = armUpdates.find((u) => u[0] === i && u[1].du !== undefined);
    const [dx, dy] = up ? toXY(up[1].du, up[1].dv) : [0, 0];
    return { x, y, dx, dy, moving: !!up };
  });
  const AA2 = COLL_AA * COLL_AA, AB2 = COLL_AB * COLL_AB, BB2 = 4 * BASE_R * BASE_R;
  const AP2 = (ATOM_R + 15 / 82) * (ATOM_R + 15 / 82), BP2 = (BASE_R + 15 / 82) * (BASE_R + 15 / 82);
  const stat = [];
  for (const a of st.atoms.values()) { if (!atomMove.has(a)) stat.push(a.u + a.v / 2, a.v * SQ3_2, a.u, a.v); }
  const prod = []; for (const p of st.producing) prod.push(p.u + p.v / 2, p.v * SQ3_2, p.u, p.v);
  const fixedBases = bases.filter((b) => !b.moving), movBases = bases.filter((b) => b.moving);
  const pos = new Float64Array(movers.length * 2);
  const mb = new Float64Array(movBases.length * 2);
  for (let t = inc; t < 1; t += inc) {
    const angBase = t * Math.PI / 3, csP = Math.cos(angBase), snP = Math.sin(angBase);
    for (let bi = 0; bi < movBases.length; bi++) {
      const b = movBases[bi], bx = b.x + b.dx * t, by = b.y + b.dy * t;
      mb[2 * bi] = bx; mb[2 * bi + 1] = by;
      for (let j = 0; j < stat.length; j += 4) { const dx = bx - stat[j], dy = by - stat[j + 1]; if (dx * dx + dy * dy < AB2) { fail(st, 'arm base hit an atom', stat[j + 2], stat[j + 3]); return; } }
      for (const o of fixedBases) { const dx = bx - o.x, dy = by - o.y; if (dx * dx + dy * dy < BB2) { fail(st, 'arm bases collided', ...fromXY(bx, by)); return; } }
      for (let oj = 0; oj < bi; oj++) { const dx = bx - mb[2 * oj], dy = by - mb[2 * oj + 1]; if (dx * dx + dy * dy < BB2) { fail(st, 'arm bases collided', ...fromXY(bx, by)); return; } }
      for (let j = 0; j < prod.length; j += 4) { const dx = bx - prod[j], dy = by - prod[j + 1]; if (dx * dx + dy * dy < BP2) { fail(st, 'arm base hit an atom being produced', prod[j + 2], prod[j + 3]); return; } }
    }
    for (let m = 0; m < movers.length; m++) {
      const mo = movers[m], mv = mo.mv;
      let x, y;
      if (mv.kind === 'rot') {
        const sn = mv.k > 0 ? snP : -snP;
        const rx = mo.x0 - mv.px, ry = mo.y0 - mv.py;
        x = mv.px + rx * csP - ry * sn; y = mv.py + rx * sn + ry * csP;
      } else { x = mo.x0 + mv.dx * t; y = mo.y0 + mv.dy * t; }
      pos[2 * m] = x; pos[2 * m + 1] = y;
      for (let j = 0; j < stat.length; j += 4) {
        const dx = x - stat[j], dy = y - stat[j + 1];
        if (dx * dx + dy * dy < AA2) { fail(st, 'collision with an atom', stat[j + 2], stat[j + 3]); return; }
      }
      for (let j = 0; j < prod.length; j += 4) {
        const dx = x - prod[j], dy = y - prod[j + 1];
        if (dx * dx + dy * dy < AP2) { fail(st, 'collision with an atom being produced', prod[j + 2], prod[j + 3]); return; }
      }
      for (const b of fixedBases) { const dx = x - b.x, dy = y - b.y; if (dx * dx + dy * dy < AB2) { fail(st, 'atom hit an arm base', ...fromXY(b.x, b.y)); return; } }
      for (let bi = 0; bi < movBases.length; bi++) { const dx = x - mb[2 * bi], dy = y - mb[2 * bi + 1]; if (dx * dx + dy * dy < AB2) { fail(st, 'atom hit an arm base', ...fromXY(mb[2 * bi], mb[2 * bi + 1])); return; } }
      if (st.area) {
        const [hu, hv] = fromXY(x, y);
        for (let d = -1; d < 6; d++) {
          const nu = d < 0 ? hu : hu + DIRS[d][0], nv = d < 0 ? hv : hv + DIRS[d][1];
          const cx = nu + nv / 2, cy = nv * SQ3_2, dx = x - cx, dy = y - cy;
          if (dx * dx + dy * dy < AA2) mark(st, nu, nv);
        }
      }
    }
    if (moves.length > 1) {
      for (let m = 0; m < movers.length; m++) for (let n = m + 1; n < movers.length; n++) {
        if (movers[m].mv === movers[n].mv) continue;
        const dx = pos[2 * m] - pos[2 * n], dy = pos[2 * m + 1] - pos[2 * n + 1];
        if (dx * dx + dy * dy < AA2) { fail(st, 'moving atoms collided', ...fromXY(pos[2 * m], pos[2 * m + 1])); return; }
      }
    }
  }
  // ---- apply
  if (st.rec) {
    st.curMoves = { atoms: new Map(), arms: armUpdates.map(([i, u]) => ({ i, ...u })) };
    for (const mo of movers) st.curMoves.atoms.set(mo.a.id, mo.mv.kind === 'rot' ? { kind: 'rot', px: mo.mv.px, py: mo.mv.py, k: mo.mv.k } : { kind: 'tr', dx: mo.mv.dx, dy: mo.mv.dy });
  }
  for (const mo of movers) st.atoms.delete(hexKey(mo.a.u, mo.a.v));
  for (const mo of movers) {
    const a = mo.a, mv = mo.mv;
    if (mv.kind === 'rot') {
      const [ru, rv] = rotHex(a.u - mv.cu, a.v - mv.cv, mv.k);
      a.u = mv.cu + ru; a.v = mv.cv + rv; a.b = rotMask(a.b, mv.k); a.t = rotTri(a.t, mv.k);
    } else { a.u += mv.du; a.v += mv.dv; }
    const k = hexKey(a.u, a.v);
    if (st.atoms.has(k)) { fail(st, 'atoms overlap', a.u, a.v); return; }
    st.atoms.set(k, a); mark(st, a.u, a.v);
  }
  applyArms();
}

function replayFrame(st) {
  return {
    cycle: st.cycle,
    atoms: Array.from(st.atoms.values(), (a) => ({ id: a.id, u: a.u, v: a.v, el: a.el, b: a.b, t: a.t })),
    arms: st.arms.map((s) => ({ u: s.u, v: s.v, rot: s.rot, len: s.len, grabbing: s.grabbing })),
    out: st.outCount.slice(),
  };
}

function step(rt, st, override) {
  if (st.rec) st.rec.push(replayFrame(st));
  st.curMoves = null;
  grabPhase(rt, st, override);
  postHalf(rt, st, 1);
  if (st.rec) { const r = st.rec[st.rec.length - 1]; r.grab = st.arms.map((s) => s.grabbing); }
  motionPhase(rt, st, override);
  if (st.rec) st.rec[st.rec.length - 1].moves = st.curMoves;
  if (!st.err) postHalf(rt, st, 2);
  st.cycle++;
  if (!st.err && rt.outputs.length) {
    let min = Infinity; for (const c of st.outCount) if (c < min) min = c;
    st.done = min >= rt.target;
  }
}

// ---------------------------------------------------------------- scoring
function solutionCost(sol) {
  let c = 0;
  const seen = new Set();
  for (const a of sol.arms) {
    c += ARMS[a.type].cost;
    if (a.track && a.track.hexes) { const sig = a.track.hexes.map((h) => h[0] + ',' + h[1]).join(';'); if (!seen.has(sig)) { seen.add(sig); c += TRACK_COST * a.track.hexes.length; } }
  }
  for (const g of sol.glyphs) c += GLYPHS[g.type].cost;
  c += TRACK_COST * (sol.spare_track || []).length;
  return c;
}
function instructionCount(sol) {
  let n = 0; for (const a of sol.arms) for (const ch of a.tape || '') if (ch !== 'O') n++;
  return n;
}
// how well does a connected atom group match a product (max atoms aligned with right element & bonds)?
function prepProduct(mol) {
  const rots = [];
  for (let r = 0; r < 6; r++) {
    const cells = placeMolecule(mol, 0, 0, r);
    const map = new Map(); for (const c of cells) map.set(hexKey(c.u, c.v), c);
    rots.push({ cells, map });
  }
  return { size: mol.atoms.length, rots };
}
// how close is element `have` to the wanted element (1 = same, partial = can still be converted into it)
function elCredit(have, want) {
  if (have === want) return 1;
  if (isMetal(have) && isMetal(want) && have > want) return 0.55 - 0.07 * (have - want); // projection can raise it
  if (isCardinal(have) && want === EL.SALT) return 0.6; // calcification
  return 0;
}
function matchComponent(comp, prep) {
  let best = 0;
  for (const R of prep.rots) {
    for (const a of comp) {
      for (const c of R.cells) {
        if (!elCredit(a.el, c.el)) continue;
        const ou = c.u - a.u, ov = c.v - a.v;
        let m = 0;
        for (const x of comp) {
          const e = R.map.get(hexKey(x.u + ou, x.v + ov));
          if (!e) continue;
          const cr = elCredit(x.el, e.el);
          if (cr) m += cr * ((e.b === x.b && e.t === x.t) ? 1 : 0.75);
        }
        if (m > best) best = m;
      }
    }
  }
  const extra = comp.length - Math.min(comp.length, prep.size);
  return Math.max(0, best - 0.5 * extra);
}
function components(st) {
  const seen = new Set(), comps = [];
  for (const a of st.atoms.values()) { if (seen.has(a)) continue; const c = component(st, a); for (const x of c) seen.add(x); comps.push(c); }
  return comps;
}

// Race needs random access even on 30k-cycle stored solutions. Keep one state
// per page, reconstruct only the page currently being watched, and include the
// post-delivery state (ordinary recordings end just before the last step).
function replayIndex(rt, st) {
  const size = 128, checkpoints = [];
  const deliveries = rt.outputs.map(() => []);
  const arms = rt.arms.map(() => ({ active: 0, loaded: 0, empty: 0, longest: 0, start: 0 }));
  const streak = arms.map(() => 0), track = [], held = [];
  let page = -1, frames;
  return {
    deliveries, arms, area: st.area,
    get length() { return st.cycle + 1; },
    before() {
      if (st.cycle % size === 0) checkpoints.push(cloneState(st));
      for (let i = 0; i < arms.length; i++) {
        const op = instFor(rt, st, i);
        if (op && op !== 'O') arms[i].active++;
        track[i] = st.arms[i].trackIdx;
        held[i] = st.arms[i].held.some(Boolean);
      }
    },
    after() {
      for (let i = 0; i < arms.length; i++) {
        const travel = track[i] !== st.arms[i].trackIdx;
        if (travel && !held[i]) {
          arms[i].empty++;
          if (++streak[i] > arms[i].longest) {
            arms[i].longest = streak[i];
            arms[i].start = st.cycle - streak[i];
          }
        } else {
          if (travel) arms[i].loaded++;
          streak[i] = 0;
        }
      }
      for (let i = 0; i < deliveries.length; i++) {
        const times = deliveries[i];
        // Polymer outputs can satisfy several target units in one step.
        while (times.length < Math.min(rt.target, st.outCount[i])) times.push(st.cycle);
      }
    },
    at(cycle) {
      if (cycle === st.cycle) return replayFrame(st);
      const next = Math.floor(cycle / size);
      if (next !== page) {
        const cursor = cloneState(checkpoints[next]);
        frames = cursor.rec = [];
        const end = Math.min(st.cycle, (next + 1) * size);
        while (cursor.cycle < end) step(rt, cursor);
        page = next;
      }
      return frames[cycle % size];
    },
  };
}

function evaluate(puzzle, sol, opts) {
  opts = opts || {};
  const rt = compileSolution(puzzle, sol);
  if (rt.err) return { ok: false, compileError: true, err: rt.err };
  const st = initState(rt, { area: opts.area !== false, record: !!opts.record, events: !!opts.progress });
  const index = opts.indexReplay ? replayIndex(rt, st) : null;
  const maxCycles = opts.maxCycles || 3000;
  let bestOut = 0, bestAsm = 0;
  const preps = opts.progress ? puzzle.products.map(prepProduct) : null;
  const early = opts.earlyStop || 0;
  while (!st.done && !st.err && st.cycle < maxCycles) {
    if (index) index.before();
    step(rt, st);
    if (index) index.after();
    if (preps && !st.err) {
      // atoms sitting on output hexes
      let s = 0;
      rt.outputs.forEach((o) => { let m = 0; for (const c of o.cells) { const a = atomAt(st, c.u, c.v); const cr = a ? elCredit(a.el, c.el) : 0; if (cr) m += cr * (a.b === c.b ? 1 : 0.6); } s += m / o.cells.length; });
      s /= Math.max(1, rt.outputs.length);
      if (s > bestOut) bestOut = s;
      if ((st.cycle & 1) === 0) {
        for (const comp of components(st)) for (const p of preps) { const m = matchComponent(comp, p) / p.size; if (m > bestAsm) bestAsm = m; }
      }
    }
    if (early && st.cycle >= early) { let tot = 0; for (const c of st.outCount) tot += c; if (!tot) break; }
  }
  const outputs = st.outCount.reduce((x, y) => x + Math.min(y, rt.target), 0);
  const res = {
    ok: st.done && !st.err, err: st.err, errAt: st.errAt, cycles: st.cycle, outputs, outFrac: outputs / (rt.target * Math.max(1, rt.outputs.length)),
    bestOut, bestAsm, period: rt.period, rec: st.rec, rt, events: st.ev,
  };
  if (index) res.index = index;
  if (!res.ok && !st.err && st.cycle >= maxCycles) res.err = 'did not finish';
  if (!res.ok && !res.err) res.err = 'stopped early (no output)';
  if (res.ok) {
    const cost = solutionCost(sol), area = st.area ? st.area.size : 0, instr = instructionCount(sol);
    res.score = { cost, cycles: st.cycle, area, instr, sum: cost + st.cycle + area };
  }
  return res;
}

// ---------------------------------------------------------------- .puzzle / .solution files
class Reader {
  constructor(buf) { this.d = new DataView(buf); this.p = 0; this.bytes = new Uint8Array(buf); }
  u8() { if (this.p >= this.d.byteLength) throw new Error('unexpected end of file'); return this.d.getUint8(this.p++); }
  i8() { const v = this.u8(); return v > 127 ? v - 256 : v; }
  u32() { if (this.p + 4 > this.d.byteLength) throw new Error('unexpected end of file'); const v = this.d.getUint32(this.p, true); this.p += 4; return v; }
  i32() { const v = this.d.getInt32(this.p, true); this.p += 4; return v; }
  u64() { const lo = this.u32(), hi = this.u32(); return hi * 4294967296 + lo; }
  str() {
    let len = 0, shift = 0;
    for (;;) { const b = this.u8(); len |= (b & 0x7f) << shift; shift += 7; if (!(b & 0x80)) break; }
    const s = new TextDecoder().decode(this.bytes.subarray(this.p, this.p + len)); this.p += len; return s;
  }
}
function parsePuzzleFile(buf, fileId) {
  const r = new Reader(buf);
  if (r.u32() !== 3) throw new Error('not an Opus Magnum .puzzle file (version ≠ 3)');
  const p = { id: 'file:' + fileId, fileId, name: r.str(), source: 'file', reagents: [], products: [], outputScale: 1 };
  r.u64();
  p.partsAvailable = r.u64();
  let unsupported = '';
  const mol = () => {
    const atoms = [], bonds = [], open = [];
    const n = r.u32();
    for (let i = 0; i < n; i++) { const el = r.u8(); const u = r.i8(); const v = r.i8(); atoms.push({ el, u, v }); if (el === EL.REPEAT || el > 16 || el < 1) unsupported = unsupported || 'polymer (repeating) outputs are not simulated'; }
    const nb = r.u32();
    for (let i = 0; i < nb; i++) {
      const t = r.u8(), fu = r.i8(), fv = r.i8(), tu = r.i8(), tv = r.i8();
      const a = atoms.findIndex((x) => x.u === fu && x.v === fv), b = atoms.findIndex((x) => x.u === tu && x.v === tv);
      const d = dirOf(tu - fu, tv - fv), colors = ((t >> 1) & 1) | (((t >> 3) & 1) << 1) | (((t >> 2) & 1) << 2);
      if (d >= 0 && a >= 0 && b < 0) { open.push([a, d, !!(t & 1), colors]); continue; }
      if (d >= 0 && a < 0 && b >= 0) { open.push([b, (d + 3) % 6, !!(t & 1), colors]); continue; }
      if (a < 0 || b < 0 || d < 0) { unsupported = unsupported || 'unusual bonds'; continue; }
      if (t & 1) bonds.push([a, b]);
      if (t === 14 || (t & 1 && (t & 14) === 14)) bonds.push([a, b, 't']);
      else if (t & 14) bonds.push([a, b, 't', ((t >> 1) & 1) | (((t >> 3) & 1) << 1) | (((t >> 2) & 1) << 2)]); // the simulator orders colours red, yellow, black
    }
    return open.length ? { atoms, bonds, open } : { atoms, bonds };
  };
  const ni = r.u32(); for (let i = 0; i < ni; i++) p.reagents.push(mol());
  const no = r.u32(); for (let i = 0; i < no; i++) p.products.push(mol());
  p.outputScale = r.u32() || 1;
  p.production = r.u8() !== 0;
  if (p.production) unsupported = 'production puzzles are not simulated';
  if (p.products.some((m) => m.atoms.some((a) => a.el === EL.REPEAT))) unsupported = 'polymer (repeating) outputs are not simulated';
  if (unsupported) p.unsupportedFeature = unsupported;
  p.category = 'imported';
  return p;
}
function writeSolutionFile(puzzle, sol, name, score) {
  const bytes = [];
  const u32 = (v) => { bytes.push(v & 255, (v >>> 8) & 255, (v >>> 16) & 255, (v >>> 24) & 255); };
  const i32 = (v) => u32(v >>> 0);
  const str = (s) => {
    const b = new TextEncoder().encode(s);
    let n = b.length; do { let x = n & 0x7f; n >>>= 7; if (n) x |= 0x80; bytes.push(x); } while (n);
    for (const x of b) bytes.push(x);
  };
  const FILE_INSTR = { d: 'R', a: 'r', w: 'E', s: 'e', f: 'G', r: 'g', e: 'P', q: 'p', g: 'A', t: 'a' };
  u32(7); str(puzzle.fileId || puzzle.id); str(name || 'Opus Lab');
  if (score) { u32(4); u32(0); u32(score.cycles); u32(1); u32(score.cost); u32(2); u32(score.area); u32(3); u32(score.instr); } else u32(0);
  const parts = [];
  sol.arms.forEach((a, i) => {
    const ex = expandTape(a, ARMS[a.type]);
    const instr = [];
    ex.tape.forEach((c, j) => { if (c !== 'O') instr.push([(a.start | 0) + ex.lead + j, FILE_INSTR[c].charCodeAt(0)]); });
    parts.push({ name: a.type, u: a.u, v: a.v, size: a.len, rot: a.rot, io: 0, instr, arm: i });
    if (a.track && a.track.hexes) parts.push({ name: 'track', u: a.track.hexes[0][0], v: a.track.hexes[0][1], size: 1, rot: 0, io: 0, instr: [], track: a.track.hexes.map(([u, v]) => [u - a.track.hexes[0][0], v - a.track.hexes[0][1]]), arm: 0 });
  });
  for (const g of sol.glyphs) parts.push({ name: GLYPHS[g.type].file, u: g.u, v: g.v, size: 1, rot: g.rot, io: 0, instr: [], arm: 0 });
  for (const x of sol.inputs) parts.push({ name: 'input', u: x.u, v: x.v, size: 1, rot: x.rot, io: x.idx, instr: [], arm: 0 });
  for (const x of sol.outputs) parts.push({ name: puzzle.products[x.idx].atoms.some((a) => a.el === 15) ? 'out-rep' : 'out-std', u: x.u, v: x.v, size: 1, rot: x.rot, io: x.idx, instr: [], arm: 0 });
  u32(parts.length);
  for (const p of parts) {
    str(p.name); bytes.push(1); i32(p.u); i32(p.v); u32(p.size); i32(p.rot); u32(p.io);
    u32(p.instr.length); for (const [idx, ch] of p.instr) { i32(idx); bytes.push(ch); }
    if (p.name === 'track') { u32(p.track.length); for (const [u, v] of p.track) { i32(u); i32(v); } }
    u32(p.arm);
  }
  return new Uint8Array(bytes);
}

// ---------------------------------------------------------------- puzzle generator ("statistical mix")
const CARDINALS = [EL.AIR, EL.EARTH, EL.FIRE, EL.WATER];
function randomShape(rng, n, extraBondP) {
  const cells = [[0, 0]], bonds = [];
  const has = (u, v) => cells.some((c) => c[0] === u && c[1] === v);
  let guard = 0;
  while (cells.length < n && guard++ < 200) {
    const pi = rng.int(cells.length), d = rng.int(6);
    const u = cells[pi][0] + DIRS[d][0], v = cells[pi][1] + DIRS[d][1];
    if (has(u, v)) continue;
    cells.push([u, v]); bonds.push([pi, cells.length - 1]);
  }
  for (let i = 0; i < cells.length; i++) for (let j = i + 1; j < cells.length; j++) {
    if (hexDist(cells[i][0] - cells[j][0], cells[i][1] - cells[j][1]) !== 1) continue;
    if (bonds.some(([a, b]) => (a === i && b === j) || (a === j && b === i))) continue;
    if (rng.chance(extraBondP)) bonds.push([i, j]);
  }
  return { cells, bonds };
}
function makeMol(cells, els, bonds) { return normalizeMol({ atoms: cells.map((c, i) => ({ el: els[i], u: c[0], v: c[1] })), bonds }); }
const single = (el) => ({ atoms: [{ el, u: 0, v: 0 }], bonds: [] });
function lineShape(n, bent) {
  if (n === 2) return { cells: [[0, 0], [1, 0]], bonds: [[0, 1]] };
  return bent ? { cells: [[0, 0], [1, 0], [1, 1]], bonds: [[0, 1], [1, 2]] } : { cells: [[0, 0], [1, 0], [2, 0]], bonds: [[0, 1], [1, 2]] };
}

const TEMPLATES = {
  join(rng) {
    const n = rng.weighted([[2, 4], [3, 4], [4, 2]]);
    const shape = randomShape(rng, n, 0.3);
    const pal = rng.shuffle([EL.SALT, ...CARDINALS]).slice(0, rng.weighted([[1, 2], [2, 3]]));
    const els = shape.cells.map(() => rng.pick(pal));
    const used = [...new Set(els)];
    return { category: 'bond', title: `Bond ${n}`, reagents: used.map(single), products: [makeMol(shape.cells, els, shape.bonds)] };
  },
  calcify(rng) {
    const card = rng.pick(CARDINALS);
    if (rng.chance(0.3)) return { category: 'calcify', title: 'Calcify', reagents: [single(card)], products: [single(EL.SALT)] };
    const n = rng.weighted([[2, 3], [3, 2]]);
    const shape = randomShape(rng, n, 0.2);
    const els = shape.cells.map((_, i) => (i === 0 || rng.chance(0.4) ? EL.SALT : card));
    if (!els.includes(card)) els[els.length - 1] = card;
    return { category: 'calcify', title: `Calcify + bond ${n}`, reagents: [single(card)], products: [makeMol(shape.cells, els, shape.bonds)] };
  },
  split(rng) {
    const a = rng.pick(CARDINALS.concat([EL.SALT])), b = rng.pick(CARDINALS.concat([EL.SALT]));
    if (a === b) {
      const n = rng.weighted([[2, 3], [3, 1]]);
      const sh = lineShape(n, rng.chance(0.5));
      return { category: 'unbond', title: `Split ${n}`, reagents: [makeMol(sh.cells, sh.cells.map(() => a), sh.bonds)], products: [single(a)] };
    }
    const sh = lineShape(2);
    return { category: 'unbond', title: 'Split pair', reagents: [makeMol(sh.cells, [a, b], sh.bonds)], products: [single(a), single(b)] };
  },
  transmute(rng) {
    const from = rng.pick([EL.LEAD, EL.TIN, EL.IRON, EL.COPPER, EL.SILVER]);
    const steps = from !== EL.SILVER && rng.chance(0.25) ? 2 : 1;
    const to = from - steps;
    if (rng.chance(0.3)) {
      const sh = lineShape(2);
      return { category: 'project', title: 'Project + bond', reagents: [single(EL.QS), single(from), single(EL.SALT)], products: [makeMol(sh.cells, [to, EL.SALT], sh.bonds)] };
    }
    return { category: 'project', title: steps > 1 ? 'Project ×2' : 'Project', reagents: [single(EL.QS), single(from)], products: [single(to)] };
  },
  reshape(rng) {
    const e1 = rng.pick(CARDINALS), e2 = rng.chance(0.5) ? e1 : rng.pick(CARDINALS.concat([EL.SALT]));
    const src = lineShape(3, false), dst = lineShape(3, true);
    if (rng.chance(0.4)) { dst.cells = [[0, 0], [1, 0], [0, 1]]; dst.bonds = [[0, 1], [0, 2], [1, 2]]; }
    return { category: 'reshape', title: 'Reshape', reagents: [makeMol(src.cells, [e1, e2, e1], src.bonds)], products: [makeMol(dst.cells, [e1, e2, e1], dst.bonds)] };
  },
  carry(rng) {
    const n = rng.weighted([[1, 1], [2, 3], [3, 2]]);
    const shape = randomShape(rng, n, 0.3);
    const els = shape.cells.map(() => rng.pick([EL.SALT, ...CARDINALS, EL.QS]));
    const m = makeMol(shape.cells, els, shape.bonds);
    return { category: 'carry', title: `Carry ${n}`, reagents: [m], products: [JSON.parse(JSON.stringify(m))] };
  },
  mix(rng) {
    const shape = randomShape(rng, 3, 0.25);
    const els = shape.cells.map(() => rng.pick([EL.SALT, ...CARDINALS]));
    const pair = makeMol([shape.cells[0], shape.cells[1]], [els[0], els[1]], [[0, 1]]);
    return { category: 'mix', title: 'Mix', reagents: [pair, single(els[2])], products: [makeMol(shape.cells, els, shape.bonds)] };
  },
};
const TEMPLATE_WEIGHTS = [['join', 30], ['calcify', 15], ['split', 12], ['transmute', 12], ['reshape', 8], ['carry', 8], ['mix', 15]];

function generatePuzzles(seed, count) {
  const rng = new RNG(seed);
  const list = [];
  let guard = 0;
  while (list.length < count && guard++ < count * 30) {
    const t = rng.weighted(TEMPLATE_WEIGHTS);
    const g = TEMPLATES[t](rng);
    const p = { reagents: g.reagents, products: g.products, outputScale: 1, source: 'generated', category: g.category, title: g.title };
    const an = analyzePuzzle(p);
    if (!an.supported) continue;
    const sig = JSON.stringify([p.reagents, p.products]);
    if (list.some((q) => q.sig === sig)) continue;
    // keep the mix varied: no title more than ~1/6 of the set
    if (list.filter((q) => q.title === p.title).length >= Math.max(2, Math.ceil(count / 8))) continue;
    p.sig = sig;
    p.difficulty = p.products.reduce((s, m) => s + m.atoms.length + m.bonds.length, 0) + Object.values(an.needs).reduce((s, x) => s + x, 0) * 2 + p.reagents.length;
    list.push(p);
  }
  list.sort((a, b) => a.difficulty - b.difficulty);
  list.forEach((p, i) => {
    p.id = `g${seed}-${i + 1}`;
    p.fileId = `OPUSLAB_${seed}_${i + 1}`;
    p.name = `${String(i + 1).padStart(2, '0')} · ${p.title}`;
  });
  return list;
}

const OM = {
  RNG, DIRS, EL, EL_INFO, GLYPHS, GLYPH_ORDER, ARMS, rotTri, INSTR, MOTION, TRACK_COST, ATOM_R, BASE_R,
  mod6, rotHex, hexKey, keyU, keyV, toXY, fromXY, hexDist, dirOf, rotMask,
  isCardinal, isMetal, molMasks, placeMolecule, molIsomorphic, molFormula,
  analyzePuzzle, compileSolution, expandTape, initState, cloneState, step, gripPos, component, components,
  solutionCost, instructionCount, prepProduct, matchComponent, evaluate,
  parsePuzzleFile, writeSolutionFile, generatePuzzles,
};
root.OM = Object.assign(root.OM || {}, OM);
if (typeof module !== 'undefined' && module.exports) module.exports = root.OM;
})(typeof globalThis !== 'undefined' ? globalThis : this);
