//! Planner: hub layouts (uniform / learned / with tracks) + weighted A* for the shortest program that
//! makes every product once and returns the board to its start state (a cyclic, steady-state program).

use super::layout::*;
use super::width::{random_spine, staged_machine};
use super::*;
use crate::geom::*;
use crate::sim::*;
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::hash::Hasher;

// ---------------------------------------------------------------- cyclic-program search context
pub fn board_key(st: &State) -> u64 {
    let mut parts: Vec<u64> = st.alive_atoms().map(|(_, a)| {
        (hex_key(a.u, a.v) as u64) << 32 | (a.el as u64) << 26 | (a.b as u64) << 20 | ((a.t & 0x7FFFF) as u64) << 1 | (a.g > 0) as u64
    }).collect();
    parts.sort_unstable();
    let mut h = FxHasher::default();
    for s in &st.arms { h.write_i32(s.u); h.write_i32(s.v); h.write_i32(mod6(s.rot)); h.write_i32(s.len); h.write_u8(s.grabbing as u8); }
    for x in parts { h.write_u64(x); }
    h.finish()
}

pub struct CycleCtx {
    pub rt: Runtime,
    pub s0: State,
    pub key0: u64,
    s0set: FxHashSet<u64>,
    pub full: u32,
    pub n_out: usize,
    preps: Vec<Prep>,
}
impl CycleCtx {
    pub fn new(p: &Puzzle, sol: &Solution) -> Option<CycleCtx> {
        let rt = compile(p, sol, CompileOpts { allow_empty: true, partial: false }).ok()?;
        let s0 = State::new(&rt, false, false);
        let key0 = board_key(&s0);
        let s0set = s0.alive_atoms().map(|(_, a)| atom_code(a.u, a.v, a.el, a.b, a.t)).collect();
        let n_out = rt.outputs.len();
        let preps = rt.outputs.iter().map(|o| prep_product(&p.products[o.idx])).collect();
        Some(CycleCtx { full: (1u32 << n_out) - 1, n_out, preps, rt, s0, key0, s0set })
    }
    pub fn mask(&self, st: &State) -> u32 { (0..self.n_out).filter(|&i| st.out_count[i] > 0).fold(0, |m, i| m | 1 << i) }
    pub fn heur(&self, st: &State, mask: u32) -> f64 {
        let arm = &self.rt.arms[0];
        if mask == self.full {
            let s = &st.arms[0];
            let r = mod6(s.rot - arm.rot);
            let stray = st.alive_atoms().filter(|(_, a)| !self.s0set.contains(&atom_code(a.u, a.v, a.el, a.b, a.t))).count();
            return (r.min(6 - r) + (s.len - arm.len).abs() + (s.track_idx - arm.track_idx).abs() + s.grabbing as i32) as f64 + 2.0 * stray as f64;
        }
        let comps = st.components();
        let mut h = 0.0;
        for i in 0..self.n_out {
            if mask & (1 << i) != 0 { continue; }
            let best = comps.iter().map(|c| match_component(st, c, &self.preps[i])).fold(0.0, f64::max);
            h += (self.preps[i].size as f64 - best) * 2.5 + 2.0;
        }
        h
    }
    pub fn acts(&self, st: &State) -> Vec<u8> { arm_acts(&self.rt, st, 0) }
    pub fn apply(&self, st: &State, act: u8) -> State {
        let mut n = st.search_clone();
        let mut ov = vec![b'O'; self.rt.arms.len()];
        ov[0] = act;
        n.step(&self.rt, Some(&ov));
        n
    }
}
/// Instructions worth trying for arm `i`: grab only over an atom, pivot only a molecule or with several grippers.
pub fn arm_acts(rt: &Runtime, st: &State, i: usize) -> Vec<u8> {
    let arm = &rt.arms[i];
    let s = &st.arms[i];
    let mut out = vec![b'a', b'd'];
    if arm.kind == crate::chem::ArmType::Wheel {
    } else if !s.grabbing {
        if (0..arm.grips.len()).any(|gi| { let (u, v) = State::grip_pos(arm, s, gi); st.at(u, v).is_some() }) { out.push(b'f'); }
    } else {
        out.push(b'r');
        if s.held.iter().any(|&h| h != NO_ATOM && (st.atoms[h as usize].b != 0 || st.atoms[h as usize].t != 0 || arm.grips.len() > 1)) { out.push(b'q'); out.push(b'e'); }
    }
    if arm.piston { if s.len < 3 { out.push(b'w'); } if s.len > 1 { out.push(b's'); } }
    if let Some(t) = &arm.track {
        let n = t.hexes.len() as i32;
        if t.looped || s.track_idx < n - 1 { out.push(b'g'); }
        if t.looped || s.track_idx > 0 { out.push(b't'); }
    }
    out
}
#[inline]
fn atom_code(u: i32, v: i32, el: u8, b: u8, t: u32) -> u64 { (hex_key(u, v) as u64) << 32 | (el as u64) << 26 | (b as u64) << 20 | (t & 0x7FFFF) as u64 }

