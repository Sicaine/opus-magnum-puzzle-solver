//! Width: best-first width search (Lipovetzky & Geffner 2017) over the simulator as a black box
//! (Frances et al. 2017). States are ranked by novelty first, then by a landmark count from the recipe
//! (deliveries, reactions, best partial product). Novelty does not care how long a plan is, so programs of
//! 100+ steps stay within reach, and a recipe step that lowers the partial match is not a wall.
//! Layouts are spines: arms on straight tracks, with every working cell of a glyph reachable, so the arm
//! carries atoms along the track instead of past its neighbours. Arms move one at a time during the
//! search, which makes the loop collision-free by construction; afterwards a verified scheduling pass
//! overlaps them. Later runs destroy and repair the best layouts (large neighbourhood search).

use super::evo::Polisher;
use super::layout::*;
use super::planner::{arm_acts, board_key, plan_cycle};
use super::*;
use crate::geom::*;
use crate::sim::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BinaryHeap, VecDeque};

type Plan = Vec<(u8, u8)>;
const REACTIONS: [GlyphType; 11] = [GlyphType::Reject, GlyphType::Divide, GlyphType::Prolif, GlyphType::Unbonder, GlyphType::Calc, GlyphType::Dup, GlyphType::Proj, GlyphType::Purif, GlyphType::Anim, GlyphType::Disp, GlyphType::Unif];

#[inline]
fn mix(a: u64, b: u64) -> u64 { (a.rotate_left(5) ^ b).wrapping_mul(0x517C_C1B7_2722_0A95) }

/// Can `have` still become `want` with the glyphs this recipe uses?
fn can_become(an: &Analysis, have: u8, want: u8) -> bool {
    have == want || (is_metal(have) && is_metal(want) && (have > want || an.need(GlyphType::Reject) || an.need(GlyphType::Divide))) || (is_cardinal(have) && want == SALT && an.need(GlyphType::Calc)) || (have == SALT && is_cardinal(want) && an.need(GlyphType::Dup))
}

