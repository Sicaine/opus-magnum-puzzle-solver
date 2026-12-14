//! Pipeline: builds a machine by construction, after the idea behind OpusSolver (gtw123, MIT): take the
//! reagents apart, convert single atoms, and put each product together one atom at a time.
//! One piston arm rides a long track past the stations. Every step is "move this molecule to that pose", found
//! by breadth-first search over arm positions in the real simulator, so collisions and stray reactions rule a
//! path out by themselves. The chemistry takes no search and the tape needs no loop: it can make every product
//! in turn. Turning a big molecule hits the arm's own base, so molecules are not turned: there is a bonder and an
//! unbonder for each bond direction, and a product grows from its top row down, above the track, already the way
//! round its output wants it. New atoms come up from the track side, where nothing is in the way.

use super::layout::*;
use super::*;
use crate::geom::*;
use crate::sim::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

const MOVES: [u8; 8] = *b"adqewsgt";
const SEARCH_NODES: usize = 5000;
const REGRIP_NODES: usize = 40000;
const MAX_DEPTH: usize = 9;

pub(crate) type Hex = (i32, i32);
pub(crate) type Pose = Vec<(u32, Hex)>;

/// How to make an element: one already there, or a reaction on inputs made the same way.
#[derive(Clone, Debug)]
enum Make { Have(u8), React(Reaction, Vec<Make>) }
/// `spin`: a wheel supplies this element on the glyph's first cell.
#[derive(Clone, Copy, Debug)]
struct Reaction { glyph: GlyphType, cells: &'static [usize], result: usize, spin: Option<u8> }
fn on(glyph: GlyphType, cells: &'static [usize], result: usize) -> Reaction { Reaction { glyph, cells, result, spin: None } }

/// Glyph, cells its inputs go on, cell of the result we want, and what it gives: (input elements, cell -> element).
fn reactions(el: u8, wheel: bool, ravari: bool) -> Vec<(Reaction, Vec<u8>, Vec<u8>)> {
    use GlyphType as G;
    let mut out = vec![];
    if el == SALT { for c in 2..=5 { out.push((on(G::Calc, &[0], 0), vec![c], vec![])); } }
    if is_cardinal(el) {
        if wheel { out.push((Reaction { spin: Some(el), ..on(G::Dup, &[1], 1) }, vec![SALT], vec![])); }
        out.push((on(G::Dup, &[0, 1], 1), vec![el, SALT], vec![el]));
        let cell = match el { EARTH => 1, WATER => 2, FIRE => 3, _ => 4 };
        out.push((on(G::Disp, &[0], cell), vec![QUINT], vec![EARTH, WATER, FIRE, AIR].into_iter().filter(|&e| e != el).collect()));
    }
    if el == VITAE || el == MORS { out.push((on(G::Anim, &[0, 1], if el == VITAE { 2 } else { 3 }), vec![SALT, SALT], vec![if el == VITAE { MORS } else { VITAE }])); }
    if el == QUINT { out.push((on(G::Unif, &[1, 2, 3, 4], 0), vec![AIR, EARTH, FIRE, WATER], vec![])); }
    if is_metal(el) {
        if ravari { out.push((Reaction { spin: Some(el), ..on(G::Prolif, &[1], 2) }, vec![QS], vec![])); }
        if el < LEAD {
            out.push((on(G::Proj, &[0, 1], 1), vec![QS, el + 1], vec![]));
            out.push((on(G::Purif, &[0, 1], 2), vec![el + 1, el + 1], vec![]));
        }
        if el > GOLD { out.push((on(G::Reject, &[0], 0), vec![el - 1], vec![QS])); }
        for m in GOLD..LEAD {
            let (a, b) = division_levels((LEAD - m) as usize);
            let (x, y) = (LEAD - a as u8, LEAD - b as u8);
            if x == el { out.push((on(G::Divide, &[0], 1), vec![m], vec![y])); } else if y == el { out.push((on(G::Divide, &[0], 2), vec![m], vec![x])); }
        }
        out.push((on(G::Prolif, &[0, 1], 2), vec![el, QS], vec![el]));
    }
    if el == QS { for m in GOLD..LEAD { out.push((on(G::Reject, &[0], 1), vec![m], vec![m + 1])); } }
    out
}

/// A reagent that goes into a product whole: its input, the output cell of each of its atoms, and the bonds it
/// brings along as (cell, direction, triplex).
#[derive(Clone, Debug)]
struct Fragment { input: usize, cells: Vec<usize>, bonds: FxHashSet<(usize, usize, bool)> }

/// Where a reagent lying like `reagent` fits into the free cells of `target`, bonds included.
fn embed(reagent: &[Cell], target: &[Cell], used: &[bool]) -> Option<Vec<usize>> {
    'anchor: for (i, c) in target.iter().enumerate() {
        if used[i] || c.el != reagent[0].el { continue; }
        let (du, dv) = (c.u - reagent[0].u, c.v - reagent[0].v);
        let mut map = vec![];
        for a in reagent {
            let Some(j) = target.iter().position(|t| (t.u, t.v) == (a.u + du, a.v + dv)) else { continue 'anchor };
            let t = &target[j];
            if used[j] || t.el != a.el || t.b & a.b != a.b || t.t & a.t != a.t { continue 'anchor; }
            map.push(j);
        }
        return Some(map);
    }
    None
}

#[derive(Clone, Debug)]
pub(crate) struct Plant {
    deadline: Option<Instant>,
    pub(crate) rt: Runtime,
    fragments: Vec<Vec<Fragment>>,
    pub(crate) st: State,
    /// one (arm, instruction) per cycle
    pub(crate) tape: Vec<(u8, u8)>,
    /// the arm on the move, and what each piston reaches
    arm: usize,
    reach: Vec<FxHashSet<u32>>,
    /// where neighbouring pistons hand atoms over, nearest the lanes first
    hand: Vec<Vec<Hex>>,
    buffers: Vec<Hex>,
    allowed: Vec<GlyphType>,
    elements: [i32; 17],
    reserved: FxHashSet<u32>,
    nodes: usize,
    why: &'static str,
    /// bonds the move may make when it arrives
    bonds: u32,
    /// when set, every top-level move as (board before it, the move, where its cycles start on the tape)
    log: Option<Vec<(State, Move, usize)>>,
    /// what the carries are for, and per purpose (carries, cycles): where a machine's time goes
    phase: &'static str,
    /// leave single atoms on the unbonders until the cells are needed (`foundry`)
    pub(crate) lazy: bool,
    /// the order in which arms are tried for a move (a supply arm first, so the assembly arm keeps to the product)
    order: Vec<usize>,
    pub(crate) spent: std::collections::BTreeMap<&'static str, (u32, u32)>,
}

impl Plant {
    fn new(p: &Puzzle, an: &Analysis, sol: &Solution, buffers: Vec<Hex>, fragments: Vec<Vec<Fragment>>, hand: Vec<Vec<Hex>>) -> Option<Plant> {
        let rt = compile(p, sol, CompileOpts { allow_empty: true, partial: false }).ok()?;
        let st = State::new(&rt, false, true);
        let reach = sol.arms.iter().filter(|a| a.kind == ArmType::Piston).map(|a| reach_list(a).into_iter().map(|h| hex_key(h.0, h.1)).collect()).collect();
        let mut elements = [0; 17];
        for i in &sol.inputs { for a in &p.reagents[i.idx].atoms { elements[a.el as usize] += 1; } }
        let rec = an.recipe.as_ref()?;
        let allowed = rt.glyphs.iter().map(|g| g.kind).filter(|&g| rec.count(g) > 0).collect();
        let order = (0..sol.arms.iter().filter(|a| a.kind == ArmType::Piston).count()).collect();
        Some(Plant { deadline: None, order, rt, fragments, st, tape: vec![], arm: 0, reach, hand, buffers, allowed, elements, reserved: FxHashSet::default(), nodes: 0, why: "", bonds: 0, log: None, phase: "other", lazy: false, spent: Default::default() })
    }
    fn fail<T>(&mut self, why: &'static str) -> Option<T> { self.why = why; None }
    fn slot(&self, id: u32) -> Option<u32> { self.st.alive_atoms().find(|(_, a)| a.id == id).map(|(s, _)| s) }
    pub(crate) fn pos(&self, id: u32) -> Option<Hex> { self.slot(id).map(|s| { let a = self.st.atoms[s as usize]; (a.u, a.v) }) }
    fn id_at(&self, h: Hex) -> Option<u32> { self.st.at(h.0, h.1).map(|s| self.st.atoms[s as usize].id) }
    /// The whole molecule of an atom, as atom ids.
    pub(crate) fn molecule(&self, id: u32) -> Vec<u32> { self.slot(id).map_or(vec![], |s| self.st.component(s).into_iter().map(|x| self.st.atoms[x as usize].id).collect()) }
    fn step(&self, st: &State, act: u8) -> State {
        let mut n = st.clone();
        let mut ov = [b'O'; 12];
        ov[self.arm] = act;
        n.step(&self.rt, Some(&ov[..self.rt.arms.len()]));
        n
    }
    fn wheel(&self, k: ArmType) -> Option<usize> { self.rt.arms.iter().position(|a| a.kind == k) }
    /// Turn a wheel until it shows `el` on `cell`.
    fn spin(&mut self, arm: usize, cell: Hex, el: u8) -> bool {
        for _ in 0..6 {
            if self.st.at(cell.0, cell.1).map_or(false, |a| self.st.atoms[a as usize].el == el) { return true; }
            self.arm = arm;
            let n = self.step(&self.st, b'a');
            if n.err.is_some() { self.why = "wheel blocked"; return false; }
            if let Some(l) = &mut self.log { l.push((self.st.clone(), Move::Turn(arm as u8), self.tape.len())); }
            self.commit(b"a");
            self.st = n;
        }
        self.why = "wheel has no such atom";
        false
    }

    /// Shortest arm paths from `from` to states that pass `goal`, nearest first. Nothing may react on the way.
    fn search(&mut self, from: &State, mol: &[u32], max: usize, regrip: bool, goal: &mut dyn FnMut(&State) -> bool) -> Vec<(Vec<u8>, State)> {
        let (ev0, me) = (from.ev, self.arm);
        let ends: Vec<u32> = mol.iter().copied().take(1).chain(mol.last().copied()).collect();
        let key = |s: &State| {
            let a = &s.arms[me];
            let mut k = vec![a.track_idx, a.rot, a.len, a.grabbing as i32];
            for &e in &ends { if let Some((_, x)) = s.alive_atoms().find(|(_, x)| x.id == e) { k.push(x.u); k.push(x.v); } }
            k
        };
        let mut found = vec![];
        let mut seen: FxHashSet<Vec<i32>> = FxHashSet::default();
        seen.insert(key(from));
        let mut nodes: Vec<(u32, u8)> = vec![(0, 0)];
        let mut q: VecDeque<(u32, State)> = VecDeque::from([(0, from.clone())]);
        let arm = self.rt.arms[me].clone();
        let limit = if regrip { REGRIP_NODES } else { SEARCH_NODES };
        let path = |nodes: &[(u32, u8)], mut i: u32| { let mut p = vec![]; while i != 0 { p.push(nodes[i as usize].1); i = nodes[i as usize].0; } p.reverse(); p };
        if goal(from) { found.push((vec![], from.clone())); if found.len() >= max { return found; } }
        while let Some((i, s)) = q.pop_front() {
            if nodes.len() > limit || (i % 64 == 0 && self.deadline.is_some_and(|t| Instant::now() >= t)) { break; }
            let extra: &[u8] = if !regrip { &[] } else if s.arms[me].grabbing { b"r" } else {
                let g = State::grip_pos(&arm, &s.arms[me], 0);
                if s.at(g.0, g.1).map_or(false, |x| mol.contains(&s.atoms[x as usize].id)) { b"f" } else { &[] }
            };
            for &act in MOVES.iter().chain(extra) {
                let n = self.step(&s, act);
                self.nodes += 1;
                if n.err.is_some() { continue; }
                // motions the arm cannot make change nothing: `seen` drops them
                if !seen.insert(key(&n)) { continue; }
                nodes.push((i, act));
                let at = (nodes.len() - 1) as u32;
                if goal(&n) {
                    found.push((path(&nodes, at), n));
                    if found.len() >= max { return found; }
                    continue;
                }
                if n.ev != ev0 { continue; }
                q.push_back((at, n));
            }
        }
        found
    }
    /// Moves undone by a step back to tape position `at`.
    fn forget(&mut self, at: usize) { if let Some(l) = &mut self.log { l.retain(|m| m.2 < at); } }
    fn commit(&mut self, acts: &[u8]) { let a = self.arm as u8; self.tape.extend(acts.iter().map(|&c| (a, c))); }
    /// The board without its arms, to tell whether a round left it as it started.
    fn board(st: &State) -> Vec<(i32, i32, u8, u8, u32)> {
        let mut b: Vec<_> = st.alive_atoms().filter(|(_, a)| !a.wheel).map(|(_, a)| (a.u, a.v, a.el, a.b, a.t)).collect();
        b.sort();
        b
    }
    /// Walk every arm back to where it started; true if the board then is as it was, so the tape can loop.
    pub(crate) fn close(&mut self, start: &State) -> bool {
        if Self::board(&self.st) != Self::board(start) { return false; }
        for arm in 0..self.reach.len() {
            self.arm = arm;
            let home = start.arms[arm].clone();
            let got = self.search(&self.st.clone(), &[], 1, false, &mut |s| { let a = &s.arms[arm]; a.track_idx == home.track_idx && a.rot == home.rot && a.len == home.len });
            let Some((path, end)) = got.into_iter().next() else { return false };
            self.commit(&path);
            self.st = end;
        }
        for arm in self.reach.len()..self.rt.arms.len() {
            self.arm = arm;
            while self.st.arms[arm].rot != start.arms[arm].rot {
                let n = self.step(&self.st, b'a');
                if n.err.is_some() { return false; }
                self.commit(b"a");
                self.st = n;
            }
        }
        Self::board(&self.st) == Self::board(start)
    }
    /// Move a molecule so each of its atoms lands on its hex, and let go. Atoms can pass from piston to piston.
    fn place(&mut self, target: &Pose) -> bool {
        if target.iter().all(|&(id, h)| self.pos(id) == Some(h)) { return true; }
        let before = self.log.is_some().then(|| (self.st.clone(), self.tape.len()));
        let t0 = self.tape.len();
        let ok = self.place_now(target);
        if ok { let e = self.spent.entry(self.phase).or_default(); e.0 += 1; e.1 += (self.tape.len() - t0) as u32; }
        if let (true, Some((st, at)), Some(l)) = (ok, before, self.log.as_mut()) { l.push((st, Move::Place(target.clone()), at)); }
        ok
    }
    fn place_now(&mut self, target: &Pose) -> bool {
        let ids: Vec<u32> = target.iter().map(|t| t.0).collect();
        if target.iter().any(|&(_, h)| self.id_at(h).map_or(false, |x| !ids.contains(&x))) { self.why = "target taken"; return false; }
        self.why = "target out of reach";
        let n = self.reach.len();
        // the product stays with the assembly arm (the last in the order); everything else goes to the supply arm first
        let mut order = self.order.clone();
        if matches!(self.phase, "product to bonder" | "output") { order.reverse(); }
        if order.into_iter().any(|a| self.move_with(a, target)) { return true; }
        if target.len() > 1 || n < 2 { return false; }
        let (id, to) = target[0];
        let reaches = |s: &Self, a: usize, h: Hex| s.reach[a].contains(&hex_key(h.0, h.1));
        let (Some(from), Some(goal)) = (self.pos(id).and_then(|h| (0..n).find(|&a| reaches(self, a, h))), (0..n).find(|&a| reaches(self, a, to))) else { return false };
        let mut a = from;
        while a != goal {
            let next = if goal > a { a + 1 } else { a - 1 };
            let spots = self.hand[a.min(next)].clone();
            if !spots.into_iter().any(|h| self.st.at(h.0, h.1).is_none() && self.move_with(a, &vec![(id, h)])) { self.why = "no hand-over"; return false; }
            a = next;
        }
        self.move_with(goal, target)
    }
    fn move_with(&mut self, me: usize, target: &Pose) -> bool {
        self.arm = me;
        let ids: Vec<u32> = target.iter().map(|t| t.0).collect();
        let reach = &self.reach[me];
        let grips: FxHashMap<Hex, u32> = target.iter().filter(|t| reach.contains(&hex_key(t.1 .0, t.1 .1))).filter_map(|t| self.pos(t.0).filter(|h| reach.contains(&hex_key(h.0, h.1))).map(|h| (h, t.0))).collect();
        if grips.is_empty() { return false; }
        let st = self.st.clone();
        let arm = self.rt.arms[me].clone();
        let hexes: FxHashSet<Hex> = grips.keys().copied().collect();
        let mut seen = FxHashSet::default();
        let starts = self.search(&st, &[], 6, false, &mut |s| { let g = State::grip_pos(&arm, &s.arms[me], 0); hexes.contains(&g) && seen.insert(g) });
        let want: FxHashMap<u32, Hex> = target.iter().copied().collect();
        let made = |s: &State| s.ev.map_or(0, |e| e[GlyphType::Bonder.idx()] + e[GlyphType::Triplex.idx()]);
        let (made0, bonds) = (made(&st), self.bonds);
        let done = |s: &State| made(s) <= made0 + bonds && want.iter().all(|(&id, &h)| s.alive_atoms().any(|(_, a)| a.id == id && (a.u, a.v) == h));
        for (mut path, s) in starts {
            let held = self.step(&s, b'f');
            if held.err.is_some() { continue; }
            let got = self.search(&held, &ids, 1, false, &mut |s| done(s));
            let Some((rest, end)) = got.into_iter().next() else { continue };
            let free = self.step(&end, b'r');
            if free.err.is_some() { continue; }
            path.push(b'f'); path.extend(rest); path.push(b'r');
            self.commit(&path);
            self.st = free;
            return true;
        }
        // let go and take hold somewhere else on the way
        if ids.len() > 1 {
            let got = self.search(&st, &ids, 1, true, &mut |s| s.arms[me].grabbing && done(s));
            if let Some((mut path, end)) = got.into_iter().next() {
                let free = self.step(&end, b'r');
                if free.err.is_none() { path.push(b'r'); self.commit(&path); self.st = free; return true; }
            }
        }
        self.why = "no path";
        false
    }
    fn is_loose(&self, a: &Atom) -> bool { a.b == 0 && a.t == 0 && a.g == 0 && a.link == NO_ATOM && !a.wheel && !self.reserved.contains(&a.id) }
    fn is_input_cell(&self, h: Hex) -> bool { self.rt.inputs.iter().any(|c| c.iter().any(|x| (x.u, x.v) == h)) }
    /// Put a single atom on the nearest free buffer hex.
    fn park(&mut self, id: u32) -> bool {
        let was = std::mem::replace(&mut self.phase, "park");
        let ok = self.park_now(id);
        self.phase = was;
        ok
    }
    fn park_now(&mut self, id: u32) -> bool {
        let Some(h) = self.pos(id) else { return false };
        let mut free: Vec<Hex> = self.buffers.iter().copied().filter(|b| self.st.at(b.0, b.1).is_none()).collect();
        free.sort_by_key(|b| hex_dist(b.0 - h.0, b.1 - h.1));
        if free.is_empty() { self.why = "no buffer left"; return false; }
        // the far ones too: a molecule lying across the track can cut the near ones off
        let last = free.len().saturating_sub(4);
        free.iter().take(6).chain(&free[last..]).any(|&b| self.place(&vec![(id, b)]))
    }
    /// Burn the atoms a round left over.
    fn dispose(&mut self) -> bool {
        let Some(c) = self.cells(GlyphType::Disposal) else { return true };
        let waste: Vec<u32> = self.st.alive_atoms().filter(|(_, a)| self.is_loose(a) && !self.is_input_cell((a.u, a.v))).map(|(_, a)| a.id).collect();
        self.phase = "dispose";
        waste.into_iter().all(|id| self.place(&vec![(id, c[0])]))
    }
    /// Take everything off these cells, apart from the atoms in `keep`.
    fn clear(&mut self, cells: &[Hex], keep: &[u32]) -> bool {
        for &c in cells {
            let Some(id) = self.id_at(c) else { continue };
            if keep.contains(&id) || self.st.at(c.0, c.1).map_or(false, |x| self.st.atoms[x as usize].wheel) { continue; }
            if self.molecule(id).len() > 1 { self.why = "molecule on a station"; return false; }
            if !self.park(id) { return false; }
        }
        true
    }
    fn cells(&self, g: GlyphType) -> Option<Vec<Hex>> { self.rt.glyphs.iter().find(|x| x.kind == g).map(|x| x.cells.clone()) }
    /// The pose of a molecule that puts atom `x` on `a` and atom `y` on `b`, next to each other.
    fn pose_on(&self, mol: &[u32], x: u32, y: Hex, a: Hex, b: Hex) -> Option<Pose> {
        let px = self.pos(x)?;
        let want = (b.0 - a.0, b.1 - a.1);
        let rot = (0..6).find(|&r| rot_hex(y.0 - px.0, y.1 - px.1, r) == want)?;
        mol.iter().map(|&id| { let h = self.pos(id)?; let (u, v) = rot_hex(h.0 - px.0, h.1 - px.1, rot); Some((id, (a.0 + u, a.1 + v))) }).collect()
    }
    fn bonded(&self, id: u32) -> Vec<Hex> {
        let Some(s) = self.slot(id) else { return vec![] };
        let a = self.st.atoms[s as usize];
        (0..6).filter(|&d| a.b & (1 << d) != 0 || tri_dir(a.t, d) != 0).map(|d| (a.u + DIRS[d].0, a.v + DIRS[d].1)).collect()
    }
    /// Take a molecule apart into single atoms on the buffers.
    fn take_apart(&mut self, id: u32) -> bool {
        let Some(h0) = self.pos(id) else { return false };
        // the unbonders next to this reagent, one per direction
        let mut near: Vec<&RtGlyph> = self.rt.glyphs.iter().filter(|g| g.kind == GlyphType::Unbonder).collect();
        near.sort_by_key(|g| hex_dist(g.cells[0].0 - h0.0, g.cells[0].1 - h0.1));
        let mut seen = [false; 3];
        let uns: Vec<(Hex, Hex)> = near.into_iter().filter(|g| !std::mem::replace(&mut seen[g.d % 3], true)).map(|g| (g.cells[0], g.cells[1])).collect();
        if uns.is_empty() { return self.fail::<()>("no unbonder").is_some(); }
        let cells: Vec<Hex> = uns.iter().flat_map(|p| [p.0, p.1]).collect();
        let mut work = vec![id];
        while let Some(id) = work.pop() {
            if self.deadline.is_some_and(|t| Instant::now() >= t) { return false; }
            let mol = self.molecule(id);
            if mol.len() < 2 { continue; }
            // nearest the track first, so what is left stays clear of it; leaves first, so a split leaves a single atom
            let mut pairs: Vec<(usize, i32, u32, Hex)> = vec![];
            for &x in &mol {
                let bs = self.bonded(x);
                let h = self.pos(x).unwrap();
                for &y in &bs { pairs.push((self.bonded(self.id_at(y).unwrap_or(0)).len().min(bs.len()), h.1.abs().min(y.1.abs()), x, y)); }
            }
            pairs.sort_by_key(|p| (p.1, p.0));
            if self.lazy && !self.clear(&cells, &mol) { return false; }
            let mut done = false;
            'pick: for &(_, _, x, y) in pairs.iter().take(4) {
                let h = self.pos(x).unwrap();
                let mut spots: Vec<(Hex, Hex)> = uns.iter().flat_map(|&(a, b)| [(a, b), (b, a)]).collect();
                spots.sort_by_key(|&(a, b)| (b.0 - a.0, b.1 - a.1) != (y.0 - h.0, y.1 - h.1));
                for (a, b) in spots {
                    let Some(pose) = self.pose_on(&mol, x, y, a, b) else { continue };
                    self.phase = "apart";
                    if self.place(&pose) { done = true; break 'pick; }
                }
            }
            if !done { self.why = "cannot reach the unbonder"; return false; }
            // lazy: single atoms stay where the unbonder left them until something needs the cells
            if !self.lazy { for &x in &mol { if self.molecule(x).len() == 1 && cells.contains(&self.pos(x).unwrap_or((9999, 0))) && !self.park(x) { return false; } } }
            let mut left: FxHashSet<u32> = FxHashSet::default();
            for &x in &mol { if !left.contains(&x) { let m = self.molecule(x); left.extend(m); work.push(x); } }
        }
        true
    }

    /// Plan how to get one atom of `el`, drawing on and adding to `pool`. Limited to `depth` nested reactions.
    fn plan(&self, el: u8, pool: &mut [i32; 17], depth: usize) -> Option<Make> {
        if pool[el as usize] > 0 { pool[el as usize] -= 1; return Some(Make::Have(el)); }
        if self.elements[el as usize] > 0 { return Some(Make::Have(el)); }
        if depth == 0 { return None; }
        for (r, ins, also) in reactions(el, self.wheel(ArmType::Wheel).is_some(), self.wheel(ArmType::Ravari).is_some()) {
            if !self.allowed.contains(&r.glyph) { continue; }
            let mut p2 = *pool;
            let kids: Option<Vec<Make>> = ins.iter().map(|&e| self.plan(e, &mut p2, depth - 1)).collect();
            if let Some(kids) = kids {
                for e in also { p2[e as usize] += 1; }
                *pool = p2;
                return Some(Make::React(r, kids));
            }
        }
        None
    }
    fn plan_atom(&self, el: u8) -> Option<Make> {
        let mut pool = [0; 17];
        for (_, a) in self.st.alive_atoms() { if self.is_loose(a) { pool[a.el as usize] += 1; } }
        (0..=MAX_DEPTH).find_map(|d| self.plan(el, &mut pool.clone(), d))
    }
    /// Carry out a plan; the atom it makes is reserved until the caller lets it go.
    fn make(&mut self, m: &Make) -> Option<u32> {
        match m {
            Make::Have(el) => {
                // the one nearest the bonders
                let site = self.bond_site().first().map_or((0, 0), |p| p.0);
                let loose = |s: &Self| s.st.alive_atoms().filter(|(_, a)| a.el == *el && s.is_loose(a)).min_by_key(|(_, a)| hex_dist(a.u - site.0, a.v - site.1)).map(|(_, a)| a.id);
                if loose(self).is_none() {
                    // an atom we set aside still sits on its input and keeps the next one from coming
                    let waiting: Vec<u32> = self.reserved.iter().copied().filter(|&x| self.pos(x).map_or(false, |h| self.is_input_cell(h)) && self.molecule(x).len() == 1).collect();
                    for x in waiting { if !self.park(x) { return None; } }
                }
                if loose(self).is_none() {
                    // inside a reagent still waiting on its input
                    let Some(inside) = self.st.alive_atoms().find(|(_, a)| a.el == *el && !self.reserved.contains(&a.id) && a.g == 0).map(|(_, a)| a.id) else { return self.fail("atom not there") };
                    if !self.take_apart(inside) { return None; }
                }
                let Some(id) = loose(self) else { return self.fail("atom not there") };
                self.reserved.insert(id);
                Some(id)
            }
            Make::React(r, kids) => {
                let mut ins = vec![];
                for k in kids { ins.push(self.make(k)?); }
                let cells = self.cells(r.glyph)?;
                if !self.clear(&cells, &ins) { return None; }
                if let Some(el) = r.spin {
                    let Some(arm) = self.wheel(if r.glyph == GlyphType::Dup { ArmType::Wheel } else { ArmType::Ravari }) else { return None };
                    if !self.spin(arm, cells[0], el) { return None; }
                }
                let n0 = self.st.ev.map_or(0, |e| e[r.glyph.idx()]);
                for (&c, &id) in r.cells.iter().zip(&ins) {
                    self.phase = "react";
                    if !self.place(&vec![(id, cells[c])]) { return None; }
                }
                if self.st.ev.map_or(0, |e| e[r.glyph.idx()]) == n0 { return self.fail("reaction did not fire"); }
                for id in ins { self.reserved.remove(&id); }
                // a metal left on the glyph would react again as soon as the quicksilver goes
                if r.glyph == GlyphType::Reject {
                    let metal = self.id_at(cells[0])?;
                    if !self.park(metal) { return None; }
                    let id = if r.result == 0 { metal } else { self.id_at(cells[1])? };
                    self.reserved.insert(id);
                    return Some(id);
                }
                let id = self.id_at(cells[r.result])?;
                self.reserved.insert(id);
                Some(id)
            }
        }
    }
    fn get_atom(&mut self, el: u8) -> Option<u32> {
        let Some(m) = self.plan_atom(el) else { return self.fail("no way to make an element") };
        self.make(&m)
    }
    /// Bring atom `y` (part of the molecule, or of the new `piece`) next to `x` on a bonding glyph; one the molecule fits
    /// as it lies first.
    fn bond(&mut self, mol: &[u32], x: u32, y: u32, off: Hex, pairs: &[(Hex, Hex)], piece: &[u32]) -> bool {
        let joined = piece.is_empty();
        let mut spots: Vec<(Hex, Hex)> = pairs.iter().flat_map(|&(a, b)| [(a, b), (b, a)]).collect();
        spots.sort_by_key(|&(a, b)| (b.0 - a.0, b.1 - a.1) != off);
        for (a, b) in spots.into_iter().take(4) {
            let px = self.pos(x).unwrap();
            let Some(pose) = self.pose_on(mol, x, (px.0 + off.0, px.1 + off.1), a, b) else { continue };
            let py = self.pos(y).unwrap();
            let Some(new) = piece.iter().map(|&id| self.pos(id).map(|h| (id, (h.0 + b.0 - py.0, h.1 + b.1 - py.1)))).collect::<Option<Pose>>() else { continue };
            let save = (self.st.clone(), self.tape.len());
            let single = |s: &mut Self, t: &Pose, last: bool| { s.phase = if t.len() == mol.len() && t.iter().all(|x| mol.contains(&x.0)) { "product to bonder" } else { "piece to bonder" }; s.bonds = last as u32; let ok = s.place(t); s.bonds = 0; ok };
            if single(self, &pose, joined) && (joined || single(self, &new, true)) { return true; }
            self.st = save.0.clone(); self.tape.truncate(save.1); self.forget(save.1);
            if !joined && single(self, &new, false) && single(self, &pose, true) { return true; }
            self.st = save.0; self.tape.truncate(save.1); self.forget(save.1);
        }
        self.why = "cannot bond";
        false
    }
    /// The next atom or fragment for cell `c`, as (cell, atom) pairs, set aside for this build.
    fn piece(&mut self, c: usize, el: u8, of: &[Option<usize>], frags: &[Fragment]) -> Option<Vec<(usize, u32)>> {
        let Some(k) = of[c] else { return Some(vec![(c, self.get_atom(el)?)]) };
        let g = &frags[k];
        let got: Option<Vec<u32>> = self.rt.inputs[g.input].iter().map(|h| self.id_at((h.u, h.v))).collect();
        let Some(got) = got else { return self.fail("reagent not on its input") };
        if self.molecule(got[0]).len() != got.len() || got.iter().any(|id| self.reserved.contains(id)) { return self.fail("reagent not on its input"); }
        self.reserved.extend(got.iter().copied());
        Some(g.cells.iter().copied().zip(got).collect())
    }
    /// Build one product and hand it in.
    fn build(&mut self, out: usize, rng: &mut Rng) -> Option<()> {
        // a polymer's six monomers are built as one long molecule
        let o = &self.rt.outputs[out];
        let want: Vec<Cell> = o.poly.as_ref().map_or_else(|| o.cells.clone(), |p| p.chain());
        let frags = self.fragments[out].clone();
        let cells: Vec<Hex> = want.iter().map(|c| (c.u, c.v)).collect();
        let n = want.len();
        let mut of = vec![None; n];
        for (k, g) in frags.iter().enumerate() { for &c in &g.cells { of[c] = Some(k); } }
        let brought = |i: usize, d: usize, t: bool| of[i].map_or(false, |k: usize| frags[k].bonds.contains(&(i, d, t)));
        let mut adj: Vec<Vec<(usize, u8)>> = vec![vec![]; n];
        for (i, c) in want.iter().enumerate() {
            for d in 0..3 {
                let Some(j) = cells.iter().position(|&h| h == (c.u + DIRS[d].0, c.v + DIRS[d].1)) else { continue };
                if c.b & (1 << d) != 0 && !brought(i, d, false) { adj[i].push((j, 0)); adj[j].push((i, 0)); }
                let t = tri_dir(c.t, d) as u8;
                if t != 0 && !brought(i, d, true) { adj[i].push((j, t)); adj[j].push((i, t)); }
            }
        }
        let group = |c: usize| -> Vec<usize> { of[c].map_or(vec![c], |k: usize| frags[k].cells.clone()) };
        // from the top row down, so that new atoms have nothing on their way up from the track
        let top = (0..n).max_by_key(|&i| (cells[i].1, rng.int(1000)))?;
        let mut order = group(top);
        let mut steps: Vec<(usize, usize, u8)> = vec![];
        let mut done_bonds: FxHashSet<(usize, usize, bool)> = FxHashSet::default();
        let mut fringe: Vec<(usize, usize, u8)> = order.iter().flat_map(|&i| adj[i].iter().map(move |&(j, b)| (i, j, b))).collect();
        while !fringe.is_empty() {
            if self.deadline.is_some_and(|t| Instant::now() >= t) { return self.fail("assembly budget"); }
            let k = (0..fringe.len()).max_by_key(|&k| { let (_, j, _) = fringe[k]; (order.contains(&j), cells[j].1, rng.int(1000)) })?;
            let (i, j, b) = fringe.swap_remove(k);
            if !done_bonds.insert((i.min(j), i.max(j), b != 0)) { continue; }
            steps.push((i, j, b));
            if !order.contains(&j) { for m in group(j) { order.push(m); fringe.extend(adj[m].iter().map(|&(t, b)| (m, t, b))); } }
        }
        if order.len() != n { return self.fail("product is not connected"); }
        let site = self.bond_site();
        let mut ids: Vec<Option<u32>> = vec![None; n];
        for (c, id) in self.piece(top, want[top].el, &of, &frags)? { ids[c] = Some(id); }
        for (i, j, colours) in steps {
            let xid = ids[i].unwrap();
            let got = if ids[j].is_none() { self.piece(j, want[j].el, &of, &frags)? } else { vec![] };
            let yid = got.iter().find(|p| p.0 == j).map_or(ids[j], |p| Some(p.1))?;
            let triplex: Vec<(Hex, Hex)> = if colours != 0 {
                let Some(c) = self.cells(GlyphType::Triplex) else { return self.fail("no triplex glyph") };
                [(2u8, 0usize, 1usize), (1, 1, 2), (4, 2, 0)].iter().filter(|t| colours & t.0 != 0).map(|t| (c[t.1], c[t.2])).collect()
            } else { vec![] };
            let mut piece: Vec<u32> = got.iter().map(|p| p.1).collect();
            for pairs in if colours != 0 { triplex.iter().map(std::slice::from_ref).collect::<Vec<_>>() } else { vec![&site[..]] } {
                let mol: Vec<u32> = ids.iter().flatten().copied().collect();
                let turn = self.frame(&ids, &cells).unwrap_or(0);
                let off = rot_hex(cells[j].0 - cells[i].0, cells[j].1 - cells[i].1, turn);
                if !self.bond(&mol, xid, yid, off, pairs, &piece) { return None; }
                for &(c, id) in &got { ids[c] = Some(id); }
                piece.clear();
            }
            if self.molecule(xid).len() < 2 { return self.fail("bond did not form"); }
        }
        let before = self.st.out_count[out];
        let pose: Pose = ids.iter().zip(&cells).map(|(id, &h)| (id.unwrap(), h)).collect();
        self.phase = "output";
        if !self.place(&pose) { self.why = "cannot reach the output"; return None; }
        if self.st.out_count[out] == before { return self.fail("product not accepted"); }
        for id in ids.into_iter().flatten() { self.reserved.remove(&id); }
        Some(())
    }
    /// By how much the molecule is turned against its place on the output, from any two of its atoms.
    fn frame(&self, ids: &[Option<u32>], cells: &[Hex]) -> Option<i32> {
        let found: Vec<(usize, u32)> = ids.iter().enumerate().filter_map(|(i, x)| x.map(|x| (i, x))).take(2).collect();
        if found.len() < 2 { return None; }
        let (a, b) = (found[0], found[1]);
        let d0 = (cells[b.0].0 - cells[a.0].0, cells[b.0].1 - cells[a.0].1);
        let (pa, pb) = (self.pos(a.1)?, self.pos(b.1)?);
        (0..6).find(|&r| rot_hex(d0.0, d0.1, r) == (pb.0 - pa.0, pb.1 - pa.1))
    }
    fn bond_site(&self) -> Vec<(Hex, Hex)> {
        let plain: Vec<(Hex, Hex)> = self.rt.glyphs.iter().filter(|g| g.kind == GlyphType::Bonder).map(|g| (g.cells[0], g.cells[1])).collect();
        if !plain.is_empty() { return plain; }
        self.cells(GlyphType::Multi).map_or(vec![], |c| (1..4).map(|i| (c[0], c[i])).collect())
    }
}

/// One piston on a straight track, stations on both sides, buffers after them, then the bonders and the outputs,
/// all above the track, with room for a growing product. Each reagent has its own unbonders.
#[allow(clippy::type_complexity)]
/// `gap`: free hexes after each part along a side of the track (1 as built; `foundry` also tries 0, so that arms ride
/// less between stations).
fn lay_out(p: &Puzzle, an: &Analysis, rng: &mut Rng, store: i32, zone: i32, gap: i32, near: bool, supply: u8) -> Option<(Solution, Vec<Hex>, Vec<Vec<Fragment>>, Vec<Vec<Hex>>)> {
    if !an.allowed_track || !an.arm_types.contains(&ArmType::Piston) { return None; }
    let mut sol = Solution::default();
    let mut occ: FxHashSet<u32> = (-8..600).map(|u| hex_key(u, 0)).collect();
    // a second piston on a track below the stations: it takes reagents apart and runs the conversions while the
    // first keeps to the product. Sequential as built; retiming overlaps the two
    // `supply` 1: its track far below (row -5), it hands atoms to the first piston on row -2.
    // `supply` 2, the feeder: its track right under the main one (row -1), stations a row lower. From there it reaches
    // the bonders' lower cells itself, so the first piston never has to leave the product
    // `supply` 3: both. The low arm (row -6) takes apart and converts, the feeder lifts atoms to the bonders, the
    // first piston moves the product: three stages
    let both = supply == 3 && near;
    const LOW_ROW: i32 = -6;
    let feeder = (supply == 2 || both) && near;
    let supply = supply > 0 && near;
    #[allow(non_snake_case)]
    let SUPPLY_ROW: i32 = if feeder { -1 } else { -5 };
    let low = feeder as i32;
    if supply { for u in -8..600 { occ.insert(hex_key(u, SUPPLY_ROW)); if both { occ.insert(hex_key(u, LOW_ROW)); } } }
    // buffers first, out of the way: atoms mostly travel from the stations to the bonders
    let reagents: i32 = an.reagents_used.iter().map(|&i| p.reagents[i].atoms.len() as i32).sum();
    // `near`: every station and the buffers go below the track, under the assembly area (products grow above it, so
    // that side is free): an atom is then a few hexes from the bonders, not a ride along the whole track
    let stored = if near { 1 } else { (reagents + 8) / 2 + store };
    let mut cursor = [stored, stored];
    let mut clearings: Vec<(Hex, i32)> = vec![];
    let take = |occ: &mut FxHashSet<u32>, cells: &[Hex]| { for &(u, v) in cells { occ.insert(hex_key(u, v)); } };
    // along the track, on either side, keeping the row next to the track free as a lane
    let put = |rng: &mut Rng, cells: &[Hex], glyph: bool, side: usize, turn: Option<i32>, occ: &mut FxHashSet<u32>, cursor: &mut [i32; 2]| -> Option<(i32, i32, i32)> {
        for _ in 0..24 {
            let rot = turn.unwrap_or_else(|| rng.int(6) as i32);
            let c = cells_at(cells, 0, 0, rot);
            let vs: Vec<i32> = c.iter().map(|h| if side == 0 { h.1 } else { -h.1 }).collect();
            let (lo, hi) = (*vs.iter().min()?, *vs.iter().max()?);
            if glyph && hi - lo > 2 { continue; }
            let base = if glyph && hi - lo == 2 { 1 } else { 2 } + if side == 1 { low } else { 0 };
            let dv = if side == 0 { base - lo } else { lo - base };
            let c = cells_at(cells, 0, dv, rot);
            let umin = c.iter().map(|h| h.0).min()?;
            let du = cursor[side] - umin;
            let c = cells_at(cells, du, dv, rot);
            cursor[side] = c.iter().map(|h| h.0).max()? + 1 + gap;
            take(occ, &c);
            return Some((du, dv, rot));
        }
        None
    };
    let span = |c: &[Hex]| c.iter().flat_map(|a| c.iter().map(move |b| hex_dist(a.0 - b.0, a.1 - b.1))).max().unwrap_or(0);
    let width = |m: &Molecule| span(&m.atoms.iter().map(|a| (a.u, a.v)).collect::<Vec<_>>());
    // the directions a molecule's bonds run in, lying the way `rot` turns it
    let axes = |m: &Molecule, rot: i32| -> Vec<i32> {
        let mut seen = [false; 3];
        for b in &m.bonds { let (a, c) = (&m.atoms[b.i], &m.atoms[b.j]); if let Some(d) = dir_of(c.u - a.u, c.v - a.v) { seen[(d as i32 + rot).rem_euclid(3) as usize] = true; } }
        (0..3).filter(|&r| seen[r as usize]).collect()
    };
    // each product the way it will lie: (turn, placed cells, whole chain)
    let mut lying = vec![];
    for m in &p.products {
        let hold = m.atoms.iter().find(|a| a.el == REPEAT);
        // a polymer's chain lies along the track where it can
        let flat: Vec<i32> = (0..6).filter(|&r| hold.map_or(true, |h| rot_hex(h.u, h.v, r).1 == 0)).collect();
        let rot = if flat.is_empty() { rng.int(6) as i32 } else { *rng.pick(&flat) };
        let placed = place_molecule(m, 0, 0, rot);
        let one: Vec<Cell> = placed.iter().copied().filter(|c| c.el != REPEAT).collect();
        let off = hold.map_or((0, 0), |h| rot_hex(h.u, h.v, rot));
        let reps = if hold.is_some() { 6 } else { 1 };
        let chain: Vec<Hex> = (0..reps).flat_map(|r| one.iter().map(move |c| (c.u + r * off.0, c.v + r * off.1))).collect();
        lying.push((rot, one, chain));
    }
    let radius = lying.iter().map(|l| span(&l.2)).max().unwrap_or(0) + 1;
    // reagents that fit into a product whole stay whole, and lie the way they will in it
    let mut order = an.reagents_used.clone();
    // a recipe can copy an element from a reagent it does not count on
    let held = |o: &[usize], e: u8| o.iter().any(|&i| p.reagents[i].atoms.iter().any(|a| a.el == e));
    for i in 0..p.reagents.len() {
        if !order.contains(&i) && p.products.iter().flat_map(|m| &m.atoms).any(|a| a.el != REPEAT && !held(&order, a.el) && p.reagents[i].atoms.iter().any(|b| b.el == a.el)) { order.push(i); }
    }
    order.sort_by_key(|&i| std::cmp::Reverse(p.reagents[i].atoms.len()));
    let mut turned: FxHashMap<usize, i32> = FxHashMap::default();
    let mut placed: Vec<Vec<(usize, Vec<Cell>)>> = vec![vec![]; lying.len()];
    for (out, (_, one, _)) in lying.iter().enumerate() {
        let mut used = vec![false; one.len()];
        for &i in order.iter().filter(|&&i| p.reagents[i].atoms.len() > 1) {
            let mut turns: Vec<i32> = turned.get(&i).map_or((0..6).collect(), |&r| vec![r]);
            rng.shuffle(&mut turns);
            for r in turns {
                let cells = place_molecule(&p.reagents[i], 0, 0, r);
                let mut hit = false;
                while let Some(map) = embed(&cells, one, &used) {
                    for &c in &map { used[c] = true; }
                    placed[out].push((i, map.iter().map(|&c| one[c]).zip(&cells).map(|(t, a)| Cell { b: a.b, t: a.t, ..t }).collect()));
                    hit = true;
                }
                if hit { turned.insert(i, r); break; }
            }
        }
    }
    // single atoms last, nearest the bonders: their atoms have the most trips to make; whole reagents after them
    order.sort_by_key(|&i| (turned.contains_key(&i), std::cmp::Reverse(p.reagents[i].atoms.len())));
    let skip = [GlyphType::Bonder, GlyphType::Multi, GlyphType::Unbonder, GlyphType::Triplex, GlyphType::Disposal];
    let mut glyphs: Vec<GlyphType> = glyph_list(rng, an, 0.0).into_iter().filter(|g| !skip.contains(g)).collect();
    // for waste, so that a round can end on a clean board (`near`: placed after the reagents, where waste turns up)
    if an.allowed(GlyphType::Disposal) && !near { glyphs.push(GlyphType::Disposal); }
    for g in glyphs {
        let side = if near { 1 } else { (cursor[1] <= cursor[0] + radius) as usize };
        let (u, v, rot) = put(rng, g.cells(), true, side, None, &mut occ, &mut cursor)?;
        sol.glyphs.push(GlyphPart { kind: g, u, v, rot });
        // a wheel next to its glyph, with its ring clear of everything
        let wheel = if g == GlyphType::Dup && an.wheel { Some(ArmType::Wheel) } else if g == GlyphType::Prolif && an.ravari { Some(ArmType::Ravari) } else { None };
        if let Some(k) = wheel {
            super::width::mount_wheel(&mut sol, &mut occ, rng, k, g)?;
            let hub = sol.arms.last()?.u;
            if !near { cursor[0] = cursor[0].max(hub + 3); }
            cursor[1] = cursor[1].max(hub + 3);
        }
    }
    // stretches a molecule must cross in one arm's hands
    let mut whole: Vec<(i32, i32)> = vec![];
    for i in order {
        let m = &p.reagents[i];
        let from = cursor[0].min(cursor[1]);
        let cells: Vec<Hex> = m.atoms.iter().map(|a| (a.u, a.v)).collect();
        // a whole reagent stays above the track, as the product does: it must not need turning to cross it
        let side = if turned.contains_key(&i) { 0 } else if near { 1 } else { (cursor[1] <= cursor[0] + radius) as usize };
        let (u, v, rot) = put(rng, &cells, false, side, turned.get(&i).copied(), &mut occ, &mut cursor)?;
        sol.inputs.push(IoPart { idx: i, u, v, rot });
        if m.atoms.len() > 1 && an.allowed(GlyphType::Unbonder) {
            let w = width(m);
            cursor[side] += w;
            for r in axes(m, rot) {
                let x = cursor[side] + 1;
                let at = (x, if side == 0 { 2 } else if r == 0 { -2 - low } else { -3 - low });
                let c = cells_at(GlyphType::Unbonder.cells(), at.0, at.1, r);
                take(&mut occ, &c);
                clearings.push((at, w + 1));
                sol.glyphs.push(GlyphPart { kind: GlyphType::Unbonder, u: at.0, v: at.1, rot: r });
                cursor[side] = x + 2 + gap;
            }
            cursor[side] += w;
        }
        if m.atoms.len() > 1 { whole.push((from, if turned.contains_key(&i) { i32::MAX } else { cursor[side] })); }
    }
    if near && an.allowed(GlyphType::Disposal) {
        let (u, v, rot) = put(rng, GlyphType::Disposal.cells(), true, 1, None, &mut occ, &mut cursor)?;
        sol.glyphs.push(GlyphPart { kind: GlyphType::Disposal, u, v, rot });
    }
    // products grow above the track, so only that side needs room; a product may hang out past the track's start
    let site = if near { cursor[0] + rng.range(2, radius + 1) } else { (cursor[0] + radius).max(cursor[1]) };
    // stray bonds are refused anyway, so molecules can often pass closer: each attempt tries its own spacing
    let gap = if zone > 0 { rng.range(3, radius + 1) } else { radius + 1 };
    // outputs: each turned at random, sitting above the track
    let mut x = site + lying.iter().flat_map(|l| l.1.iter().flat_map(|c| (0..6).filter(move |&d| c.b & (1 << d) != 0).map(|d| d % 3))).collect::<FxHashSet<_>>().len() as i32 * gap + 1;
    let plain = lying.iter().any(|l| l.1.iter().any(|c| c.b != 0));
    let triplex = lying.iter().any(|l| l.1.iter().any(|c| c.t != 0));
    let mut lie: Vec<i32> = vec![];
    for (i, (rot, one, chain)) in lying.iter().enumerate() {
        let (lo, left, right) = (chain.iter().map(|h| h.1).min()?, chain.iter().map(|h| h.0).min()?, chain.iter().map(|h| h.0).max()?);
        let (u, v) = (x - left, 2 - lo);
        take(&mut occ, &chain.iter().map(|h| (h.0 + u, h.1 + v)).collect::<Vec<_>>());
        sol.outputs.push(IoPart { idx: i, u, v, rot: *rot });
        for c in one { lie.extend((0..6).filter(|&d| c.b & (1 << d) != 0).map(|d| d % 3)); }
        x += right - left + gap;
    }
    let end = if near { (x + 1).max(cursor[1] + 6 + store) } else { x + 1 };
    let track = Track { hexes: (0..=end).map(|u| (u, 0)).collect() };
    let arm = ArmPart { kind: ArmType::Piston, u: 0, v: 0, rot: 0, len: 2, start: 0, tape: String::new(), track: Some(track.clone()) };
    let reach = reach_list(&arm);
    for u in (-8..0).chain(end + 1..600) { occ.remove(&hex_key(u, 0)); }
    if plain {
        lie.sort(); lie.dedup();
        let kind = if an.allowed(GlyphType::Bonder) { GlyphType::Bonder } else { GlyphType::Multi };
        if !an.allowed(kind) { return None; }
        let mut at = site;
        for r in if kind == GlyphType::Bonder { lie } else { vec![0] } {
            let c = cells_at(kind.cells(), at, 2, r);
            take(&mut occ, &c);
            sol.glyphs.push(GlyphPart { kind, u: at, v: 2, rot: r });
            // further apart than a molecule is wide, so one lying on a bonder is clear of the others
            at += gap;
        }
    }
    if triplex {
        if !an.allowed(GlyphType::Triplex) { return None; }
        let c = cells_at(GlyphType::Triplex.cells(), site, -3, 0);
        take(&mut occ, &c);
        sol.glyphs.push(GlyphPart { kind: GlyphType::Triplex, u: site, v: -3, rot: 0 });
    }
    let buffers: Vec<Hex> = reach.iter().copied().filter(|h| if near { h.0 > 0 && h.0 < end && h.1 == -2 } else { h.0 > 0 && h.0 < stored && h.1.abs() == 2 } && !occ.contains(&hex_key(h.0, h.1)) && clearings.iter().all(|&(c, r)| hex_dist(h.0 - c.0, h.1 - c.1) > r)).collect();
    // the track in zones with a piston each, cut where no molecule has to cross
    let mut cuts = vec![];
    // eight pistons at most, however much storage a puzzle needs
    let zone = if supply { 0 } else if zone > 0 { (zone + rng.range(-4, 4)).max(site / 8 + 1) } else { 0 };
    // back from the bonders, so that the first cut parts fetching from assembly
    let mut at = site - 2;
    while zone > 0 && at >= 4 {
        if let Some(w) = whole.iter().find(|w| w.0 < at && at <= w.1) { at = w.0; continue; }
        cuts.push(at);
        at -= zone;
    }
    cuts.reverse();
    let mut arms = vec![];
    for k in 0..=cuts.len() {
        let a = if k == 0 { 0 } else { cuts[k - 1] };
        let b = if k == cuts.len() { end } else { cuts[k] - 1 };
        arms.push(ArmPart { u: a, track: Some(Track { hexes: (a..=b).map(|u| (u, 0)).collect() }), ..arm.clone() });
    }
    if supply {
        // nothing may lie on its row: a tall reagent or a wheel's ring rules the supply arm out
        let last = cursor[1] + 3;
        let last = if feeder { end } else { last };
        let below = |u: i32, v: i32| if feeder { v == SUPPLY_ROW } else { v <= SUPPLY_ROW && u >= -2 && u <= last + 2 };
        let taken = sol.glyphs.iter().flat_map(|g| cells_at(g.kind.cells(), g.u, g.v, g.rot)).any(|h| below(h.0, h.1))
            || sol.inputs.iter().flat_map(|i| place_molecule(&p.reagents[i.idx], i.u, i.v, i.rot)).any(|c| below(c.u, c.v))
            || sol.arms.iter().any(|a| if feeder { (a.v - SUPPLY_ROW).abs() <= 1 } else { a.v - 1 <= SUPPLY_ROW });
        if taken { return None; }
        arms.push(ArmPart { u: 0, v: SUPPLY_ROW, track: Some(Track { hexes: (0..=last).map(|u| (u, SUPPLY_ROW)).collect() }), ..arm.clone() });
        if both {
            let last = end;
            let low = |v: i32| v <= LOW_ROW;
            let taken = sol.glyphs.iter().flat_map(|g| cells_at(g.kind.cells(), g.u, g.v, g.rot)).any(|h| low(h.1))
                || sol.inputs.iter().flat_map(|i| place_molecule(&p.reagents[i.idx], i.u, i.v, i.rot)).any(|c| low(c.v))
                || sol.arms.iter().any(|a| a.v - 1 <= LOW_ROW);
            if taken { return None; }
            arms.push(ArmPart { u: 0, v: LOW_ROW, track: Some(Track { hexes: (0..=last).map(|u| (u, LOW_ROW)).collect() }), ..arm.clone() });
        }
    }
    // with a low arm, buffers where it reaches (rows -3 and -4), so parking stays with it
    let buffers: Vec<Hex> = if both {
        let lowr = reach_list(arms.last()?);
        let b: Vec<Hex> = lowr.into_iter().filter(|h| h.0 > 0 && h.0 < end && (h.1 == -3 || h.1 == -4) && !occ.contains(&hex_key(h.0, h.1)) && clearings.iter().all(|&(c, r)| hex_dist(h.0 - c.0, h.1 - c.1) > r)).collect();
        if b.len() >= 6 { b } else { buffers }
    } else { buffers };
    let hand: Vec<Vec<Hex>> = arms.windows(2).map(|w| {
        let next = reach_list(&w[1]);
        let mut both: Vec<Hex> = reach_list(&w[0]).into_iter().filter(|h| next.contains(h) && h.1 != 0 && h.1 != SUPPLY_ROW && h.1 != LOW_ROW && !occ.contains(&hex_key(h.0, h.1))).collect();
        both.sort_by_key(|h| h.1.abs());
        both
    }).collect();
    for (k, a) in arms.into_iter().enumerate() { sol.arms.insert(k, a); }
    // whole reagents, per output; a polymer repeats its monomer's
    let mut fragments = vec![];
    for (out, (_, one, chain)) in lying.iter().enumerate() {
        let mut list = vec![];
        for rep in 0..chain.len() / one.len().max(1) {
            for (i, lies) in &placed[out] {
                let input = sol.inputs.iter().position(|x| x.idx == *i)?;
                let cells: Vec<usize> = lies.iter().map(|c| one.iter().position(|t| (t.u, t.v) == (c.u, c.v)).map(|k| k + rep * one.len())).collect::<Option<_>>()?;
                let bonds = lies.iter().zip(&cells).flat_map(|(c, &at)| (0..6).flat_map(move |d| [(c.b & (1 << d) != 0).then_some((at, d, false)), (tri_dir(c.t, d) != 0).then_some((at, d, true))]).flatten()).collect();
                list.push(Fragment { input, cells, bonds });
            }
        }
        fragments.push(list);
    }
    Some((sol, buffers, fragments, hand))
}

/// Write the plan out as one tape per arm, and cut each track down to the stretch its arm rides.
fn finish(sol: &mut Solution, plan: &[(u8, u8)]) {
    let n = sol.arms.len();
    let mut tapes = vec![vec![b'O'; plan.len()]; n];
    for (i, &(a, c)) in plan.iter().enumerate() { tapes[a as usize][i] = c; }
    // the simulator takes the period from the longest tape without its blanks: the arm that starts it must last
    if let (Some(&(a, _)), Some(end)) = (plan.first(), plan.len().checked_sub(1)) { if tapes[a as usize][end] == b'O' { tapes[a as usize][end] = b'r'; } }
    for (arm, t) in sol.arms.iter_mut().zip(&tapes) {
        arm.tape = t.iter().map(|&c| c as char).collect();
        if arm.kind != ArmType::Piston { continue; }
        let (mut at, mut hi) = (0i32, 0i32);
        for &c in t {
            at += match c { b'g' => 1, b't' => -1, _ => 0 };
            hi = hi.max(at);
        }
        if let Some(tr) = &mut arm.track { tr.hexes = tr.hexes[0..=(hi as usize).min(tr.hexes.len() - 1)].to_vec(); }
    }
    // pistons that never moved
    sol.arms.retain(|a| a.kind != ArmType::Piston || a.tape.bytes().any(|c| c != b'O'));
}

/// The analysis this solver works from: the other solvers cannot make polymers, this one needs only the chemistry
/// of one monomer.
pub fn analysis(p: &Puzzle) -> Analysis { analysis_of(p, crate::analyze_cached) }
/// The same with `analyze_finite` (waste may pile, bonds may come from reagents), for `foundry`.
pub fn analysis_finite(p: &Puzzle) -> Analysis { analysis_of(p, crate::analyze_finite) }
fn analysis_of(p: &Puzzle, analyze: fn(&Puzzle) -> Analysis) -> Analysis {
    let an = analyze(p);
    if an.supported || p.production || !p.products.iter().any(|m| m.atoms.iter().any(|a| a.el == REPEAT)) { return an; }
    let mut q = p.clone();
    q.unsupported_feature = None;
    for m in &mut q.products {
        let keep: Vec<usize> = (0..m.atoms.len()).filter(|&i| m.atoms[i].el != REPEAT).collect();
        let at = |i: usize| keep.iter().position(|&k| k == i);
        m.bonds = m.bonds.iter().filter_map(|b| Some(Bond { i: at(b.i)?, j: at(b.j)?, triplex: b.triplex, colors: b.colors })).collect();
        m.atoms = keep.iter().map(|&i| m.atoms[i].clone()).collect();
        m.open.clear();
    }
    analyze(&q)
}

pub struct Pipeline {
    pub(crate) stop_at: Option<Instant>,
    /// carries and cycles by purpose, of the last machine recorded
    pub spent: std::collections::BTreeMap<&'static str, (u32, u32)>, base: Base, tries: u64, fails: FxHashMap<&'static str, u32>, nodes: u64, store: i32, loops: u32, zone: i32, /// try tight layouts (no free hex between parts) on every other attempt
    pub tight: bool, /// buffers next to the bonders (`foundry`)
    pub near: bool, /// a second piston for the supply on some attempts (needs `near`), and a retimer for what is built
    pub supply: bool, /// for measuring: 1 every attempt with the low supply arm, 2 with the feeder
    pub(crate) guide: bool,
    pub(crate) proposal: Option<Vec<f32>>,
    pub(crate) collect: bool,
    pub force: u8, pub retime: Option<fn(&Puzzle, &Solution) -> Option<(Solution, Score)>> }
impl Pipeline {
    /// `zone`: hexes of track per piston, 0 for one piston on the whole track.
    pub fn new(p: &Puzzle, seed: u32, zone: i32) -> Pipeline { Pipeline::with_analysis(p, seed, zone, analysis(p)) }
    /// With a given analysis (`foundry` passes `analysis_finite`).
    pub fn with_analysis(p: &Puzzle, seed: u32, zone: i32, an: Analysis) -> Pipeline {
        let mut base = Base::new(p, seed);
        base.an = an;
        Pipeline { stop_at: None, guide: false, proposal: None, collect: false, spent: Default::default(), base, tries: 0, fails: FxHashMap::default(), nodes: 0, store: 0, loops: 0, zone, tight: false, near: false, supply: false, force: 0, retime: None }
    }
    /// One independent supervised example, including failed builds.
    pub fn label(p: &Puzzle, an: &Analysis, seed: u32, zone: i32, mode: u8) -> Option<(Vec<f32>,Option<Best>)> {
        let mut pipe = Self::with_analysis(p,seed,zone,an.clone());
        pipe.collect = true;
        pipe.near = true;
        pipe.supply = true;
        pipe.force = mode;
        pipe.tight = true;
        pipe.tries = (seed % 4) as u64;
        pipe.attempt();
        Some((pipe.proposal?,pipe.base.best))
    }

    fn attempt(&mut self) {
        self.tries += 1;
        let (p, an) = (self.base.p.clone(), self.base.an.clone());
        // `near` options by attempt: the old layout every fifth (a few puzzles only build on it), a supply arm on
        // half of the rest, lazy parking and kept waste in turn
        let t = self.tries;
        // coverage first: until there is a machine, the old layout and the plain new one in turn, no supply arms
        let none = self.base.best.is_none() && self.force == 0;
        let near = self.near && if none { t % 2 == 1 } else { t % 5 != 0 };
        let supply = near && self.supply && !none && ((t / 5) % 2 == 0 || self.force > 0);
        // which supply arms: low, feeder or both, in turn
        let mode: u8 = if !supply { 0 } else if self.force > 0 { self.force } else { [3, 1, 2][((t / 10) % 3) as usize] };
        let feeder = mode >= 2;
        let gap = if self.tight && t % 2 == 0 { 0 } else { 1 };
        let mut first_output = 0;
        self.proposal = None;
        let layout = if self.collect || self.guide {
            // Periodic unranked draws keep unusual geometries in the search.
            let count = if self.guide && t % 4 != 0 { 5 } else { 1 };
            let mut best = None;
            let mut high = f32::NEG_INFINITY;
            for k in 0..count {
                let zone = if k == 0 { self.zone } else { [0, 8, 16, 24][k-1] };
                let Some(candidate) = lay_out(&p, &an, &mut self.base.rng, self.store, zone, gap, near, mode) else { continue };
                if candidate.0.outputs.is_empty() { continue; }
                let first = self.base.rng.int(candidate.0.outputs.len());
                let x = super::guide::geometry(&candidate.0, first);
                let score = super::guide::rank(&p, &an, &x);
                if score > high {
                    first_output = first;
                    high = score;
                    self.proposal = Some(x);
                    best = Some(candidate);
                }
            }
            best
        } else {
            lay_out(&p, &an, &mut self.base.rng, self.store, self.zone, gap, near, mode)
        };
        let Some((mut sol, buffers, fragments, hand)) = layout else { *self.fails.entry("layout").or_default() += 1; return };
        let Some(mut plant) = Plant::new(&p, &an, &sol, buffers, fragments, hand) else { *self.fails.entry("compile").or_default() += 1; return };
        plant.deadline = self.stop_at;
        plant.lazy = near && t % 4 < 2;
        // supply arms first, the lowest first; the assembly arm (index 0) last
        if supply { plant.order.reverse(); }
        let (mut rng, target) = (crate::geom::Rng::new(self.base.rng.int(1 << 30) as u32 + 1), self.base.target);
        let wanted = an.recipe.as_ref().map_or(vec![1; p.products.len()], |r| r.product_counts.clone());
        let order: Vec<usize> = (first_output..plant.rt.outputs.len()).chain(0..first_output).flat_map(|o| vec![o; wanted.get(plant.rt.outputs[o].idx).copied().unwrap_or(1).max(1) as usize]).collect();
        let finished = |pl: &Plant| pl.st.done || pl.st.out_count.iter().all(|&c| c >= target);
        let start = plant.st.clone();
        let mut first = true;
        'run: while !finished(&plant) {
            if self.stop_at.is_some_and(|t| Instant::now() >= t) { return; }
            for &o in &order {
                if finished(&plant) { break 'run; }
                if plant.st.out_count[o] >= target { continue; }
                if plant.tape.len() as u32 > EvalOpts::stored().max_cycles { plant.why = "too long"; }
                if plant.tape.len() as u32 > EvalOpts::stored().max_cycles || plant.build(o, &mut rng).is_none() {
                    self.nodes += plant.nodes as u64;
                    // next time, room for the waste of the whole run, from how much this one left behind
                    if plant.why == "no buffer left" {
                        let done = plant.st.out_count.iter().sum::<u32>().max(1) as i32;
                        let left = plant.st.alive_atoms().count() as i32;
                        self.store = (self.store + 12).max(left * (target * plant.rt.outputs.len() as u32) as i32 / done / 2).min(400);
                    }
                    *self.fails.entry(if plant.why.is_empty() { "other" } else { plant.why }).or_default() += 1;
                    return;
                }
            }
            // a clean board after one round: that round is the whole program
            // (`near`, every other pair of attempts: waste stays in the buffers and all six rounds are written out)
            let keep_waste = near && t % 8 >= 4;
            if first && !keep_waste && !finished(&plant) && plant.dispose() && plant.close(&start) { self.loops += 1; break 'run; }
            first = false;
        }
        self.nodes += plant.nodes as u64;
        finish(&mut sol, &plant.tape);
        let r = evaluate(&p, &sol, EvalOpts::stored());
        self.base.evals += 1;
        // with a hook (`foundry`), the retimed machine competes: a supply arm pays only once the arms overlap
        let retimed = match (self.retime, r.score) { (Some(f), Some(s)) if supply || self.base.best.as_ref().map_or(true, |b| s.sum < b.score.sum * 3 / 2) => { self.base.evals += 1; f(&p, &sol).filter(|x| x.1.sum < s.sum) } _ => None };
        if let Some((s2, sc2)) = retimed { if self.base.record(&s2, sc2, if mode == 3 { "built with a supply and a feeder arm, retimed" } else if feeder { "built with a feeder arm, retimed" } else if supply { "built with a supply arm, retimed" } else { "built, retimed" }) { self.spent = plant.spent.clone(); } }
        match r.score { Some(s) => { if self.base.record(&sol, s, "built") { self.spent = plant.spent.clone(); } } None => *self.fails.entry(if r.cycles >= EvalOpts::stored().max_cycles { "too long" } else { "did not replay" }).or_default() += 1 }
    }
}
impl Solver for Pipeline {
    fn iterate(&mut self, ms: f64) { crate::slice_loop!(self, ms, self.attempt()); }
    fn base(&self) -> &Base { &self.base }
    fn base_mut(&mut self) -> &mut Base { &mut self.base }
    fn progress(&self) -> serde_json::Value {
        let mut f: Vec<_> = self.fails.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        f.sort_by_key(|x| std::cmp::Reverse(x.1));
        serde_json::json!({ "tries": self.tries, "loops": self.loops, "steps": self.nodes, "fails": f, "spent": self.spent })
    }
}

/// Pipeline and Evolution in turn: every new best machine goes to Evolution, whose splits and period tightening
/// overlap the arms. This is how polymers get optimised at all, since Evolution cannot start one by itself.
pub struct Squeezed { build: Pipeline, evo: super::evo3::Evo3, given: u32 }
impl Squeezed {
    pub fn new(p: &Puzzle, seed: u32, zone: i32) -> Squeezed {
        let build = Pipeline::new(p, seed, zone);
        let mut evo = super::evo3::Evo3::new(p, seed ^ 0x9e37_79b9, 6);
        evo.base_mut().an = build.base.an.clone();
        Squeezed { build, evo, given: u32::MAX }
    }
}
impl Solver for Squeezed {
    fn iterate(&mut self, ms: f64) {
        // building until there is a machine, then mostly Evolution
        let share = if self.build.base.best.is_some() { 0.15 } else { 1.0 };
        self.build.iterate(ms * share);
        if let Some(b) = self.build.base.best.as_ref().filter(|b| b.score.sum < self.given) {
            self.given = b.score.sum;
            let sol = b.sol.clone();
            self.evo.seed(&sol);
        }
        if share < 1.0 { self.evo.iterate(ms * (1.0 - share)); }
        // the best of both is this solver's result
        let found = self.evo.base().best.clone();
        if let Some(b) = found { self.build.base.record(&b.sol, b.score, &b.how); }
    }
    fn base(&self) -> &Base { &self.build.base }
    fn base_mut(&mut self) -> &mut Base { &mut self.build.base }
    fn seed(&mut self, sol: &Solution) { self.evo.seed(sol); }
    fn progress(&self) -> serde_json::Value { serde_json::json!({ "build": self.build.progress(), "evolution": self.evo.progress() }) }
}

// ---------------------------------------------------------------- moves for the network (docs/P3.md)

/// One construction step: carry a molecule to a pose, or turn a wheel one step.
#[derive(Clone, Debug)]
pub enum Move { Place(Pose), Turn(u8) }

/// A carry the network can be offered: atom `x` of its molecule onto `cell`, the molecule turned by `turn`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Carry { pub x: u32, pub cell: Hex, pub turn: u8 }

impl Plant {
    /// Molecules nothing holds, as atom ids; wheel atoms are not carried.
    pub(crate) fn loose_molecules(&self) -> Vec<Vec<u32>> {
        let mut seen = FxHashSet::default();
        let mut out = vec![];
        for (s, a) in self.st.alive_atoms() {
            if a.wheel || seen.contains(&s) { continue; }
            let c = self.st.component(s);
            seen.extend(c.iter().copied());
            if c.iter().any(|&x| self.st.atoms[x as usize].g != 0 || self.st.atoms[x as usize].wheel) { continue; }
            out.push(c.into_iter().map(|x| self.st.atoms[x as usize].id).collect());
        }
        out
    }
    /// Cells worth carrying an atom to: glyph cells, buffers and output cells.
    pub(crate) fn target_cells(&self) -> Vec<Hex> {
        let mut c: Vec<Hex> = self.rt.glyphs.iter().flat_map(|g| g.cells.iter().copied()).collect();
        c.extend(self.buffers.iter().copied());
        for o in &self.rt.outputs { c.extend(o.cells.iter().map(|x| (x.u, x.v))); }
        let mut seen = FxHashSet::default();
        c.retain(|h| seen.insert(*h));
        c
    }
    /// The pose of `mol` with atom `x` on `cell`, turned by `turn` about `x`.
    pub(crate) fn carry_pose(&self, mol: &[u32], c: Carry) -> Option<Pose> {
        let px = self.pos(c.x)?;
        mol.iter().map(|&id| { let h = self.pos(id)?; let (u, v) = rot_hex(h.0 - px.0, h.1 - px.1, c.turn as i32); Some((id, (c.cell.0 + u, c.cell.1 + v))) }).collect()
    }
    /// Every carry whose pose lands on free cells and moves something: the offers before the search checks them.
    fn carries(&self) -> Vec<(Carry, Pose)> {
        let cells = self.target_cells();
        let mut out = vec![];
        for mol in self.loose_molecules() {
            let turns = if mol.len() == 1 { 1 } else { 6 };
            for &x in &mol {
                for &cell in &cells {
                    for turn in 0..turns {
                        let c = Carry { x, cell, turn };
                        let Some(pose) = self.carry_pose(&mol, c) else { continue };
                        if pose.iter().all(|&(id, h)| self.pos(id) == Some(h)) { continue; }
                        if pose.iter().any(|&(_, h)| self.id_at(h).map_or(false, |o| !mol.contains(&o))) { continue; }
                        out.push((c, pose));
                    }
                }
            }
        }
        out
    }
    /// Carry out a move from the current board; the board and tape are left as they were when it fails.
    pub(crate) fn try_carry(&mut self, pose: &Pose) -> bool {
        let save = (self.st.clone(), self.tape.len());
        // one new bond on arrival, as Pipeline's own bonding moves: more would let a carry weld molecules on the way
        self.bonds = 1;
        let ok = self.place_now(pose);
        self.bonds = 0;
        if !ok { self.st = save.0; self.tape.truncate(save.1); }
        ok
    }
}

/// Stage A of docs/P3.md on one puzzle: Pipeline builds a machine with its moves logged; at every logged move the
/// offers are listed, the move is looked for among them, and the search checks up to `check` offers.
pub fn survey_moves(p: &Puzzle, seed: u32, tries: u32, check: usize) -> serde_json::Value {
    let an = analysis(p);
    let mut rng = Rng::new(seed.max(1));
    for t in 0..tries {
        let Some((sol, buffers, fragments, hand)) = lay_out(p, &an, &mut rng, 0, 0, 1, false, 0) else { continue };
        let Some(mut plant) = Plant::new(p, &an, &sol, buffers, fragments, hand) else { continue };
        plant.log = Some(vec![]);
        let mut brng = Rng::new(rng.int(1 << 30) as u32 + 1);
        let wanted = an.recipe.as_ref().map_or(vec![1; p.products.len()], |r| r.product_counts.clone());
        let order: Vec<usize> = (0..plant.rt.outputs.len()).flat_map(|o| vec![o; wanted.get(plant.rt.outputs[o].idx).copied().unwrap_or(1).max(1) as usize]).collect();
        // one round: every product once
        if !order.iter().all(|&o| plant.build(o, &mut brng).is_some()) { continue; }
        let log = plant.log.take().unwrap_or_default();
        let (mut found, mut places, mut turns, mut offers, mut checked, mut passed, mut nodes) = (0, 0, 0, 0usize, 0usize, 0usize, 0usize);
        let mut misses: Vec<String> = vec![];
        let t0 = std::time::Instant::now();
        for (st, mv, _) in &log {
            let Move::Place(pose) = mv else { turns += 1; continue };
            places += 1;
            plant.st = st.clone();
            let cs = plant.carries();
            offers += cs.len();
            let want: FxHashMap<u32, Hex> = pose.iter().copied().collect();
            // the move is offered when some carry moves its atoms where it does (the rest of the molecule may differ)
            if cs.iter().any(|(_, q)| want.iter().all(|(id, h)| q.iter().any(|(i, g)| i == id && g == h))) { found += 1; } else if misses.len() < 3 { misses.push(format!("{pose:?}")); }
            let n0 = plant.nodes;
            for (_, q) in cs.iter().take(check) {
                checked += 1;
                plant.st = st.clone();
                plant.tape.clear();
                if plant.try_carry(q) { passed += 1; }
            }
            nodes += plant.nodes - n0;
        }
        return serde_json::json!({ "puzzle": p.id, "try": t, "places": places, "turns": turns, "found": found, "offers_mean": offers as f64 / places.max(1) as f64,
            "checked": checked, "passed": passed, "ms_per_check": t0.elapsed().as_secs_f64() * 1e3 / checked.max(1) as f64, "nodes_per_check": nodes / checked.max(1), "misses": misses });
    }
    serde_json::json!({ "puzzle": p.id, "built": false })
}

/// One of Pipeline's layouts for `p`, from `seed`, with the plant that builds on it: the start of a macro episode.
pub(crate) fn macro_plant(p: &Puzzle, seed: u32) -> Option<(Solution, Plant)> {
    let an = analysis(p);
    if !an.supported { return None; }
    let mut rng = Rng::new(seed.max(1));
    for _ in 0..20 {
        let Some((sol, buffers, fragments, hand)) = lay_out(p, &an, &mut rng, 0, 0, 1, false, 0) else { continue };
        if let Some(plant) = Plant::new(p, &an, &sol, buffers, fragments, hand) { return Some((sol, plant)); }
    }
    None
}

/// Pipeline's whole build on a plant, as the moves it made: every product in turn until the target is met, or one
/// round when that leaves the board clean, as `Pipeline::attempt` does. None when the build fails.
pub(crate) fn pipeline_moves(p: &Puzzle, plant: &Plant, seed: u32) -> Option<(Vec<Move>, bool)> {
    let an = analysis(p);
    let mut plant = plant.clone();
    plant.log = Some(vec![]);
    let mut rng = Rng::new(seed.max(1));
    let target = plant.rt.target;
    let wanted = an.recipe.as_ref().map_or(vec![1; p.products.len()], |r| r.product_counts.clone());
    let order: Vec<usize> = (0..plant.rt.outputs.len()).flat_map(|o| vec![o; wanted.get(plant.rt.outputs[o].idx).copied().unwrap_or(1).max(1) as usize]).collect();
    let finished = |pl: &Plant| pl.st.done || pl.st.out_count.iter().all(|&c| c >= target);
    let start = plant.st.clone();
    let mut first = true;
    while !finished(&plant) {
        for &o in &order {
            if finished(&plant) { break; }
            if plant.st.out_count[o] >= target { continue; }
            if plant.tape.len() as u32 > EvalOpts::stored().max_cycles { return None; }
            plant.build(o, &mut rng)?;
        }
        if first && !finished(&plant) {
            // Pipeline closes the loop after a clean round: the moves of that round are the whole program
            let save = (plant.st.clone(), plant.tape.len(), plant.log.as_ref().map_or(0, |l| l.len()));
            if plant.dispose() && plant.close(&start) { return Some((plant.log?.into_iter().map(|m| m.1).collect(), true)); }
            plant.st = save.0; plant.tape.truncate(save.1); if let Some(l) = plant.log.as_mut() { l.truncate(save.2); }
        }
        first = false;
    }
    Some((plant.log?.into_iter().map(|m| m.1).collect(), false))
}
