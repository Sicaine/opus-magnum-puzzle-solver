//! Evolution v1 (steady-state GA) and v2 (islands, adaptive mutation, station-aware route tapes,
//! tracks, reaction-progress fitness, memetic descent), plus the neighbourhood-descent Polisher.

use super::layout::*;
use super::*;
use crate::geom::*;
use crate::sim::*;
use std::time::Instant;

// ---------------------------------------------------------------- neighbourhood descent
pub fn neighbourhood(p: &Puzzle, an: &Analysis, sol: &Solution) -> Vec<Solution> {
    let mut out = vec![];
    let types = if an.arm_types.is_empty() { vec![ArmType::Arm1] } else { an.arm_types.clone() };
    for ai in 0..sol.arms.len() {
        let t: Vec<u8> = sol.arms[ai].tape.bytes().collect();
        let set_tape = |nt: Vec<u8>| { let mut c = sol.clone(); c.arms[ai].tape = String::from_utf8(nt).unwrap(); c };
        for i in 0..t.len() { let mut n = t.clone(); n.remove(i); if !n.is_empty() { out.push(set_tape(n)); } }
        for i in 0..t.len().saturating_sub(1) { if t[i] == t[i + 1] { continue; } let mut n = t.clone(); n.swap(i, i + 1); out.push(set_tape(n)); }
        for i in 0..t.len().saturating_sub(1) {
            let pair = [t[i], t[i + 1]];
            if [b"ad", b"da", b"qe", b"eq"].iter().any(|x| **x == pair) { let mut n = t.clone(); n.drain(i..i + 2); if !n.is_empty() { out.push(set_tape(n)); } }
        }
        { let mut n = t.clone(); if n.last() == Some(&b'X') { n.pop(); } else { n.push(b'X'); } if !n.is_empty() { out.push(set_tape(n)); } }
        for &ty in &types {
            if ty == sol.arms[ai].kind { continue; }
            let mut c = sol.clone(); c.arms[ai].kind = ty;
            if !ty.piston() { c.arms[ai].tape = c.arms[ai].tape.replace(['w', 's'], ""); if c.arms[ai].tape.is_empty() { c.arms[ai].tape = "a".into(); } }
            out.push(c);
        }
        for dl in [-1, 1] { let l = sol.arms[ai].len + dl; if (1..=3).contains(&l) { let mut c = sol.clone(); c.arms[ai].len = l; out.push(c); } }
        if sol.arms.len() > 1 { let mut c = sol.clone(); c.arms.remove(ai); out.push(c); }
    }
    for r in all_parts(sol) {
        let (u, v, rot) = part_pose(sol, r);
        for d in DIRS { let mut c = sol.clone(); set_pose(&mut c, r, (u + d.0, v + d.1, rot)); out.push(c); }
        for dr in [1, -1] { let mut c = sol.clone(); set_pose(&mut c, r, (u, v, mod6(rot + dr))); out.push(c); }
    }
    for i in 0..sol.glyphs.len() { let mut c = sol.clone(); c.glyphs.remove(i); out.push(c); }
    let _ = p;
    out
}
#[derive(Default)]
pub struct Polisher { pub cur: Option<(Solution, Score)>, list: Vec<Solution>, idx: usize, pub done: bool, pub evals: u64, pub improvements: u64 }
impl Polisher {
    pub fn new() -> Self { Polisher { done: true, ..Default::default() } }
    pub fn reset(&mut self, p: &Puzzle, an: &Analysis, sol: &Solution, score: Score) {
        self.list = neighbourhood(p, an, sol); self.idx = 0; self.cur = Some((sol.clone(), score)); self.done = false;
    }
    /// Try neighbours until one improves Sum (returned) or the deadline/neighbourhood runs out.
    pub fn run(&mut self, p: &Puzzle, an: &Analysis, end: Instant) -> Option<(Solution, Score)> {
        while !self.done && Instant::now() < end {
            if self.idx >= self.list.len() { self.done = true; return None; }
            let cand = self.list[self.idx].clone(); self.idx += 1;
            self.evals += 1;
            if let Some(sc) = evaluate(p, &cand, EvalOpts::default()).score {
                if sc.sum < self.cur.as_ref().unwrap().1.sum {
                    self.improvements += 1;
                    self.reset(p, an, &cand, sc);
                    return Some((cand, sc));
                }
            }
        }
        None
    }
}