// ---------------------------------------------------------------- one layout's planning problem
struct Ctx<'a> {
    an: &'a Analysis,
    rt: Runtime,
    s0: State,
    key0: u64,
    s0set: FxHashSet<u64>,
    preps: Vec<Prep>,
    want: Vec<u32>,
    caps: [u32; N_GLYPHS],
    max_spawn: u32,
    reach: FxHashSet<u32>,
    bonders: Vec<(i32, i32)>,
    matches: FxHashMap<u64, Vec<f64>>,
}
impl<'a> Ctx<'a> {
    fn new(p: &Puzzle, an: &'a Analysis, sol: &Solution) -> Option<Ctx<'a>> {
        let rec = an.recipe.as_ref()?;
        let rt = compile(p, sol, CompileOpts { allow_empty: true, partial: false }).ok()?;
        let s0 = State::new(&rt, false, true);
        let want: Vec<u32> = rt.outputs.iter().map(|o| rec.product_counts.get(o.idx).copied().unwrap_or(1).max(1) as u32).collect();
        let mut caps = [0u32; N_GLYPHS];
        for g in REACTIONS { caps[g.idx()] = rec.count(g) as u32; }
        let bonds: usize = sol.inputs.iter().map(|i| rec.reagents[i.idx].max(0) as usize * p.reagents[i.idx].bonds.len()).sum();
        caps[GlyphType::Unbonder.idx()] = bonds as u32;
        // every reagent used has one copy on the board already, and it spawns again at the end of the loop
        let spawned: i32 = sol.inputs.iter().map(|i| (rec.reagents[i.idx] + 1) * p.reagents[i.idx].atoms.len() as i32).sum();
        let wheels = sol.arms.iter().filter(|a| a.kind.wheel()).count() as i32;
        let max_spawn = (spawned + 2 * rec.anim + rec.purif + 4 * rec.disp + rec.unif + rec.rej + 2 * rec.div + rec.prol + 6 * wheels) as u32;
        let reach = sol.arms.iter().flat_map(reach_list).map(|(u, v)| hex_key(u, v)).collect();
        let bonders = rt.glyphs.iter().filter(|g| matches!(g.kind, GlyphType::Bonder | GlyphType::Multi | GlyphType::Triplex)).map(|g| g.cells[0]).collect();
        let s0set = s0.alive_atoms().map(|(_, a)| atom_hash(a)).collect();
        let preps = rt.outputs.iter().map(|o| prep_product(&p.products[o.idx])).collect();
        Some(Ctx { an, key0: board_key(&s0), s0set, preps, want, caps, max_spawn, reach, bonders, matches: FxHashMap::default(), rt, s0 })
    }
    fn delivered(&self, st: &State) -> bool { st.out_count.iter().zip(&self.want).all(|(a, b)| a >= b) }
    /// Best partial match of a molecule with each product; molecules repeat, so this is remembered.
    fn comp_match(&mut self, st: &State, comp: &[u32]) -> Vec<f64> {
        let (mu, mv) = comp.iter().map(|&s| { let a = st.atoms[s as usize]; (a.u, a.v) }).min().unwrap();
        let mut parts: Vec<u64> = comp.iter().map(|&s| { let a = st.atoms[s as usize]; mix(mix(hex_key(a.u - mu, a.v - mv) as u64, a.el as u64), (a.b as u64) << 20 | a.t as u64) }).collect();
        parts.sort_unstable();
        let k = parts.iter().fold(comp.len() as u64, |h, &x| mix(h, x));
        if let Some(m) = self.matches.get(&k) { return m.clone(); }
        let m: Vec<f64> = self.preps.iter().map(|p| match_component(st, comp, p)).collect();
        self.matches.insert(k, m.clone());
        m
    }
    /// Landmark count: products delivered, recipe reactions done, then best partial products or tidiness.
    fn progress(&mut self, st: &State) -> i32 {
        let mut g: i32 = st.out_count.iter().zip(&self.want).map(|(&c, &w)| 40 * c.min(w) as i32).sum();
        if let Some(ev) = &st.ev { for r in REACTIONS { g += 12 * ev[r.idx()].min(self.caps[r.idx()]) as i32; } }
        if self.delivered(st) {
            let stray = st.alive_atoms().filter(|(_, a)| !self.s0set.contains(&atom_hash(a))).count() as i32;
            return g + 200 - 8 * stray;
        }
        let comps = st.components();
        let mut best = vec![0.0f64; self.preps.len()];
        for c in &comps { for (b, m) in best.iter_mut().zip(self.comp_match(st, c)) { *b = b.max(m); } }
        for (i, b) in best.iter().enumerate() { if st.out_count[i] < self.want[i] { g += (4.0 * b) as i32; } }
        g
    }
    /// Would this bonded molecule fit inside a product, given what its elements can become?
    fn embeds(&self, st: &State, comp: &[u32]) -> bool {
        let a0 = st.atoms[comp[0] as usize];
        self.preps.iter().any(|p| p.rots.iter().any(|(cells, map)| cells.iter().any(|c| {
            let (ou, ov) = (c.u - a0.u, c.v - a0.v);
            comp.iter().all(|&s| { let x = st.atoms[s as usize]; map.get(&hex_key(x.u + ou, x.v + ov)).map_or(false, |e| can_become(self.an, x.el, e.el) && x.b & !e.b == 0 && x.t & !e.t == 0) })
        })))
    }
    /// States that cannot close the loop: too many reactions or reagents, out of reach, or a bond no product has.
    fn dead(&self, st: &State, act: u8, bonded: bool) -> bool {
        if st.out_count.iter().zip(&self.want).any(|(a, b)| a > b) { return true; }
        if st.next_id - 1 > self.max_spawn { return true; }
        if let Some(ev) = &st.ev { if REACTIONS.iter().any(|r| ev[r.idx()] > self.caps[r.idx()]) { return true; } }
        if act == b'r' && st.components().iter().any(|c| !c.iter().any(|&s| { let a = st.atoms[s as usize]; a.g > 0 || self.reach.contains(&hex_key(a.u, a.v)) })) { return true; }
        if bonded && !self.an.need(GlyphType::Disposal) {
            for &(u, v) in &self.bonders { if let Some(a) = st.at(u, v) { if !self.embeds(st, &st.component(a)) { return true; } } }
        }
        false
    }
    fn apply(&self, st: &State, arm: usize, act: u8) -> State {
        let mut n = st.clone();
        let mut ov = vec![b'O'; self.rt.arms.len()];
        ov[arm] = act;
        n.step(&self.rt, Some(&ov));
        n
    }
    /// Full-state key: the board plus what has been delivered.
    fn key(&self, st: &State) -> u64 { st.out_count.iter().fold(board_key(st), |h, &c| mix(h, c as u64)) }
    fn closes(&self, st: &State) -> bool { self.delivered(st) && board_key(st) == self.key0 }
}
#[inline]
fn atom_hash(a: &Atom) -> u64 { mix(mix(hex_key(a.u, a.v) as u64, a.el as u64), (a.b as u64) << 20 | a.t as u64) }

/// Novelty of a state within its landmark level: 1 = a new atom or arm fact, 2 = a new (arm, atom) pair.
fn novelty(seen: &mut FxHashSet<u64>, st: &State, level: i32) -> u8 {
    let lvl = (level as u64 + 1) << 40;
    let arms: Vec<u64> = st.arms.iter().enumerate().map(|(i, s)| mix(mix(mix(i as u64 + 1, s.rot as u64), s.len as u64), (s.track_idx as u64 + 1) << 1 | s.grabbing as u64) ^ lvl).collect();
    let mut w = 3;
    for (_, a) in st.alive_atoms() {
        let f = mix(atom_hash(a), (a.g > 0) as u64) ^ lvl;
        if seen.insert(f) { w = 1; }
        for &r in &arms { if seen.insert(mix(r, f)) && w > 2 { w = 2; } }
    }
    for &r in &arms { if seen.insert(r) { w = 1; } }
    w
}

struct Nd { parent: u32, arm: u8, act: u8, st: Option<State> }

/// BFWS(<w, #g>), pruning states of novelty above 2. Returns the plan and the number of states generated.
fn search(cx: &mut Ctx, budget: u64) -> (Option<Plan>, u64, i32) {
    let mut nodes = vec![Nd { parent: 0, arm: 0, act: 0, st: Some(cx.s0.clone()) }];
    let mut heap: BinaryHeap<(i64, u32)> = BinaryHeap::new();
    let mut seen: FxHashSet<u64> = FxHashSet::default();
    let mut nov: FxHashSet<u64> = FxHashSet::default();
    seen.insert(cx.key(&cx.s0));
    heap.push((0, 0));
    let (mut gen, mut top) = (0u64, 0);
    let n_arms = cx.rt.arms.len();
    while let Some((_, idx)) = heap.pop() {
        if gen >= budget { break; }
        let st = nodes[idx as usize].st.take().unwrap();
        for arm in 0..n_arms {
            for act in arm_acts(&cx.rt, &st, arm) {
                let n = cx.apply(&st, arm, act);
                gen += 1;
                if n.err.is_some() { continue; }
                let bonded = n.ev.as_ref().zip(st.ev.as_ref()).map_or(false, |(a, b)| a[GlyphType::Bonder.idx()] > b[GlyphType::Bonder.idx()] || a[GlyphType::Triplex.idx()] > b[GlyphType::Triplex.idx()]);
                if cx.dead(&n, act, bonded) { continue; }
                if cx.closes(&n) {
                    let mut plan = vec![(arm as u8, act)];
                    let mut i = idx as usize;
                    while i != 0 { plan.push((nodes[i].arm, nodes[i].act)); i = nodes[i].parent as usize; }
                    plan.reverse();
                    return (Some(plan), gen, top);
                }
                if !seen.insert(cx.key(&n)) { continue; }
                let level = cx.progress(&n);
                top = top.max(level);
                let w = novelty(&mut nov, &n, level);
                if w > 2 { continue; }
                // novelty first, then landmarks, then the shallowest state
                let rank = -(w as i64) * 1_000_000_000 + level as i64 * 100_000 - (n.cycle as i64).min(99_999);
                nodes.push(Nd { parent: idx, arm: arm as u8, act, st: Some(n) });
                heap.push((rank, nodes.len() as u32 - 1));
            }
        }
    }
    (None, gen, top)
}

/// Serialized width search (Lipovetzky & Geffner 2012): a breadth-first novelty search that commits to the first state
/// gaining a landmark and starts again from there. It forgets everything between stages, so plan length is limited
/// by `max_len` and not by memory, at the price of dead ends after a bad commitment.
fn staged(cx: &mut Ctx, rng: &mut Rng, stage_budget: u64, max_len: usize) -> (Option<Plan>, u64, i32) {
    let mut cur = cx.s0.clone();
    let mut level = cx.progress(&cur);
    let mut plan: Plan = vec![];
    let mut gen = 0u64;
    let n_arms = cx.rt.arms.len();
    let (mut commits, mut retries, mut top) = (vec![(cur.clone(), level, 0usize)], 8, level);
    while plan.len() < max_len {
        let mut nodes = vec![Nd { parent: 0, arm: 0, act: 0, st: Some(cur.clone()) }];
        let mut queue = VecDeque::from([0u32]);
        let (mut seen, mut nov): (FxHashSet<u64>, FxHashSet<u64>) = Default::default();
        seen.insert(cx.key(&cur));
        let path = |nodes: &[Nd], mut i: usize| { let mut v = vec![]; while i != 0 { v.push((nodes[i].arm, nodes[i].act)); i = nodes[i].parent as usize; } v.reverse(); v };
        let (mut spent, mut next) = (0u64, None);
        'stage: while let Some(idx) = queue.pop_front() {
            if spent >= stage_budget { break; }
            let st = nodes[idx as usize].st.take().unwrap();
            for arm in 0..n_arms {
                let mut acts = arm_acts(&cx.rt, &st, arm);
                rng.shuffle(&mut acts);
                for act in acts {
                    let n = cx.apply(&st, arm, act);
                    spent += 1;
                    if n.err.is_some() { continue; }
                    let bonded = n.ev.as_ref().zip(st.ev.as_ref()).map_or(false, |(a, b)| a[GlyphType::Bonder.idx()] > b[GlyphType::Bonder.idx()] || a[GlyphType::Triplex.idx()] > b[GlyphType::Triplex.idx()]);
                    if cx.dead(&n, act, bonded) { continue; }
                    if cx.closes(&n) {
                        plan.extend(path(&nodes, idx as usize));
                        plan.push((arm as u8, act));
                        return (Some(plan), gen + spent, top);
                    }
                    if !seen.insert(cx.key(&n)) { continue; }
                    let l = cx.progress(&n);
                    if l > level {
                        plan.extend(path(&nodes, idx as usize));
                        plan.push((arm as u8, act));
                        next = Some((n, l));
                        break 'stage;
                    }
                    if novelty(&mut nov, &n, 0) > 2 { continue; }
                    nodes.push(Nd { parent: idx, arm: arm as u8, act, st: Some(n) });
                    queue.push_back(nodes.len() as u32 - 1);
                }
            }
        }
        gen += spent;
        let Some((n, l)) = next else {
            // a commitment led nowhere: go back a few and take a different way
            if retries == 0 { return (None, gen, top); }
            retries -= 1;
            for _ in 0..rng.range(1, 3) { if commits.len() > 1 { commits.pop(); } }
            let c = commits.last().unwrap();
            cur = c.0.clone(); level = c.1; plan.truncate(c.2);
            continue;
        };
        commits.push((n.clone(), l, plan.len()));
        cur = n;
        level = l;
        top = top.max(l);
    }
    (None, gen, top)
}
/// Plan a layout in stages and schedule the plan; the working machine and the states generated.
pub fn staged_machine(p: &Puzzle, an: &Analysis, rng: &mut Rng, sol: &Solution, stage_budget: u64, max_len: usize) -> (Option<(Solution, Score)>, u64, i32, &'static str) {
    let Some(mut cx) = Ctx::new(p, an, sol) else { return (None, 0, 0, "no compile") };
    let (plan, gen, top) = staged(&mut cx, rng, stage_budget, max_len);
    let Some(mut plan) = plan else { return (None, gen, top, "stuck") };
    shorten(&cx, &mut plan, 6000, deadline(25.0));
    let Some((mut s, _)) = compress(p, sol, &plan, deadline(40.0)) else { return (None, gen, top, "plan does not run") };
    trim(&mut s);
    let sc = evaluate(p, &s, EvalOpts::default()).score;
    (sc.map(|c| (s, c)), gen, top, "ok")
}
/// A random spine layout for this puzzle.
pub fn random_spine(p: &Puzzle, an: &Analysis, rng: &mut Rng, stations: usize, wide: bool) -> Option<Solution> {
    let cands = shapes(an, stations, wide);
    if cands.is_empty() { return None; }
    let (_, sh) = choose(&cands, None, rng, None, None);
    let arms = make_arms(an, rng, sh, wide);
    spine_layout(p, an, rng, arms, if wide { 0.15 } else { 0.0 })
}
/// Layouts with three or more arms of mixed kinds, for puzzles' self-play tasks.
pub fn wide_spine(p: &Puzzle, an: &Analysis, rng: &mut Rng) -> Option<Solution> {
    let mut n = an.reagents_used.len() + p.products.len();
    for g in ALL_GLYPHS { if an.need(g) { n += g.cells().len().min(2); } }
    let cands: Vec<_> = shapes(an, n, true).into_iter().filter(|c| c.1.0 >= 3).collect();
    if cands.is_empty() { return None; }
    let (_, sh) = choose(&cands, None, rng, None, None);
    let arms = make_arms(an, rng, sh, true);
    spine_layout(p, an, rng, arms, 0.15)
}

