//! Pipeline: builds a machine by construction, after the idea behind OpusSolver (gtw123, MIT): take the
//! reagents apart, convert single atoms, and put each product together one atom at a time.
//! One piston arm rides a long track past the stations. Reagents come apart at the left end, products are
//! built at the right end. Every step is "move this molecule to that pose", found by breadth-first search
//! over arm positions in the real simulator, so collisions and stray reactions rule a path out by themselves.
//! The chemistry takes no search and the tape needs no loop: it can simply make every product in turn.

use super::layout::*;
use super::*;
use crate::geom::*;
use crate::sim::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

const MOVES: [u8; 8] = *b"adqewsgt";
/// Longest tape, and the cycle limit when a machine is checked.
pub const MAX_CYCLES: u32 = 16000;
const SEARCH_NODES: usize = 5000;
const MAX_DEPTH: usize = 9;

type Hex = (i32, i32);
type Pose = Vec<(u32, Hex)>;

/// How to make an element: one already there, or a reaction on inputs made the same way.
#[derive(Clone, Debug)]
enum Make { Have(u8), React(Reaction, Vec<Make>) }
#[derive(Clone, Copy, Debug)]
struct Reaction { glyph: GlyphType, cells: &'static [usize], result: usize }

/// Glyph, cells its inputs go on, cell of the result we want, and what it gives: (input elements, cell -> element).
fn reactions(el: u8) -> Vec<(Reaction, Vec<u8>, Vec<u8>)> {
    use GlyphType as G;
    let mut out = vec![];
    if el == SALT { for c in 2..=5 { out.push((Reaction { glyph: G::Calc, cells: &[0], result: 0 }, vec![c], vec![])); } }
    if is_cardinal(el) {
        out.push((Reaction { glyph: G::Dup, cells: &[0, 1], result: 1 }, vec![el, SALT], vec![el]));
        let cell = match el { EARTH => 1, WATER => 2, FIRE => 3, _ => 4 };
        out.push((Reaction { glyph: G::Disp, cells: &[0], result: cell }, vec![QUINT], vec![EARTH, WATER, FIRE, AIR].into_iter().filter(|&e| e != el).collect()));
    }
    if el == VITAE || el == MORS { out.push((Reaction { glyph: G::Anim, cells: &[0, 1], result: if el == VITAE { 2 } else { 3 } }, vec![SALT, SALT], vec![if el == VITAE { MORS } else { VITAE }])); }
    if el == QUINT { out.push((Reaction { glyph: G::Unif, cells: &[1, 2, 3, 4], result: 0 }, vec![AIR, EARTH, FIRE, WATER], vec![])); }
    if is_metal(el) {
        if el < LEAD {
            out.push((Reaction { glyph: G::Proj, cells: &[0, 1], result: 1 }, vec![QS, el + 1], vec![]));
            out.push((Reaction { glyph: G::Purif, cells: &[0, 1], result: 2 }, vec![el + 1, el + 1], vec![]));
        }
        if el > GOLD { out.push((Reaction { glyph: G::Reject, cells: &[0], result: 0 }, vec![el - 1], vec![QS])); }
        out.push((Reaction { glyph: G::Prolif, cells: &[0, 1], result: 2 }, vec![el, QS], vec![el]));
    }
    if el == QS { for m in GOLD..LEAD { out.push((Reaction { glyph: G::Reject, cells: &[0], result: 1 }, vec![m], vec![m + 1])); } }
    out
}

struct Plant<'a> {
    p: &'a Puzzle,
    rt: Runtime,
    st: State,
    tape: Vec<u8>,
    reach: FxHashSet<u32>,
    buffers: Vec<Hex>,
    allowed: Vec<GlyphType>,
    elements: [i32; 17],
    reserved: FxHashSet<u32>,
    nodes: usize,
    why: &'static str,
}