// ---------------------------------------------------------------- GA
#[derive(Clone)]
pub struct EvoOpts { pub v2: bool, pub pop_size: usize, pub seeds: Vec<(Solution, Score)>, pub tag: &'static str }
impl EvoOpts {
    pub fn v1() -> Self { EvoOpts { v2: false, pop_size: 60, seeds: vec![], tag: "evolution" } }
    pub fn v2() -> Self { EvoOpts { v2: true, pop_size: 80, seeds: vec![], tag: "evolution" } }
}
#[derive(Clone)]
pub struct Ind { pub sol: Solution, pub fit: f64, pub ok: bool }
struct Island { pop: Vec<Ind>, stagnant: u32, best_fit: f64 }

pub struct Evo {
    pub base: Base,
    pub opts: EvoOpts,
    islands: Vec<Island>,
    cur: usize,
    pub inited: bool,
    stagnant: u32,
    last_best_fit: f64,
    steps: u64,
    restarts: u64,
    migrations: u64,
    polisher: Polisher,
    last_polish: u64,
    polished_key: Option<String>,
    polish_gains: u64,
    need_ev: Vec<(GlyphType, f64)>,
    n_stations: usize,
    /// solutions used to refill the population on restarts (the Hybrid keeps this current)
    pub reseed: Vec<(Solution, Score)>,
    best_fitness: f64,
    solved_in_pop: usize,
}

const MUT_OPS: [(&str, f64); 17] = [
    ("tapePoint", 4.0), ("tapeInsert", 2.2), ("tapeDelete", 2.2), ("tapeSwap", 1.0), ("tapeDup", 0.6),
    ("partReanchor", 2.0), ("partShift", 1.0), ("partRotate", 1.0), ("armShift", 0.5), ("armRot", 0.7), ("armLen", 0.7),
    ("armType", 0.5), ("start", 0.6), ("toggleReset", 0.6), ("addArm", 0.12), ("removeArm", 0.15), ("macroInsert", 1.2),
];

impl Evo {
    pub fn new(p: &Puzzle, seed: u32, opts: EvoOpts) -> Evo {
        let base = Base::new(p, seed);
        let mut need_ev = vec![];
        let an = &base.an;
        if opts.v2 {
            let rec = an.recipe.clone().unwrap_or_default();
            let k = rec.products.max(1) as f64;
            for g in [GlyphType::Proj, GlyphType::Calc, GlyphType::Purif, GlyphType::Dup, GlyphType::Anim, GlyphType::Disp, GlyphType::Unif] {
                if an.need(g) { need_ev.push((g, (rec.count(g) as f64 / k).max(1.0))); }
            }
            let nb = |tri: bool| p.products.iter().map(|m| m.bonds.iter().filter(|b| b.triplex == tri).count()).sum::<usize>() as f64 / p.products.len().max(1) as f64;
            if an.need(GlyphType::Bonder) || an.need(GlyphType::Multi) { need_ev.push((GlyphType::Bonder, nb(false).max(1.0))); }
            if an.need(GlyphType::Triplex) { need_ev.push((GlyphType::Triplex, (nb(true) * 3.0).max(1.0))); }
            if an.need(GlyphType::Unbonder) { need_ev.push((GlyphType::Unbonder, 1.0)); }
        }
        let mut n_stations = an.reagents_used.len() + p.products.len();
        for g in ALL_GLYPHS { if an.need(g) { n_stations += if g.cells().len() > 1 { 2 } else { 1 }; } }
        Evo { base, opts, islands: vec![], cur: 0, inited: false, stagnant: 0, last_best_fit: f64::NEG_INFINITY, steps: 0, restarts: 0, migrations: 0,
              polisher: Polisher::new(), last_polish: 0, polished_key: None, polish_gains: 0, need_ev, n_stations, reseed: vec![], best_fitness: 0.0, solved_in_pop: 0 }
    }