/// Plan neighbourhood graph search (Nakhost & Müller 2010): expand breadth-first around every state of the
/// plan until `limit` states are known, then take the shortest path through that graph.
fn shorten(cx: &Ctx, plan: &mut Plan, limit: usize, end: std::time::Instant) {
    let mut st = cx.s0.clone();
    let k0 = cx.key(&st);
    let mut edges: FxHashMap<u64, Vec<(u64, u8, u8)>> = FxHashMap::default();
    let mut known: FxHashSet<u64> = FxHashSet::default();
    let mut front = vec![];
    known.insert(k0);
    let mut prev = k0;
    let mut path = vec![st.clone()];
    for &(a, c) in plan.iter() {
        st = cx.apply(&st, a as usize, c);
        if st.err.is_some() { return; }
        let k = cx.key(&st);
        edges.entry(prev).or_default().push((k, a, c));
        prev = k;
        known.insert(k);
        path.push(st.clone());
    }
    if !cx.closes(&st) { return; }
    let goal = prev;
    front.append(&mut path);
    while !front.is_empty() && known.len() < limit && std::time::Instant::now() < end {
        let mut next = vec![];
        for s in &front {
            let k = cx.key(s);
            let mut out = vec![];
            for arm in 0..cx.rt.arms.len() { for act in arm_acts(&cx.rt, s, arm) {
                let n = cx.apply(s, arm, act);
                if n.err.is_some() { continue; }
                let nk = cx.key(&n);
                out.push((nk, arm as u8, act));
                if known.insert(nk) { next.push(n); }
            }}
            edges.entry(k).or_default().extend(out);
            if known.len() >= limit { break; }
        }
        front = next;
    }
    // breadth-first over the known graph; the plan itself is in it, so this never gets longer
    let mut from: FxHashMap<u64, (u64, u8, u8)> = FxHashMap::default();
    let mut layer = vec![k0];
    while !from.contains_key(&goal) && !layer.is_empty() {
        let mut next = vec![];
        for &k in &layer {
            for &(nk, a, c) in edges.get(&k).map_or(&[][..], |e| &e[..]) {
                if nk != k0 && !from.contains_key(&nk) { from.insert(nk, (k, a, c)); next.push(nk); }
            }
        }
        layer = next;
    }
    let mut np = vec![];
    let mut k = goal;
    while k != k0 { let Some(&(pk, a, c)) = from.get(&k) else { return }; np.push((a, c)); k = pk; }
    np.reverse();
    if np.len() < plan.len() { *plan = np; }
}