struct Node { f: f64, g: u32, st: State, path: Vec<u8> }
impl PartialEq for Node { fn eq(&self, o: &Self) -> bool { self.f == o.f } }
impl Eq for Node {}
impl PartialOrd for Node { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) } }
impl Ord for Node { fn cmp(&self, o: &Self) -> Ordering { o.f.total_cmp(&self.f) } } // min-heap on f

/// Weighted A*; returns the cyclic tape (if found) and the number of expansions.
pub fn plan_cycle(p: &Puzzle, sol: &Solution, budget: u64, w: f64, max_depth: u32) -> (Option<String>, u64) {
    let Some(ctx) = CycleCtx::new(p, sol) else { return (None, 0) };
    let mut heap = BinaryHeap::new();
    let mut seen: FxHashMap<u64, u32> = FxHashMap::default();
    seen.insert(ctx.key0 ^ 0x9E37_79B9_7F4A_7C15, 0);
    heap.push(Node { f: 0.0, g: 0, st: ctx.s0.clone(), path: vec![] });
    let mut exp = 0u64;
    while let Some(node) = heap.pop() {
        if exp >= budget { break; }
        exp += 1;
        if node.g >= max_depth { continue; }
        for act in ctx.acts(&node.st) {
            let st = ctx.apply(&node.st, act);
            if st.err.is_some() { continue; }
            let mask = ctx.mask(&st);
            let k = board_key(&st);
            if mask == ctx.full && k == ctx.key0 {
                let mut path = node.path.clone(); path.push(act);
                return (Some(String::from_utf8(path).unwrap()), exp);
            }
            let fk = k ^ (mask as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let g = node.g + 1;
            if let Some(&prev) = seen.get(&fk) { if prev <= g { continue; } }
            seen.insert(fk, g);
            let h = ctx.heur(&st, mask);
            let mut path = node.path.clone(); path.push(act);
            heap.push(Node { f: g as f64 + w * h, g, st, path });
        }
    }
    (None, exp)
}

// ---------------------------------------------------------------- the solver
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Version { V1, V2, V3, V4 }

pub struct Planner {
    pub base: Base,
    pub pool: Vec<(Solution, Score)>,
    budget: u64,
    fails: u32,
    pub lpol: Policy,
    learned: bool,
    tracks: bool,
    max_depth: u32,
    track_p: f64,
    /// v4: plan in stages on spine layouts part of the time, for programs too long for A*
    staged: bool,
    stations: usize,
    stage_budget: u64,
    top: i32,
    why: FxHashMap<&'static str, u64>,
    layouts: u64, plans: u64, expansions: u64, learned_n: u64, policy_updates: u64,
}
impl Planner {
    pub fn new(p: &Puzzle, seed: u32, v: Version) -> Planner {
        let base = Base::new(p, seed);
        let mut pl = Planner { base, pool: vec![], budget: 1500, fails: 0, lpol: Policy::default(), learned: v != Version::V1, tracks: matches!(v, Version::V3 | Version::V4), max_depth: if v == Version::V1 || v == Version::V2 { 44 } else { 64 }, track_p: 0.6, staged: v == Version::V4, stations: 0, stage_budget: 2000, top: 0, why: Default::default(), layouts: 0, plans: 0, expansions: 0, learned_n: 0, policy_updates: 0 };
        if pl.tracks {
            // stations the recipe needs; one ring around one arm holds 6
            let an = &pl.base.an;
            let mut n = an.reagents_used.len() + p.products.len();
            for g in ALL_GLYPHS { if an.need(g) { n += g.cells().len().min(2); } }
            pl.stations = n;
            pl.track_p = if n > 6 { 0.6 } else { 0.12 };
            if n <= 6 { pl.lpol.insert("T:0".into(), 2.0); } else { pl.lpol.insert("T:2".into(), 0.6); pl.lpol.insert("T:3".into(), 0.6); }
        }
        pl
    }
    fn perturb(&mut self, src: &Solution) -> Option<Solution> {
        let (p, an, rng) = (&self.base.p, &self.base.an, &mut self.base.rng);
        let mut sol = src.clone();
        sol.arms[0].tape.clear();
        let r = rng.next_f64();
        if r < 0.55 {
            let parts = all_parts(&sol); let pr = *rng.pick(&parts);
            let mut occ = occupied_by(p, &sol, Some(pr));
            let anchors = reach_list(&sol.arms[0]);
            let pos = place_anchored(rng, &part_cells(p, &sol, pr), &anchors, &mut occ, 40, None, false)?;
            set_pose(&mut sol, pr, pos);
            return Some(sol);
        } else if r < 0.75 {
            let parts = all_parts(&sol); let pr = *rng.pick(&parts);
            let (u, v, rot) = part_pose(&sol, pr);
            let nrot = mod6(rot + if rng.chance(0.5) { 1 } else { -1 });
            let occ = occupied_by(p, &sol, Some(pr));
            if cells_at(&part_cells(p, &sol, pr), u, v, nrot).iter().any(|&(x, y)| occ.contains(&hex_key(x, y))) { return None; }
            set_pose(&mut sol, pr, (u, v, nrot));
            return Some(sol);
        }
        let a = &sol.arms[0];
        let len = if rng.chance(0.5) { a.len } else { 0 };
        hub_layout(p, an, rng, Some(a.kind), len, a.track.as_ref().map_or(0, |t| t.hexes.len()))
    }
    fn work_staged(&mut self) {
        self.layouts += 1;
        let (p, an) = (self.base.p.clone(), self.base.an.clone());
        let sol = if self.base.rng.chance(0.5) { random_spine(&p, &an, &mut self.base.rng, self.stations, true) } else { hub_layout(&p, &an, &mut self.base.rng, None, 0, 0) };
        let Some(sol) = sol else { return };
        let (found, gen, top, why) = staged_machine(&p, &an, &mut self.base.rng, &sol, self.stage_budget, 600);
        self.top = self.top.max(top);
        *self.why.entry(why).or_insert(0) += 1;
        self.expansions += gen;
        self.base.evals += gen;
        let Some((s, _)) = found else {
            self.fails += 1;
            if self.fails > 30 && self.stage_budget < 200_000 { self.stage_budget = self.stage_budget * 3 / 2; self.fails = 0; }
            return;
        };
        self.fails = 0; self.plans += 1;
        self.consider(s);
    }
    fn work(&mut self) {
        if self.staged && self.base.rng.chance(if self.base.best.is_none() { 0.8 } else { 0.3 }) { return self.work_staged(); }
        let mut seq: Vec<Decision> = vec![];
        let mut used_seq = false;
        let r = self.base.rng.next_f64();
        let sol = if !self.pool.is_empty() && r < 0.35 {
            let k = (self.base.rng.int(self.pool.len().min(4))).min(self.pool.len() - 1);
            let src = self.pool[k].0.clone();
            self.perturb(&src)
        } else if r < 0.75 && self.learned {
            used_seq = true; self.learned_n += 1;
            sample_hub_layout(&self.base.p, &self.base.an, &mut self.base.rng, Some(&self.lpol), Some(&mut seq), None, self.tracks)
        } else {
            let tn = if self.tracks && self.base.rng.chance(self.track_p) { self.base.rng.range(2, 4) as usize } else { 0 };
            hub_layout(&self.base.p, &self.base.an, &mut self.base.rng, None, 0, tn)
        };
        self.layouts += 1;
        let Some(mut sol) = sol else { return };
        let w = *self.base.rng.pick(&[1.2, 1.6, 2.4]);
        let (tape, exp) = plan_cycle(&self.base.p, &sol, self.budget, w, self.max_depth);
        self.expansions += exp;
        let Some(tape) = tape else {
            self.fails += 1;
            if self.fails > 30 && self.budget < 40000 { self.budget = (self.budget as f64 * 1.6) as u64; self.fails = 0; }
            return;
        };
        self.fails = 0; self.plans += 1;
        sol.arms[0].tape = tape;
        let prev = self.base.best.as_ref().map_or(u32::MAX, |b| b.score.sum);
        if let Some(sc) = self.consider(sol) {
            if used_seq && (sc.sum as f64) <= prev as f64 * 1.08 {
                self.lpol = adapt(&self.lpol, &seq, if sc.sum < prev { 1.0 } else { 0.4 });
                self.policy_updates += 1;
            }
        }
    }
    /// Evaluate a planned solution, prune glyphs it does not need, keep it in the pool.
    pub fn consider(&mut self, mut sol: Solution) -> Option<Score> {
        let ev = self.base.eval(&sol);
        let mut score = ev.score?;
        for i in (0..sol.glyphs.len()).rev() {
            let mut t = sol.clone(); t.glyphs.remove(i);
            if let Some(s2) = self.base.eval(&t).score { if s2.sum < score.sum { sol = t; score = s2; } }
        }
        if sol.arms.len() == 1 && !self.pool.iter().any(|(s, sc)| sc.sum == score.sum && *s == sol) {
            self.pool.push((sol.clone(), score));
            self.pool.sort_by_key(|x| x.1.sum);
            self.pool.truncate(16);
        }
        self.base.record(&sol, score, "planner");
        Some(score)
    }
}
impl Solver for Planner {
    fn iterate(&mut self, ms: f64) { crate::slice_loop!(self, ms, self.work()); }
    fn base(&self) -> &Base { &self.base }
    fn base_mut(&mut self) -> &mut Base { &mut self.base }
    fn adopt(&mut self, saved: &Saved) -> Option<(Solution, Score)> {
        let r = self.base.adopt(saved)?;
        if r.0.arms.len() == 1 { self.pool.push(r.clone()); self.pool.sort_by_key(|x| x.1.sum); }
        Some(r)
    }
    fn progress(&self) -> serde_json::Value {
        serde_json::json!({ "evals": self.base.evals, "layouts": self.layouts, "plans": self.plans, "expansions": self.expansions, "budget": self.budget, "learned": self.learned_n, "policyUpdates": self.policy_updates, "stageBudget": self.stage_budget, "top": self.top, "staged": self.why })
    }
}