impl<'a> Plant<'a> {
    fn new(p: &'a Puzzle, an: &Analysis, sol: &Solution, buffers: Vec<Hex>) -> Option<Plant<'a>> {
        let rt = compile(p, sol, CompileOpts { allow_empty: true, partial: false }).ok()?;
        let st = State::new(&rt, false, true);
        let reach = reach_list(&sol.arms[0]).into_iter().map(|h| hex_key(h.0, h.1)).collect();
        let mut elements = [0; 17];
        for i in &sol.inputs { for a in &p.reagents[i.idx].atoms { elements[a.el as usize] += 1; } }
        let rec = an.recipe.as_ref()?;
        let allowed = rt.glyphs.iter().map(|g| g.kind).filter(|&g| rec.count(g) > 0).collect();
        Some(Plant { p, rt, st, tape: vec![], reach, buffers, allowed, elements, reserved: FxHashSet::default(), nodes: 0, why: "" })
    }
    fn fail<T>(&mut self, why: &'static str) -> Option<T> { self.why = why; None }
    fn slot(&self, id: u32) -> Option<u32> { self.st.alive_atoms().find(|(_, a)| a.id == id).map(|(s, _)| s) }
    fn pos(&self, id: u32) -> Option<Hex> { self.slot(id).map(|s| { let a = self.st.atoms[s as usize]; (a.u, a.v) }) }
    fn id_at(&self, h: Hex) -> Option<u32> { self.st.at(h.0, h.1).map(|s| self.st.atoms[s as usize].id) }
    /// The whole molecule of an atom, as atom ids.
    fn molecule(&self, id: u32) -> Vec<u32> { self.slot(id).map_or(vec![], |s| self.st.component(s).into_iter().map(|x| self.st.atoms[x as usize].id).collect()) }
    fn step(&self, st: &State, act: u8) -> State { let mut n = st.clone(); n.step(&self.rt, Some(&[act])); n }

    /// Shortest arm paths from `from` to states that pass `goal`, nearest first. Nothing may react on the way.
    fn search(&mut self, from: &State, mol: &[u32], max: usize, goal: &mut dyn FnMut(&State) -> bool) -> Vec<(Vec<u8>, State)> {
        let ev0 = from.ev;
        let ends: Vec<u32> = mol.iter().copied().take(1).chain(mol.last().copied()).collect();
        let key = |s: &State| {
            let a = &s.arms[0];
            let mut k = vec![a.track_idx, a.rot, a.len];
            for &e in &ends { if let Some((_, x)) = s.alive_atoms().find(|(_, x)| x.id == e) { k.push(x.u); k.push(x.v); } }
            k
        };
        let mut found = vec![];
        let mut seen: FxHashSet<Vec<i32>> = FxHashSet::default();
        seen.insert(key(from));
        let mut nodes: Vec<(u32, u8)> = vec![(0, 0)];
        let mut q: VecDeque<(u32, State)> = VecDeque::from([(0, from.clone())]);
        let path = |nodes: &[(u32, u8)], mut i: u32| { let mut p = vec![]; while i != 0 { p.push(nodes[i as usize].1); i = nodes[i as usize].0; } p.reverse(); p };
        if goal(from) { found.push((vec![], from.clone())); if found.len() >= max { return found; } }
        while let Some((i, s)) = q.pop_front() {
            if nodes.len() > SEARCH_NODES { break; }
            for act in MOVES {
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
    fn commit(&mut self, acts: &[u8]) { self.tape.extend_from_slice(acts); }
    /// Move a molecule so each of its atoms lands on its hex, and let go.
    fn place(&mut self, target: &Pose) -> bool {
        if target.iter().all(|&(id, h)| self.pos(id) == Some(h)) { return true; }
        let ids: Vec<u32> = target.iter().map(|t| t.0).collect();
        if target.iter().any(|&(_, h)| self.id_at(h).map_or(false, |x| !ids.contains(&x))) { self.why = "target taken"; return false; }
        let grips: FxHashMap<Hex, u32> = target.iter().filter(|t| self.reach.contains(&hex_key(t.1 .0, t.1 .1))).filter_map(|t| self.pos(t.0).map(|h| (h, t.0))).collect();
        if grips.is_empty() { self.why = "target out of reach"; return false; }
        let st = self.st.clone();
        let arm = self.rt.arms[0].clone();
        let hexes: FxHashSet<Hex> = grips.keys().copied().collect();
        let mut seen = FxHashSet::default();
        let starts = self.search(&st, &[], 6, &mut |s| { let g = State::grip_pos(&arm, &s.arms[0], 0); hexes.contains(&g) && seen.insert(g) });
        for (mut path, s) in starts {
            let held = self.step(&s, b'f');
            if held.err.is_some() { continue; }
            let want: FxHashMap<u32, Hex> = target.iter().copied().collect();
            let done = |s: &State| want.iter().all(|(&id, &h)| s.alive_atoms().any(|(_, a)| a.id == id && (a.u, a.v) == h));
            let got = self.search(&held, &ids, 1, &mut |s| done(s));
            let Some((rest, end)) = got.into_iter().next() else { continue };
            let free = self.step(&end, b'r');
            if free.err.is_some() { continue; }
            path.push(b'f'); path.extend(rest); path.push(b'r');
            self.commit(&path);
            self.st = free;
            return true;
        }
        self.why = "no path";
        false
    }
    fn is_loose(&self, a: &Atom) -> bool { a.b == 0 && a.t == 0 && a.g == 0 && a.link == NO_ATOM && !a.wheel && !self.reserved.contains(&a.id) }
    fn is_input_cell(&self, h: Hex) -> bool { self.rt.inputs.iter().any(|c| c.iter().any(|x| (x.u, x.v) == h)) }
    /// Put a single atom on the nearest free buffer hex.
    fn park(&mut self, id: u32) -> bool {
        let Some(h) = self.pos(id) else { return false };
        let mut free: Vec<Hex> = self.buffers.iter().copied().filter(|b| self.st.at(b.0, b.1).is_none()).collect();
        free.sort_by_key(|b| hex_dist(b.0 - h.0, b.1 - h.1));
        if free.is_empty() { self.why = "no buffer left"; return false; }
        free.iter().take(4).any(|&b| self.place(&vec![(id, b)]))
    }
    /// Take everything off these cells, apart from the atoms in `keep`.
    fn clear(&mut self, cells: &[Hex], keep: &[u32]) -> bool {
        for &c in cells {
            let Some(id) = self.id_at(c) else { continue };
            if keep.contains(&id) { continue; }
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
        let Some(un) = self.cells(GlyphType::Unbonder) else { return self.fail::<()>("no unbonder").is_some() };
        let mut work = vec![id];
        while let Some(id) = work.pop() {
            let mol = self.molecule(id);
            if mol.is_empty() { continue; }
            if mol.len() == 1 { continue; }
            // a leaf first: a bond that splits a molecule leaves one single atom, which can go to a buffer
            let mut pairs: Vec<(usize, u32, Hex)> = vec![];
            for &x in &mol { let bs = self.bonded(x); for &h in &bs { pairs.push((self.bonded(self.id_at(h).unwrap_or(0)).len().min(bs.len()), x, h)); } }
            pairs.sort_by_key(|p| p.0);
            let first = pairs[0].0;
            let mut done = false;
            for &(_, x, y) in pairs.iter().filter(|p| p.0 == first).take(4) {
                for (a, b) in [(un[0], un[1]), (un[1], un[0])] {
                    let Some(pose) = self.pose_on(&mol, x, y, a, b) else { continue };
                    if self.place(&pose) { done = true; break; }
                }
                if done { break; }
            }
            if !done { self.why = "cannot reach the unbonder"; return false; }
            for &x in &mol { if self.molecule(x).len() == 1 && un.contains(&self.pos(x).unwrap_or((9999, 0))) && !self.park(x) { return false; } }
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
        for (r, ins, also) in reactions(el) {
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
                let loose = |s: &Self| s.st.alive_atoms().find(|(_, a)| a.el == *el && s.is_loose(a)).map(|(_, a)| a.id);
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
                let n0 = self.st.ev.map_or(0, |e| e[r.glyph.idx()]);
                for (&c, &id) in r.cells.iter().zip(&ins) {
                    if !self.place(&vec![(id, cells[c])]) { return None; }
                }
                if self.st.ev.map_or(0, |e| e[r.glyph.idx()]) == n0 { return self.fail("reaction did not fire"); }
                for id in ins { self.reserved.remove(&id); }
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
    /// Bring atom `y` (new or part of the molecule) next to `x` on a bonding glyph.
    fn bond(&mut self, mol: &[u32], x: u32, y: u32, off: Hex, pair: (Hex, Hex), rng: &mut Rng) -> bool {
        let (a, b) = if rng.chance(0.5) { pair } else { (pair.1, pair.0) };
        let joined = mol.contains(&y);
        for (a, b) in [(a, b), (b, a)] {
            let px = self.pos(x).unwrap();
            let Some(pose) = self.pose_on(mol, x, (px.0 + off.0, px.1 + off.1), a, b) else { continue };
            let save = (self.st.clone(), self.tape.len());
            if self.place(&pose) && (joined || self.place(&vec![(y, b)])) { return true; }
            self.st = save.0.clone(); self.tape.truncate(save.1);
            if !joined && self.place(&vec![(y, b)]) && self.place(&pose) { return true; }
            self.st = save.0; self.tape.truncate(save.1);
        }
        self.why = "cannot bond";
        false
    }
    /// Build one product and hand it in.
    fn build(&mut self, out: usize, rng: &mut Rng) -> Option<()> {
        let idx = self.rt.outputs[out].idx;
        let m = &self.p.products[idx];
        let n = m.atoms.len();
        let mut adj: Vec<Vec<(usize, u8)>> = vec![vec![]; n];
        for b in &m.bonds { let c = if b.triplex { b.colors } else { 0 }; adj[b.i].push((b.j, c)); adj[b.j].push((b.i, c)); }
        // grow from a random atom; ring bonds are made once both ends are in place
        let mut order = vec![rng.int(n)];
        let mut ids: Vec<Option<u32>> = vec![None; n];
        let mut steps: Vec<(usize, usize, u8)> = vec![];
        let mut done_bonds: FxHashSet<(usize, usize)> = FxHashSet::default();
        let mut fringe: Vec<(usize, usize, u8)> = adj[order[0]].iter().map(|&(j, b)| (order[0], j, b)).collect();
        while !fringe.is_empty() {
            let k = rng.int(fringe.len());
            let (i, j, b) = fringe.swap_remove(k);
            if done_bonds.contains(&(i.min(j), i.max(j))) { continue; }
            done_bonds.insert((i.min(j), i.max(j)));
            steps.push((i, j, b));
            if !order.contains(&j) { order.push(j); fringe.extend(adj[j].iter().map(|&(t, b)| (j, t, b))); }
        }
        if order.len() != n { return self.fail("product is not connected"); }
        let root = order[0];
        let site = self.bond_site();
        let first = self.get_atom(m.atoms[root].el)?;
        ids[root] = Some(first);
        for (i, j, colours) in steps {
            let (ai, aj) = (&m.atoms[i], &m.atoms[j]);
            let xid = ids[i].unwrap();
            let new = ids[j].is_none();
            let yid = if new { let id = self.get_atom(aj.el)?; id } else { ids[j].unwrap() };
            let pairs: Vec<(Hex, Hex)> = if colours != 0 {
                let Some(c) = self.cells(GlyphType::Triplex) else { return self.fail("no triplex glyph") };
                [(2u8, 0usize, 1usize), (1, 1, 2), (4, 2, 0)].iter().filter(|t| colours & t.0 != 0).map(|t| (c[t.1], c[t.2])).collect()
            } else { vec![site[rng.int(site.len())]] };
            for pair in pairs {
                // the product's frame turned to how the molecule lies now
                let mol: Vec<u32> = ids.iter().flatten().copied().collect();
                let turn = self.frame(&ids, idx).unwrap_or(0);
                let off = rot_hex(aj.u - ai.u, aj.v - ai.v, turn);
                if !self.bond(&mol, xid, yid, off, pair, rng) { return None; }
                ids[j] = Some(yid);
            }
            if self.molecule(xid).len() < 2 { return self.fail("bond did not form"); }
        }
        let before = self.st.out_count[out];
        let pose: Pose = ids.iter().zip(&self.rt.outputs[out].cells).map(|(id, c)| (id.unwrap(), (c.u, c.v))).collect();
        if !self.place(&pose) { self.why = "cannot reach the output"; return None; }
        if self.st.out_count[out] == before { return self.fail("product not accepted"); }
        for id in ids.into_iter().flatten() { self.reserved.remove(&id); }
        Some(())
    }
    /// By how much the molecule is turned against the product, from any two of its atoms.
    fn frame(&self, ids: &[Option<u32>], idx: usize) -> Option<i32> {
        let m = &self.p.products[idx];
        let found: Vec<(usize, u32)> = ids.iter().enumerate().filter_map(|(i, x)| x.map(|x| (i, x))).take(2).collect();
        if found.len() < 2 { return None; }
        let (a, b) = (found[0], found[1]);
        let d0 = (m.atoms[b.0].u - m.atoms[a.0].u, m.atoms[b.0].v - m.atoms[a.0].v);
        let (pa, pb) = (self.pos(a.1)?, self.pos(b.1)?);
        (0..6).find(|&r| rot_hex(d0.0, d0.1, r) == (pb.0 - pa.0, pb.1 - pa.1))
    }
    fn bond_site(&self) -> Vec<(Hex, Hex)> {
        if let Some(c) = self.cells(GlyphType::Bonder) { return vec![(c[0], c[1])]; }
        self.cells(GlyphType::Multi).map_or(vec![], |c| (1..4).map(|i| (c[0], c[i])).collect())
    }
}

/// One piston on a straight track: stations, inputs and buffers along it, a free area at each end.
fn lay_out(p: &Puzzle, an: &Analysis, rng: &mut Rng) -> Option<(Solution, Vec<Hex>)> {
    if !an.allowed_track || !an.arm_types.contains(&ArmType::Piston) { return None; }
    let mut sol = Solution::default();
    let mut occ: FxHashSet<u32> = FxHashSet::default();
    let split = an.reagents_used.iter().any(|&i| p.reagents[i].atoms.len() > 1);
    let mut cursor = if split { [4i32, 4] } else { [1, 1] };
    let take = |occ: &mut FxHashSet<u32>, cells: &[Hex]| { for &(u, v) in cells { occ.insert(hex_key(u, v)); } };
    // along the track, on either side, keeping the row next to the track free as a lane
    let put = |rng: &mut Rng, cells: &[Hex], glyph: bool, occ: &mut FxHashSet<u32>, cursor: &mut [i32; 2]| -> Option<(i32, i32, i32)> {
        let side = rng.int(2);
        for _ in 0..24 {
            let rot = rng.int(6) as i32;
            let c = cells_at(cells, 0, 0, rot);
            let vs: Vec<i32> = c.iter().map(|h| if side == 0 { h.1 } else { -h.1 }).collect();
            let (lo, hi) = (*vs.iter().min()?, *vs.iter().max()?);
            if glyph && hi - lo > 2 { continue; }
            let base = if glyph && hi - lo == 2 { 1 } else { 2 };
            let dv = if side == 0 { base - lo } else { lo - base };
            let c = cells_at(cells, 0, dv, rot);
            let umin = c.iter().map(|h| h.0).min()?;
            let du = cursor[side] - umin;
            let c = cells_at(cells, du, dv, rot);
            cursor[side] = c.iter().map(|h| h.0).max()? + 2;
            take(occ, &c);
            return Some((du, dv, rot));
        }
        None
    };
    for &i in &an.reagents_used {
        let cells: Vec<Hex> = p.reagents[i].atoms.iter().map(|a| (a.u, a.v)).collect();
        let (u, v, rot) = put(rng, &cells, false, &mut occ, &mut cursor)?;
        sol.inputs.push(IoPart { idx: i, u, v, rot });
    }
    let bondless = [GlyphType::Bonder, GlyphType::Multi, GlyphType::Unbonder, GlyphType::Triplex, GlyphType::Disposal];
    for g in glyph_list(rng, an, 0.0).into_iter().filter(|g| !bondless.contains(g)) {
        let (u, v, rot) = put(rng, g.cells(), true, &mut occ, &mut cursor)?;
        sol.glyphs.push(GlyphPart { kind: g, u, v, rot });
    }
    let radius = p.products.iter().map(|m| m.atoms.iter().map(|a| hex_dist(a.u - m.atoms[0].u, a.v - m.atoms[0].v)).max().unwrap_or(0)).max().unwrap_or(0) + 1;
    let atoms = p.products.iter().map(|m| m.atoms.len() as i32).max().unwrap_or(1);
    let stations = cursor[0].max(cursor[1]);
    let store = (atoms + 4).max(8);
    let end = stations + store / 3 + radius;
    let track = Track { hexes: (0..=end).map(|u| (u, 0)).collect() };
    let arm = ArmPart { kind: ArmType::Piston, u: 0, v: 0, rot: 0, len: 2, start: 0, tape: String::new(), track: Some(track.clone()) };
    let reach = reach_list(&arm);
    take(&mut occ, &track.hexes);
    let near = |rng: &mut Rng, g: GlyphType, at: i32, occ: &mut FxHashSet<u32>| -> Option<GlyphPart> {
        let spots: Vec<Hex> = reach.iter().copied().filter(|h| (h.0 - at).abs() <= 3).collect();
        for _ in 0..60 {
            let (h, rot) = (*rng.pick(&spots), rng.int(6) as i32);
            let c = cells_at(g.cells(), h.0, h.1, rot);
            if c.iter().all(|x| !occ.contains(&hex_key(x.0, x.1)) && reach.contains(x)) { take(occ, &c); return Some(GlyphPart { kind: g, u: h.0, v: h.1, rot }); }
        }
        None
    };
    if an.allowed(GlyphType::Bonder) && p.products.iter().any(|m| m.bonds.iter().any(|b| !b.triplex)) {
        let g = near(rng, GlyphType::Bonder, end, &mut occ)?; sol.glyphs.push(g);
    } else if p.products.iter().any(|m| m.bonds.iter().any(|b| !b.triplex)) {
        let g = near(rng, GlyphType::Multi, end, &mut occ)?; sol.glyphs.push(g);
    }
    if p.products.iter().any(|m| m.bonds.iter().any(|b| b.triplex)) { let g = near(rng, GlyphType::Triplex, end, &mut occ)?; sol.glyphs.push(g); }
    if split { let g = near(rng, GlyphType::Unbonder, 0, &mut occ)?; sol.glyphs.push(g); }
    for i in 0..p.products.len() {
        let cells: Vec<Hex> = p.products[i].atoms.iter().map(|a| (a.u, a.v)).collect();
        let spots: Vec<Hex> = reach.iter().copied().filter(|h| h.0 >= end - 3).collect();
        let (u, v, rot) = place_anchored(rng, &cells, &spots, &mut occ, 200, None, false)?;
        sol.outputs.push(IoPart { idx: i, u, v, rot });
    }
    let buffers: Vec<Hex> = reach.iter().copied().filter(|h| h.0 > 0 && h.0 < end - radius && h.1.abs() >= 2 && !occ.contains(&hex_key(h.0, h.1))).collect();
    sol.arms.push(arm);
    Some((sol, buffers))
}

pub struct Pipeline { base: Base, tries: u64, fails: FxHashMap<&'static str, u32>, nodes: u64 }
impl Pipeline {
    pub fn new(p: &Puzzle, seed: u32) -> Pipeline { Pipeline { base: Base::new(p, seed), tries: 0, fails: FxHashMap::default(), nodes: 0 } }
    fn attempt(&mut self) {
        self.tries += 1;
        let (p, an) = (self.base.p.clone(), self.base.an.clone());
        let Some((mut sol, buffers)) = lay_out(&p, &an, &mut self.base.rng) else { *self.fails.entry("layout").or_default() += 1; return };
        let Some(mut plant) = Plant::new(&p, &an, &sol, buffers) else { *self.fails.entry("compile").or_default() += 1; return };
        let (mut rng, target) = (crate::geom::Rng::new(self.base.rng.int(1 << 30) as u32 + 1), self.base.target);
        let wanted = an.recipe.as_ref().map_or(vec![1; p.products.len()], |r| r.product_counts.clone());
        let order: Vec<usize> = (0..plant.rt.outputs.len()).flat_map(|o| vec![o; wanted.get(plant.rt.outputs[o].idx).copied().unwrap_or(1).max(1) as usize]).collect();
        let finished = |pl: &Plant| pl.st.done || pl.st.out_count.iter().all(|&c| c >= target);
        'run: while !finished(&plant) {
            for &o in &order {
                if finished(&plant) { break 'run; }
                if plant.st.out_count[o] >= target { continue; }
                if plant.tape.len() as u32 > MAX_CYCLES { plant.why = "too long"; }
                if plant.tape.len() as u32 > MAX_CYCLES || plant.build(o, &mut rng).is_none() {
                    self.nodes += plant.nodes as u64;
                    *self.fails.entry(if plant.why.is_empty() { "other" } else { plant.why }).or_default() += 1;
                    return;
                }
            }
        }
        self.nodes += plant.nodes as u64;
        sol.arms[0].tape = plant.tape.iter().map(|&c| c as char).collect();
        let r = evaluate(&p, &sol, EvalOpts { max_cycles: MAX_CYCLES, ..Default::default() });
        self.base.evals += 1;
        match r.score { Some(s) => { self.base.record(&sol, s, "built"); } None => *self.fails.entry("did not replay").or_default() += 1 }
    }
}
impl Solver for Pipeline {
    fn iterate(&mut self, ms: f64) { crate::slice_loop!(self, ms, self.attempt()); }
    fn base(&self) -> &Base { &self.base }
    fn base_mut(&mut self) -> &mut Base { &mut self.base }
    fn progress(&self) -> serde_json::Value {
        let mut f: Vec<_> = self.fails.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        f.sort_by_key(|x| std::cmp::Reverse(x.1));
        serde_json::json!({ "tries": self.tries, "steps": self.nodes, "fails": f })
    }
}