// ---------------------------------------------------------------- tapes from a schedule
/// The tape of each arm when instruction k of the plan runs at cycle `at[k]`. `hold` keeps the period at the
/// whole loop (the arm that starts first ends on a do-nothing release); otherwise arms overlap freely.
fn tapes(plan: &Plan, at: &[u32], n_arms: usize, hold: bool) -> Vec<String> {
    let mut out: Vec<Vec<u8>> = vec![vec![]; n_arms];
    for (&(a, c), &t) in plan.iter().zip(at) { let o = &mut out[a as usize]; if o.len() < t as usize { o.resize(t as usize, b'O'); } o.push(c); }
    if hold {
        let last = at.iter().copied().max().unwrap_or(0) as usize;
        if let Some(o) = out.iter_mut().filter(|o| o.first().map_or(false, |&c| c != b'O')).min_by_key(|o| o.len()) { if o.len() <= last { o.resize(last, b'O'); o.push(b'r'); } }
    }
    out.into_iter().map(|o| String::from_utf8(o).unwrap()).collect()
}
fn with_tapes(sol: &Solution, t: Vec<String>) -> Solution { let mut s = sol.clone(); for (a, x) in s.arms.iter_mut().zip(t) { a.tape = x; } s }

/// Overlap the arms: slide the rest of one arm's work a cycle earlier wherever the simulator accepts it.
fn compress(p: &Puzzle, sol: &Solution, plan: &Plan, end: std::time::Instant) -> Option<(Solution, Score)> {
    let n = sol.arms.len();
    let mut at: Vec<u32> = (0..plan.len() as u32).collect();
    let run = |at: &[u32], hold: bool| { let s = with_tapes(sol, tapes(plan, at, n, hold)); let sc = evaluate(p, &s, EvalOpts::default()).score; sc.map(|c| (s, c)) };
    let held = run(&at, true);
    if n == 1 { return held; }
    let free = run(&at, false);
    let mut best = match (held, free) { (Some(a), Some(b)) => Some(if b.1.sum < a.1.sum { b } else { a }), (a, b) => a.or(b) };
    let mut pad = best.as_ref().map_or(true, |b| b.0.arms.iter().map(|a| a.tape.len()).max().unwrap_or(0) >= plan.len());
    let mut improved = true;
    while improved && std::time::Instant::now() < end {
        improved = false;
        for a in 0..n {
            let idx: Vec<usize> = (0..plan.len()).filter(|&k| plan[k].0 as usize == a).collect();
            for (j, &k) in idx.iter().enumerate() {
                let floor = if j == 0 { 0 } else { at[idx[j - 1]] + 1 };
                if at[k] <= floor { continue; }
                let mut c = at.clone();
                for &m in &idx[j..] { c[m] -= 1; }
                if let Some((s, sc)) = run(&c, pad).or_else(|| run(&c, !pad)) {
                    if best.as_ref().map_or(true, |b| sc.sum <= b.1.sum) {
                        pad = s.arms.iter().map(|a| a.tape.len()).max().unwrap_or(0) >= plan.len();
                        if best.as_ref().map_or(true, |b| sc.sum < b.1.sum) { improved = true; }
                        best = Some((s, sc)); at = c;
                    }
                }
                if std::time::Instant::now() >= end { return best; }
            }
        }
    }
    best
}