    pub fn random_solution(&mut self) -> Option<Solution> {
        let (p, an) = (&self.base.p, &self.base.an);
        let rng = &mut self.base.rng;
        let n_arms = rng.weighted(&[(1usize, 6.0), (2, 3.0)]);
        let mut arms: Vec<ArmPart> = vec![];
        for i in 0..n_arms {
            let kind = pick_arm_type(rng, an);
            let (mut u, mut v) = (0, 0);
            if i > 0 {
                loop { u = rng.range(-3, 3); v = rng.range(-3, 3); if !(arms.iter().any(|a| a.u == u && a.v == v) || hex_dist(u, v) < 2 || hex_dist(u, v) > 4) { break; } }
            }
            let len = if kind.piston() { rng.range(1, 2) } else { rng.weighted(&[(1, 5.0), (2, 3.0), (3, 1.0)]) };
            let mut arm = ArmPart { kind, u, v, rot: rng.int(6) as i32, len, start: 0, tape: String::new(), track: None };
            if self.opts.v2 && i == 0 && an.allowed_track && rng.chance(if self.n_stations > 6 { 0.7 } else { 0.25 }) {
                let n = rng.range(2, 4) as usize; arm.track = Some(straight_track(rng, &arm, n));
            }
            if i > 0 && arms.iter().any(|a| a.track.as_ref().map_or(false, |t| t.hexes.contains(&(u, v)))) { continue; }
            arms.push(arm);
        }
        let (free_p, extra) = if self.opts.v2 { (0.08, 0.15) } else { (0.12, 0.15) };
        let mut sol = layout_around(p, an, rng, arms, free_p, extra)?;
        for i in 0..sol.arms.len() {
            let tape = if self.opts.v2 && rng.chance(0.8) { let st = arm_stations(p, &sol, &sol.arms[i]); route_tape(rng, &sol.arms[i], &st, 0) }
                       else if rng.chance(0.6) { macro_tape(rng, &sol.arms[i]) } else { random_tape(rng, &sol.arms[i]) };
            sol.arms[i].tape = tape;
        }
        Some(sol)
    }
    fn fitness(&self, ev: &EvalResult) -> f64 {
        if let Some(s) = ev.score { return 1e6 - s.sum as f64; }
        if ev.compile_error { return -1.0; }
        let alive = match &ev.err { Some(e) if !(e.contains("early") || e.contains("finish")) => 0.0, _ => 25.0 };
        let mut react = 0.0;
        if self.opts.v2 && !self.need_ev.is_empty() {
            if let Some(evs) = ev.events { for (g, n) in &self.need_ev { react += (evs[g.idx()] as f64 / (n * 2.0)).min(1.0); } }
            react /= self.need_ev.len() as f64;
        }
        5000.0 * ev.out_frac + 300.0 * ev.best_out + 200.0 * ev.best_asm + 260.0 * react + alive + (ev.cycles.min(40) as f64) * 0.25
    }
    pub fn eval_sol(&mut self, sol: Solution) -> Ind {
        let rt0 = sol.arms.iter().map(|a| expand_tape(a).0.len()).max().unwrap_or(1).max(1) as u32;
        let max_cycles = 900.min(rt0 * (self.base.target + 3) + 60);
        let ev = evaluate(&self.base.p, &sol, EvalOpts { max_cycles, progress: true, early_stop: rt0 * 3 + 40, area: true });
        self.base.evals += 1;
        let fit = self.fitness(&ev);
        if let Some(sc) = ev.score { let tag = self.opts.tag; self.base.record(&sol, sc, tag); }
        Ind { ok: ev.ok, fit, sol }
    }
    fn init(&mut self) {
        let mut pop: Vec<Ind> = vec![];
        let seeds = std::mem::take(&mut self.opts.seeds);
        if !seeds.is_empty() {
            for (s, _) in &seeds { pop.push(self.eval_sol(s.clone())); }
            let mut guard = 0;
            while pop.len() < self.opts.pop_size && guard < self.opts.pop_size * 4 {
                guard += 1;
                let k = self.base.rng.int(seeds.len());
                let mut c = seeds[k].0.clone();
                let n = 1 + self.base.rng.int(2);
                for _ in 0..n { self.mutate(&mut c); }
                pop.push(self.eval_sol(c));
            }
        }
        let mut guard = 0;
        while pop.len() < self.opts.pop_size && guard < self.opts.pop_size * 10 {
            guard += 1;
            if let Some(s) = self.random_solution() { pop.push(self.eval_sol(s)); }
        }
        if pop.is_empty() { self.inited = true; self.islands = vec![Island { pop: vec![], stagnant: 0, best_fit: f64::NEG_INFINITY }]; return; }
        let k = if self.opts.v2 { 4 } else { 1 };
        self.base.rng.shuffle(&mut pop);
        let size = (pop.len() + k - 1) / k;
        self.islands = pop.chunks(size).map(|c| Island { pop: c.to_vec(), stagnant: 0, best_fit: f64::NEG_INFINITY }).collect();
        self.inited = true;
    }
    fn tournament(&mut self, isl: usize, k: usize) -> Ind {
        let pop = &self.islands[isl].pop;
        let mut b: Option<&Ind> = None;
        for _ in 0..k { let c = &pop[self.base.rng.int(pop.len())]; if b.map_or(true, |x| c.fit > x.fit) { b = Some(c); } }
        b.unwrap().clone()
    }
    fn crossover(&mut self, a: &Ind, b: &Ind) -> Solution {
        let rng = &mut self.base.rng;
        let mut c = a.sol.clone();
        if a.sol.arms.len() == b.sol.arms.len() {
            for i in 0..c.arms.len() {
                if !rng.chance(0.5) { continue; }
                let o = &b.sol.arms[i];
                if rng.chance(0.5) { c.arms[i] = o.clone(); } else {
                    let ta: Vec<char> = c.arms[i].tape.chars().collect(); let tb: Vec<char> = o.tape.chars().collect();
                    let (x, y) = (rng.int(ta.len() + 1), rng.int(tb.len() + 1));
                    c.arms[i].tape = ta[..x].iter().chain(tb[y..].iter()).take(40).collect();
                }
            }
        }
        for r in all_parts(&c) {
            let other = match r { PartRef::Input(i) => b.sol.inputs.get(i).map(|x| (x.u, x.v, x.rot)), PartRef::Output(i) => b.sol.outputs.get(i).map(|x| (x.u, x.v, x.rot)), PartRef::Glyph(i) => b.sol.glyphs.get(i).map(|x| (x.u, x.v, x.rot)) };
            if let Some(q) = other { if rng.chance(0.3) { set_pose(&mut c, r, q); } }
        }
        c
    }
    pub fn mutate(&mut self, sol: &mut Solution) {
        let (p, an) = (&self.base.p, &self.base.an);
        let rng = &mut self.base.rng;
        if sol.arms.is_empty() { return; }
        if self.opts.v2 {
            if rng.chance(0.04) && an.allowed_track {
                let arm = &mut sol.arms[0];
                if arm.track.is_some() { arm.track = None; arm.tape = arm.tape.replace(['g', 't'], ""); if arm.tape.is_empty() { arm.tape = "a".into(); } return; }
                let n = rng.range(2, 4) as usize;
                let tr = straight_track(rng, &sol.arms[0], n);
                let mut occ = occupied_by(p, sol, None); occ.remove(&hex_key(sol.arms[0].u, sol.arms[0].v));
                if tr.hexes.iter().all(|&(u, v)| !occ.contains(&hex_key(u, v))) {
                    sol.arms[0].track = Some(tr);
                    let st = arm_stations(p, sol, &sol.arms[0]);
                    sol.arms[0].tape = route_tape(rng, &sol.arms[0], &st, 0);
                }
                return;
            }
            if rng.chance(0.18) {
                let ai = rng.int(sol.arms.len());
                let st = arm_stations(p, sol, &sol.arms[ai]);
                if rng.chance(0.5) || sol.arms[ai].tape.is_empty() { sol.arms[ai].tape = route_tape(rng, &sol.arms[ai], &st, 0); }
                else {
                    let extra = route_tape(rng, &sol.arms[ai], &st, 1).trim_end_matches('X').to_string();
                    let t: String = sol.arms[ai].tape.trim_end_matches('X').to_string();
                    let i = rng.int(t.len() + 1);
                    let mut nt: String = t[..i].to_string() + &extra + &t[i..];
                    nt.truncate(48); nt.push('X');
                    sol.arms[ai].tape = nt;
                }
                return;
            }
        }
        let op = rng.weighted(&MUT_OPS.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>());
        let ai = rng.int(sol.arms.len());
        let mut tape: Vec<u8> = sol.arms[ai].tape.bytes().collect();
        match op {
            "tapePoint" => if !tape.is_empty() { let i = rng.int(tape.len()); tape[i] = rand_instr(rng, &sol.arms[ai]); },
            "tapeInsert" => if tape.len() < 40 { let i = rng.int(tape.len() + 1); tape.insert(i, rand_instr(rng, &sol.arms[ai])); },
            "tapeDelete" => if tape.len() > 1 { let i = rng.int(tape.len()); tape.remove(i); },
            "tapeSwap" => if tape.len() > 1 { let i = rng.int(tape.len() - 1); tape.swap(i, i + 1); },
            "tapeDup" => if tape.len() > 2 && tape.len() < 30 { let i = rng.int(tape.len() - 1); let l = 1 + rng.int(4.min(tape.len() - i)); let seg: Vec<u8> = tape[i..i + l].to_vec(); for (k, c) in seg.into_iter().enumerate() { tape.insert(i + l + k, c); } },
            "partReanchor" | "partShift" | "partRotate" => {
                let parts = all_parts(sol);
                if !parts.is_empty() {
                    let r = parts[rng.int(parts.len())];
                    let mut occ = occupied_by(p, sol, Some(r));
                    let cells = part_cells(p, sol, r);
                    if op == "partReanchor" {
                        let anchors: Vec<(i32, i32)> = sol.arms.iter().flat_map(reach_list).collect();
                        if let Some(pos) = place_anchored(rng, &cells, &anchors, &mut occ, 30, None, false) { set_pose(sol, r, pos); }
                    } else {
                        let (mut u, mut v, mut rot) = part_pose(sol, r);
                        if op == "partShift" { let d = DIRS[rng.int(6)]; u += d.0; v += d.1; } else { rot = mod6(rot + if rng.chance(0.5) { 1 } else { -1 }); }
                        if !cells_at(&cells, u, v, rot).iter().any(|&(x, y)| occ.contains(&hex_key(x, y))) { set_pose(sol, r, (u, v, rot)); }
                    }
                }
            }
            "armShift" => { let d = DIRS[rng.int(6)]; let (u, v) = (sol.arms[ai].u + d.0, sol.arms[ai].v + d.1); let occ = occupied_by(p, sol, None); if !occ.contains(&hex_key(u, v)) { sol.arms[ai].u = u; sol.arms[ai].v = v; } }
            "armRot" => sol.arms[ai].rot = mod6(sol.arms[ai].rot + if rng.chance(0.5) { 1 } else { -1 }),
            "armLen" => sol.arms[ai].len = (sol.arms[ai].len + if rng.chance(0.5) { 1 } else { -1 }).clamp(1, 3),
            "armType" => { let t = pick_arm_type(rng, an); if !t.piston() { tape.retain(|&c| c != b'w' && c != b's'); } sol.arms[ai].kind = t; }
            "start" => sol.arms[ai].start = (sol.arms[ai].start + if rng.chance(0.5) { 1 } else { -1 }).max(0),
            "toggleReset" => if tape.last() == Some(&b'X') { tape.pop(); } else { tape.push(b'X'); },
            "macroInsert" => {
                let had_x = tape.last() == Some(&b'X');
                if had_x { tape.pop(); }
                let i = rng.int(tape.len() + 1);
                let m = macro_move(rng, &sol.arms[ai]);
                for (k, c) in m.bytes().enumerate() { tape.insert(i + k, c); }
                tape.truncate(40);
                if had_x { tape.push(b'X'); }
            }
            "addArm" => if sol.arms.len() < 3 {
                let occ = occupied_by(p, sol, None);
                for _ in 0..20 {
                    let (u, v) = (rng.range(-4, 4), rng.range(-4, 4));
                    if occ.contains(&hex_key(u, v)) { continue; }
                    let kind = pick_arm_type(rng, an);
                    let mut a = ArmPart { kind, u, v, rot: rng.int(6) as i32, len: rng.range(1, 2), start: 0, tape: String::new(), track: None };
                    a.tape = macro_tape(rng, &a);
                    sol.arms.push(a);
                    break;
                }
            },
            _ => { if sol.arms.len() > 1 { let k = rng.int(sol.arms.len()); sol.arms.remove(k); } return; } // removeArm (tape untouched)
        }
        if ai < sol.arms.len() {
            if tape.is_empty() { tape.push(rand_instr(rng, &sol.arms[ai])); }
            sol.arms[ai].tape = String::from_utf8(tape).unwrap_or_default();
        }
    }
    fn replace_worst_of_sample(&mut self, isl: usize, ind: Ind) {
        let n = self.islands[isl].pop.len();
        if n == 0 { self.islands[isl].pop.push(ind); return; }
        let mut wi = usize::MAX;
        for _ in 0..4 { let j = self.base.rng.int(n); if wi == usize::MAX || self.islands[isl].pop[j].fit < self.islands[isl].pop[wi].fit { wi = j; } }
        if ind.fit >= self.islands[isl].pop[wi].fit { self.islands[isl].pop[wi] = ind; }
    }
    fn breed(&mut self, isl: usize, heat: usize) {
        let a = self.tournament(isl, 3);
        let mut child = if self.base.rng.chance(if self.opts.v2 { 0.3 } else { 0.35 }) { let b = self.tournament(isl, 3); self.crossover(&a, &b) } else { a.sol.clone() };
        let mut n = 1 + if self.base.rng.chance(0.4) { self.base.rng.int(3) } else { 0 };
        if heat > 0 { n += self.base.rng.int(heat + 1); }
        for _ in 0..n { self.mutate(&mut child); }
        let ind = self.eval_sol(child);
        self.replace_worst_of_sample(isl, ind);
    }
    fn work(&mut self) {
        if !self.inited { self.init(); return; }
        if self.islands.iter().all(|i| i.pop.is_empty()) { let s = self.random_solution(); if let Some(s) = s { let ind = self.eval_sol(s); self.islands[0].pop.push(ind); } return; }
        if !self.opts.v2 { return self.work_v1(); }
        let isl = self.cur; self.cur = (self.cur + 1) % self.islands.len();
        if self.islands[isl].pop.is_empty() { return; }
        let heat = (self.islands[isl].stagnant / 30).min(5) as usize;
        for _ in 0..8 { self.breed(isl, heat); }
        let bf = self.islands[isl].pop.iter().map(|x| x.fit).fold(f64::NEG_INFINITY, f64::max);
        if bf > self.islands[isl].best_fit + 1e-9 { self.islands[isl].best_fit = bf; self.islands[isl].stagnant = 0; } else { self.islands[isl].stagnant += 1; }
        if self.islands[isl].stagnant > 250 {
            let mut pop = std::mem::take(&mut self.islands[isl].pop);
            pop.sort_by(|x, y| y.fit.total_cmp(&x.fit));
            let target = pop.len();
            pop.truncate(2);
            let mut guard = 0;
            while pop.len() < target && guard < target * 5 {
                guard += 1;
                let s = if self.base.best.is_some() && self.base.rng.chance(0.4) {
                    let mut s = self.base.best.as_ref().unwrap().sol.clone();
                    let k = 2 + self.base.rng.int(4); for _ in 0..k { self.mutate(&mut s); } Some(s)
                } else { self.random_solution() };
                if let Some(s) = s { pop.push(self.eval_sol(s)); }
            }
            self.islands[isl] = Island { pop, stagnant: 0, best_fit: f64::NEG_INFINITY };
            self.restarts += 1;
        }
        self.steps += 1;
        if self.steps % 24 == 0 && self.islands.len() > 1 {
            let k = self.islands.len();
            let bests: Vec<Ind> = self.islands.iter().map(|i| i.pop.iter().max_by(|a, b| a.fit.total_cmp(&b.fit)).cloned().unwrap()).collect();
            for i in 0..k {
                let dst = &mut self.islands[(i + 1) % k].pop;
                if let Some(w) = (0..dst.len()).min_by(|&a, &b| dst[a].fit.total_cmp(&dst[b].fit)) { dst[w] = bests[i].clone(); }
            }
            self.migrations += 1;
        }
        // memetic polish of the champion
        if let Some(best) = self.base.best.clone() {
            if self.base.evals - self.last_polish > 1500 {
                let key = serde_json::to_string(&best.sol).unwrap_or_default();
                if self.polisher.done && self.polished_key.as_deref() != Some(&key) { self.polished_key = Some(key); self.polisher.reset(&self.base.p, &self.base.an, &best.sol, best.score); }
                if !self.polisher.done {
                    let end = Instant::now() + std::time::Duration::from_millis(15);
                    if let Some((s, sc)) = self.polisher.run(&self.base.p, &self.base.an, end) { if self.base.record(&s, sc, "memetic polish") { self.polish_gains += 1; } }
                } else { self.last_polish = self.base.evals; }
            }
        }
        self.update_stats();
    }
    fn work_v1(&mut self) {
        for _ in 0..8 { self.breed(0, 0); }
        self.update_stats();
        if self.best_fitness > self.last_best_fit + 1e-9 { self.last_best_fit = self.best_fitness; self.stagnant = 0; } else { self.stagnant += 1; }
        if self.stagnant > 400 {
            let mut pop = std::mem::take(&mut self.islands[0].pop);
            pop.sort_by(|x, y| y.fit.total_cmp(&x.fit));
            pop.truncate(4);
            self.opts.seeds = self.reseed.clone();
            self.inited = false; self.init();
            let mut fresh = std::mem::take(&mut self.islands);
            let mut all: Vec<Ind> = fresh.drain(..).flat_map(|i| i.pop).collect();
            for (k, ind) in pop.into_iter().enumerate() { if k < all.len() { all[k] = ind; } else { all.push(ind); } }
            self.islands = vec![Island { pop: all, stagnant: 0, best_fit: f64::NEG_INFINITY }];
            self.stagnant = 0; self.restarts += 1;
        }
    }
    fn update_stats(&mut self) {
        let mut gb = f64::NEG_INFINITY; let mut solved = 0;
        for i in &self.islands { for p in &i.pop { if p.fit > gb { gb = p.fit; } if p.ok { solved += 1; } } }
        self.best_fitness = gb; self.solved_in_pop = solved;
    }
    /// Put a solution into the population (replacing the weakest of a random island).
    pub fn inject(&mut self, sol: &Solution) {
        let ind = self.eval_sol(sol.clone());
        if self.islands.is_empty() { self.islands.push(Island { pop: vec![], stagnant: 0, best_fit: f64::NEG_INFINITY }); }
        let isl = self.base.rng.int(self.islands.len());
        let pop = &mut self.islands[isl].pop;
        if pop.is_empty() { pop.push(ind); return; }
        let w = (0..pop.len()).min_by(|&a, &b| pop[a].fit.total_cmp(&pop[b].fit)).unwrap();
        pop[w] = ind;
    }
}
impl Solver for Evo {
    fn iterate(&mut self, ms: f64) { crate::slice_loop!(self, ms, self.work()); }
    fn base(&self) -> &Base { &self.base }
    fn base_mut(&mut self) -> &mut Base { &mut self.base }
    fn adopt(&mut self, saved: &Saved) -> Option<(Solution, Score)> {
        let r = self.base.adopt(saved)?;
        if self.inited { self.inject(&r.0); } else { self.opts.seeds.push(r.clone()); }
        Some(r)
    }
    fn progress(&self) -> serde_json::Value {
        let n = self.opts.pop_size as u64;
        let mut v = serde_json::json!({ "evals": self.base.evals, "generations": self.base.evals / n.max(1), "restarts": self.restarts, "bestFitness": self.best_fitness.round(), "solvedInPop": self.solved_in_pop });
        if self.opts.v2 { v["islands"] = self.islands.len().into(); v["migrations"] = self.migrations.into(); v["polishGains"] = self.polish_gains.into(); }
        v
    }
}