/// Cut track the arm never uses and arms that do nothing.
fn trim(sol: &mut Solution) {
    sol.arms.retain(|a| !a.tape.is_empty());
    for a in &mut sol.arms {
        let Some(t) = &mut a.track else { continue };
        let i0 = t.hexes.iter().position(|&h| h == (a.u, a.v)).unwrap_or(0) as i32;
        let (mut i, mut lo, mut hi) = (i0, i0, i0);
        for c in a.tape.bytes() { if c == b'g' { i += 1; } else if c == b't' { i -= 1; } lo = lo.min(i); hi = hi.max(i); }
        t.hexes = t.hexes[lo as usize..=hi as usize].to_vec();
        if t.hexes.len() < 2 { a.track = None; }
    }
}

// ---------------------------------------------------------------- layouts
/// (arms, track hexes, arm length, piston?)
type Shape = (usize, usize, i32, bool);
fn shape_code(s: &Shape) -> String { format!("{}:{}:{}:{}", s.0, s.1, s.2, s.3) }
fn shapes(an: &Analysis, stations: usize, wide: bool) -> Vec<(String, Shape)> {
    let piston = an.arm_types.contains(&ArmType::Piston);
    let simple = an.arm_types.iter().any(|a| !a.piston());
    let mut v: Vec<Shape> = vec![];
    if simple { for len in [1, 2] { v.push((1, 0, len, false)); v.push((2, 0, len, false)); v.push((3, 0, len, false)); } }
    if simple && wide { v.push((4, 0, 1, false)); v.push((5, 0, 1, false)); v.push((4, 0, 2, false)); }
    if piston { v.push((1, 0, 1, true)); v.push((2, 0, 1, true)); }
    if an.allowed_track && simple {
        for n in [2, 3, 4, 5, 6, 8] { v.push((1, n, 1, false)); }
        for n in [2, 3, 4, 6] { v.push((2, n, 1, false)); }
        v.push((1, 4, 2, false));
        if wide { for n in [2, 3] { v.push((3, n, 1, false)); v.push((4, n, 1, false)); } }
    }
    if an.allowed_track && piston { for n in [2, 4] { v.push((1, n, 1, true)); } }
    if stations > 6 && v.len() > 1 { v.retain(|s| s.0 > 1 || s.1 > 0 || s.3); }
    v.into_iter().map(|s| (shape_code(&s), s)).collect()
}
fn make_arms(an: &Analysis, rng: &mut Rng, (n, tr, len, piston): Shape, mixed: bool) -> Vec<ArmPart> {
    // records mix arm kinds: hex arms as hubs, single grippers for the rest, pistons rarely
    let weighted: Vec<(ArmType, f64)> = [(ArmType::Arm1, 5.0), (ArmType::Arm6, 3.0), (ArmType::Arm3, 1.5), (ArmType::Arm2, 1.5)].into_iter().filter(|x| an.arm_types.contains(&x.0)).collect();
    let mixed = mixed && !piston && !weighted.is_empty();
    let kinds: Vec<ArmType> = (0..n).map(|_| if mixed { rng.weighted(&weighted) } else { ArmType::Arm1 }).collect();
    let kind = if piston { ArmType::Piston } else { an.arm_types.iter().copied().find(|a| *a == ArmType::Arm1).or(an.arm_types.iter().copied().find(|a| !a.piston())).unwrap_or(ArmType::Arm1) };
    let arm = |i: i32, u: i32, v: i32, d: (i32, i32)| ArmPart { kind: if mixed { kinds[i as usize] } else { kind }, u, v, rot: 0, len, start: 0, tape: String::new(), track: if tr > 0 { Some(Track { hexes: (0..tr as i32).map(|i| (u + d.0 * i, v + d.1 * i)).collect() }) } else { None } };
    let d = if tr > 0 { DIRS[0] } else { (0, 0) };
    // arms in a row whose reach shares hexes: parallel tracks two rows apart, or hubs two arm lengths apart
    let step = if tr > 0 { DIRS[1] } else { *rng.pick(&DIRS) };
    (0..n as i32).map(|i| arm(i, step.0 * i * 2 * len, step.1 * i * 2 * len, d)).collect()
}
/// Which cells of a glyph must be reachable for it to work with loose atoms.
fn work_cells(g: GlyphType) -> &'static [usize] {
    use GlyphType::*;
    match g { Calc | Disposal => &[0], Multi => &[0, 1], Triplex | Purif | Divide | Prolif => &[0, 1, 2], Anim => &[0, 1, 2, 3], Disp | Unif => &[0, 1, 2, 3, 4], _ => &[0, 1] }
}
/// Place a part with a cell on a reachable hex; `need` cells must be reachable (falls back to any one).
fn place(rng: &mut Rng, cells: &[(i32, i32)], need: &[usize], anchors: &[(i32, i32)], set: &FxHashSet<u32>, occ: &mut FxHashSet<u32>) -> Option<(i32, i32, i32)> {
    for attempt in 0..120 {
        let rot = rng.int(6) as i32;
        let rc = cells_at(cells, 0, 0, rot);
        let a = *rng.pick(anchors);
        let c = if attempt < 80 && !need.is_empty() { need[rng.int(need.len())] } else { rng.int(rc.len()) };
        let (u, v) = (a.0 - rc[c].0, a.1 - rc[c].1);
        let abs = cells_at(cells, u, v, rot);
        if abs.iter().any(|&(x, y)| occ.contains(&hex_key(x, y))) { continue; }
        if attempt < 80 && need.iter().any(|&i| !set.contains(&hex_key(abs[i].0, abs[i].1))) { continue; }
        for (x, y) in abs { occ.insert(hex_key(x, y)); }
        return Some((u, v, rot));
    }
    None
}
/// A wheel with one atom on the source cell of `glyph` and the rest of its ring clear of everything placed so far.
pub(super) fn mount_wheel(sol: &mut Solution, occ: &mut FxHashSet<u32>, rng: &mut Rng, kind: ArmType, glyph: GlyphType) -> Option<()> {
    let g = sol.glyphs.iter().find(|g| g.kind == glyph)?;
    let src = cells_at(glyph.cells(), g.u, g.v, g.rot)[0];
    let mut dirs = DIRS.to_vec();
    rng.shuffle(&mut dirs);
    for d in dirs {
        let (u, v) = (src.0 - d.0, src.1 - d.1);
        let ring: Vec<(i32, i32)> = DIRS.iter().map(|x| (u + x.0, v + x.1)).filter(|&h| h != src).collect();
        if occ.contains(&hex_key(u, v)) || ring.iter().any(|h| occ.contains(&hex_key(h.0, h.1))) { continue; }
        occ.insert(hex_key(u, v));
        for h in ring { occ.insert(hex_key(h.0, h.1)); }
        sol.arms.push(ArmPart { kind, u, v, rot: 0, len: 1, start: 0, tape: String::new(), track: None });
        return Some(());
    }
    None
}
/// Stations around the arms: the awkward parts first, so glyphs get both cells on reachable hexes.
fn spine_layout(p: &Puzzle, an: &Analysis, rng: &mut Rng, arms: Vec<ArmPart>, spare: f64) -> Option<Solution> {
    let mut sol = Solution { arms, ..Default::default() };
    let mut anchors = vec![]; let mut set: FxHashSet<u32> = FxHashSet::default();
    for a in &sol.arms { for h in reach_list(a) { if set.insert(hex_key(h.0, h.1)) { anchors.push(h); } } }
    let mut occ: FxHashSet<u32> = FxHashSet::default();
    for a in &sol.arms { occ.insert(hex_key(a.u, a.v)); if let Some(t) = &a.track { for &(u, v) in &t.hexes { occ.insert(hex_key(u, v)); } } }
    for a in &sol.arms { for &(u, v) in a.track.as_ref().map_or(&vec![][..], |t| &t.hexes[..]) { set.remove(&hex_key(u, v)); } }
    anchors.retain(|h| set.contains(&hex_key(h.0, h.1)));
    if anchors.is_empty() { return None; }
    let mut gl = glyph_list(rng, an, 0.25);
    // a second copy of a station lets arms take turns on the slowest step
    for g in gl.clone() { if rng.chance(spare) { gl.push(g); } }
    gl.sort_by_key(|g| std::cmp::Reverse(g.cells().len()));
    for g in gl {
        let pos = place(rng, g.cells(), work_cells(g), &anchors, &set, &mut occ)?;
        sol.glyphs.push(GlyphPart { kind: g, u: pos.0, v: pos.1, rot: pos.2 });
    }
    if an.wheel && an.need(GlyphType::Dup) { mount_wheel(&mut sol, &mut occ, rng, ArmType::Wheel, GlyphType::Dup)?; }
    if an.ravari && an.need(GlyphType::Prolif) { mount_wheel(&mut sol, &mut occ, rng, ArmType::Ravari, GlyphType::Prolif)?; }
    let cells = |m: &Molecule| -> Vec<(i32, i32)> { m.atoms.iter().map(|a| (a.u, a.v)).collect() };
    for i in 0..p.products.len() {
        let (u, v, rot) = place(rng, &cells(&p.products[i]), &[], &anchors, &set, &mut occ)?;
        sol.outputs.push(IoPart { idx: i, u, v, rot });
    }
    for &i in &an.reagents_used {
        let (u, v, rot) = place(rng, &cells(&p.reagents[i]), &[], &anchors, &set, &mut occ)?;
        sol.inputs.push(IoPart { idx: i, u, v, rot });
    }
    Some(sol)
}
/// Destroy and repair: move one part, or try one with both working cells in reach again.
fn repair(p: &Puzzle, rng: &mut Rng, src: &Solution) -> Option<Solution> {
    let mut sol = src.clone();
    for a in &mut sol.arms { a.tape.clear(); }
    for _ in 0..rng.range(1, 2) {
        let parts = all_parts(&sol); let pr = *rng.pick(&parts);
        let mut occ = occupied_by(p, &sol, Some(pr));
        let mut anchors = vec![]; let mut set: FxHashSet<u32> = FxHashSet::default();
        for a in &sol.arms { for h in reach_list(a) { if set.insert(hex_key(h.0, h.1)) { anchors.push(h); } } }
        let need: &[usize] = if let PartRef::Glyph(i) = pr { work_cells(sol.glyphs[i].kind) } else { &[] };
        let pos = place(rng, &part_cells(p, &sol, pr), need, &anchors, &set, &mut occ)?;
        set_pose(&mut sol, pr, pos);
    }
    Some(sol)
}

// ---------------------------------------------------------------- the solver
pub struct Width {
    pub base: Base,
    pub pool: Vec<(Solution, Score)>,
    /// v2: mixed arm kinds, up to 5 arms, spare stations
    wide: bool,
    pol: Policy,
    budget: u64,
    fails: u32,
    polisher: Polisher,
    polished: FxHashSet<u32>,
    layouts: u64, plans: u64, generated: u64, top: i32,
}
impl Width {
    pub fn new(p: &Puzzle, seed: u32, wide: bool) -> Width {
        Width { base: Base::new(p, seed), pool: vec![], wide, pol: Policy::default(), budget: 3000 + 1000 * p.products.iter().map(|m| m.atoms.len() as u64).sum::<u64>(), fails: 0, polisher: Polisher::new(), polished: Default::default(), layouts: 0, plans: 0, generated: 0, top: 0 }
    }
    fn stations(&self) -> usize {
        let an = &self.base.an;
        let mut n = an.reagents_used.len() + self.base.p.products.len();
        for g in ALL_GLYPHS { if an.need(g) { n += g.cells().len().min(2); } }
        n
    }
    fn work(&mut self) {
        // refine: descend on a new best solution, a share of the time
        if !self.polisher.done {
            let end = deadline(15.0);
            if let Some((s, sc)) = self.polisher.run(&self.base.p, &self.base.an, end) { self.base.evals += self.polisher.evals; self.polisher.evals = 0; self.base.record(&s, sc, "descent"); }
            if !self.base.rng.chance(0.3) { return; }
        }
        let mut seq = vec![];
        let (lay, fresh) = if !self.pool.is_empty() && self.base.rng.chance(0.5) {
            let k = self.base.rng.int(self.pool.len().min(4));
            let src = self.pool[k].0.clone();
            (repair(&self.base.p, &mut self.base.rng, &src), false)
        } else {
            let cands = shapes(&self.base.an, self.stations(), self.wide);
            if cands.is_empty() { return; }
            let (_, sh) = choose(&cands, Some(&self.pol), &mut self.base.rng, Some(&mut seq), None);
            let arms = make_arms(&self.base.an, &mut self.base.rng, sh, self.wide);
            (spine_layout(&self.base.p, &self.base.an, &mut self.base.rng, arms, if self.wide { 0.15 } else { 0.0 }), true)
        };
        self.layouts += 1;
        let Some(sol) = lay else { return };
        let an = self.base.an.clone();
        let Some(mut cx) = Ctx::new(&self.base.p, &an, &sol) else { return };
        let (plan, gen, top) = search(&mut cx, self.budget);
        self.generated += gen; self.base.evals += gen; self.top = self.top.max(top);
        let Some(mut plan) = plan else {
            self.fails += 1;
            if self.fails > 24 && self.budget < 400_000 { self.budget = self.budget * 3 / 2; self.fails = 0; }
            return;
        };
        self.fails = 0; self.plans += 1;
        shorten(&cx, &mut plan, 6000, deadline(25.0));
        let Some(mut res) = self.finish(&sol, &plan) else { return };
        // close to the best: worth a wider look around this plan, and for one arm a bounded A* on the same layout
        let best = self.base.best.as_ref().map_or(u32::MAX, |b| b.score.sum);
        if (res.1.sum as f64) < best as f64 * 1.05 {
            shorten(&cx, &mut plan, 40000, deadline(60.0));
            if sol.arms.len() == 1 && plan.len() > 2 {
                let w = *self.base.rng.pick(&[1.2, 1.6, 2.4]);
                let (tape, exp) = plan_cycle(&self.base.p, &sol, 6000, w, plan.len() as u32 - 1);
                self.generated += exp;
                if let Some(t) = tape { plan = t.bytes().map(|c| (0, c)).collect(); }
            }
            if let Some(r) = self.finish(&sol, &plan) { if r.1.sum < res.1.sum { res = r; } }
        }
        let (s, sc) = res;
        let improved = self.base.record(&s, sc, "width");
        if fresh && (improved || self.pool.len() < 4) { self.pol = adapt(&self.pol, &seq, if improved { 0.6 } else { 0.2 }); }
        if !self.pool.iter().any(|x| x.0 == s) {
            self.pool.push((s.clone(), sc));
            self.pool.sort_by_key(|x| x.1.sum);
            self.pool.truncate(8);
        }
        if improved && self.polished.insert(sc.sum) { self.polisher.reset(&self.base.p, &an, &s, sc); }
    }
    /// Schedule a plan on its layout, then cut what the machine does not use.
    fn finish(&mut self, sol: &Solution, plan: &Plan) -> Option<(Solution, Score)> {
        let (mut s, _) = compress(&self.base.p, sol, plan, deadline(40.0))?;
        trim(&mut s);
        let mut sc = self.base.eval(&s).score?;
        for i in (0..s.glyphs.len()).rev() {
            let mut t = s.clone(); t.glyphs.remove(i);
            if let Some(s2) = self.base.eval(&t).score { if s2.sum < sc.sum { s = t; sc = s2; } }
        }
        Some((s, sc))
    }
}
impl Solver for Width {
    fn iterate(&mut self, ms: f64) { crate::slice_loop!(self, ms, self.work()); }
    fn base(&self) -> &Base { &self.base }
    fn base_mut(&mut self) -> &mut Base { &mut self.base }
    fn adopt(&mut self, saved: &Saved) -> Option<(Solution, Score)> {
        let r = self.base.adopt(saved)?;
        self.pool.push(r.clone());
        Some(r)
    }
    fn progress(&self) -> serde_json::Value {
        serde_json::json!({ "evals": self.base.evals, "layouts": self.layouts, "plans": self.plans, "generated": self.generated, "budget": self.budget, "top": self.top })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A reshape needs the unbonder, which lowers the partial match, so the planner's A* does not get there.
    #[test]
    fn solves_a_reshape_and_the_simulator_agrees() {
        let list = crate::gen::generate_puzzles(7, 24);
        let p = list.iter().find(|p| p.title.as_deref() == Some("Reshape")).unwrap();
        let mut w = Width::new(p, 12345, false);
        for _ in 0..200 { w.iterate(50.0); if w.base.best.is_some() { break; } }
        let b = w.base.best.as_ref().expect("no solution in 10 s");
        assert_eq!(evaluate(p, &b.sol, EvalOpts::default()).score.map(|s| s.sum), Some(b.score.sum));
    }
    #[test]
    fn held_tapes_keep_the_whole_loop_as_period() {
        let plan: Plan = vec![(0, b'f'), (0, b'r'), (1, b'f'), (1, b'r')];
        let t = tapes(&plan, &[0, 1, 2, 3], 2, true);
        assert_eq!(t, vec!["frOr".to_string(), "OOfr".to_string()]);
        assert_eq!(tapes(&plan, &[0, 1, 2, 3], 2, false)[0], "fr");
    }
}
