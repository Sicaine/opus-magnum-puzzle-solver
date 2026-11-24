//! The simulator: compile a solution against a puzzle, then step cycles following omsim's rules
//! (two half-cycles; continuous collision checks during motion; glyphs, spawns and outputs after
//! each half-cycle). Port of the JS engine; the differential test keeps both in agreement.

use crate::chem::*;
use crate::geom::*;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------- solution format (same JSON as the web page)
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Track { pub hexes: Vec<(i32, i32)> }

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ArmPart {
    #[serde(rename = "type")] pub kind: ArmType,
    pub u: i32, pub v: i32, pub rot: i32, pub len: i32,
    #[serde(default)] pub start: i32,
    #[serde(default)] pub tape: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub track: Option<Track>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GlyphPart { #[serde(rename = "type")] pub kind: GlyphType, pub u: i32, pub v: i32, pub rot: i32 }
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct IoPart { pub idx: usize, pub u: i32, pub v: i32, pub rot: i32 }
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Solution {
    pub arms: Vec<ArmPart>,
    #[serde(default)] pub glyphs: Vec<GlyphPart>,
    #[serde(default)] pub inputs: Vec<IoPart>,
    #[serde(default)] pub outputs: Vec<IoPart>,
    /// track hexes no arm rides: only records have them, and they still cost gold and take room
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub spare_track: Vec<(i32, i32)>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Score { pub cost: u32, pub cycles: u32, pub area: u32, pub instr: u32, pub sum: u32 }

// ---------------------------------------------------------------- compiled runtime
#[derive(Clone, Debug)]
pub struct RtTrack { pub hexes: Vec<(i32, i32)>, pub looped: bool }
#[derive(Clone, Debug)]
pub struct RtArm { pub kind: ArmType, pub grips: &'static [i32], pub piston: bool, pub u: i32, pub v: i32, pub rot: i32, pub len: i32, pub start: i32, pub tape: Vec<u8>, pub halts: bool, pub track: Option<RtTrack>, pub track_idx: i32 }
#[derive(Clone, Debug)]
pub struct RtGlyph { pub kind: GlyphType, pub cells: Vec<(i32, i32)>, pub d: usize }
#[derive(Clone, Debug)]
pub struct RtOutput { pub cells: Vec<Cell>, pub map: FxHashMap<u32, Cell>, pub idx: usize, pub poly: Option<Polymer> }
/// An output that is not consumed: the chain stays and each new monomer that checks out counts.
#[derive(Clone, Debug)]
pub struct Polymer { center: (i32, i32), origin: (i32, i32), du: (i32, i32), dv: (i32, i32), width: i32, atoms: Vec<Cell>, n: usize, min_v: i32, rows: Vec<(i32, i32)>, ends: Vec<(i32, i32)> }
const NO_LIMIT: (i32, i32) = (i32::MIN, i32::MAX);
impl Polymer {
    fn new(cells: &[Cell], u: i32, v: i32) -> Option<Polymer> {
        let holder = cells.iter().find(|c| c.el == REPEAT)?;
        let first: Vec<Cell> = cells.iter().copied().filter(|c| c.el != REPEAT).collect();
        fn gcd(a: i32, b: i32) -> i32 { if b == 0 { a } else { gcd(b, a % b) } }
        let origin = (u, v);
        let off = (holder.u - u, holder.v - v);
        let g = gcd(off.0, off.1).abs();
        if g == 0 { return None; }
        let du = (off.0 / g, off.1 / g);
        let dv = (-du.1, du.0 + du.1);
        let center = first.iter().find(|c| (c.u, c.v) == (u, v)).or(first.first()).map(|c| (c.u, c.v))?;
        let mut p = Polymer { center, origin, du, dv, width: 0, atoms: vec![], n: first.len(), min_v: 0, rows: vec![], ends: vec![] };
        p.width = p.local(holder.u, holder.v).0;
        for r in 0..6 { for c in &first { p.atoms.push(Cell { u: c.u + r * off.0, v: c.v + r * off.1, ..*c }); } }
        // bonds between monomers are only written on one side
        for i in 0..p.atoms.len() { for j in i + 1..p.atoms.len() {
            let (a, b) = (p.atoms[i], p.atoms[j]);
            let Some(d) = DIRS.iter().position(|&x| x == (b.u - a.u, b.v - a.v)) else { continue };
            let e = (d + 3) % 6;
            p.atoms[j].b |= ((a.b >> d) & 1) << e;
            p.atoms[j].t |= ((a.t >> (3 * d)) & 7) << (3 * e);
        }}
        // where the sixth monomer's bonds to the next one point, or one past the chain
        for c in &first { for d in 0..6 {
            if c.b & (1 << d) == 0 && tri_dir(c.t, d) == 0 { continue; }
            let at = (c.u + DIRS[d].0 - off.0, c.v + DIRS[d].1 - off.1);
            if first.iter().any(|q| (q.u, q.v) == at) { p.ends.push((at.0 + 6 * off.0, at.1 + 6 * off.1)); }
        }}
        if p.ends.is_empty() { p.ends.push((holder.u + 5 * off.0, holder.v + 5 * off.1)); }
        let vs: Vec<i32> = p.atoms.iter().map(|c| p.local(c.u, c.v).1).collect();
        p.min_v = *vs.iter().min()?;
        p.rows = vec![(i32::MAX, i32::MIN); (vs.iter().max()? - p.min_v + 1) as usize];
        for i in 0..first.len() {
            let a = p.local(first[i].u, first[i].v);
            for c in &first[i + 1..] {
                if !DIRS.contains(&(c.u - first[i].u, c.v - first[i].v)) { continue; }
                let b = p.local(c.u, c.v);
                let (x, y) = if a.1 > b.1 { (b, a) } else { (a, b) };
                for v in x.1 + 1..y.1 {
                    let r = &mut p.rows[(v - p.min_v) as usize];
                    let u = x.0 + (y.0 - x.0) * (v - x.1) / (y.1 - x.1);
                    r.0 = r.0.min(u); r.1 = r.1.max(u);
                }
            }
            let r = &mut p.rows[(a.1 - p.min_v) as usize];
            r.0 = r.0.min(a.0); r.1 = r.1.max(a.0);
        }
        // a row with no atom is infinitely wide
        for r in &mut p.rows { if *r == (i32::MAX, i32::MIN) { *r = NO_LIMIT; } }
        Some(p)
    }
    /// The first six monomers, as they lie on the board.
    pub fn chain(&self) -> Vec<Cell> { self.atoms[..6 * self.n].to_vec() }
    /// Coordinates along and across the chain.
    fn local(&self, u: i32, v: i32) -> (i32, i32) {
        let (x, y) = (u - self.origin.0, v - self.origin.1);
        (self.dv.1 * x - self.dv.0 * y, -self.du.1 * x + self.du.0 * y)
    }
    fn ignored(&self, u: i32, v: i32, count: i32) -> bool {
        let (x, y) = self.local(u, v);
        if y < self.min_v || y >= self.min_v + self.rows.len() as i32 { return false; }
        let r = self.rows[(y - self.min_v) as usize];
        x < r.0 || (r.1 != i32::MAX && x > r.1 + self.width * (count - 1))
    }
    fn matches(&self, st: &State, comp: &[u32], count: i32) -> bool {
        let mut spare = comp.len() as i32 - count * self.n as i32;
        if spare < 0 { return false; }
        for &s in comp {
            let a = st.atoms[s as usize];
            if self.ignored(a.u, a.v, count) { spare -= 1; if spare < 0 { return false; } continue; }
            let (au, av) = self.local(a.u, a.v);
            let target = (0..self.n).map(|j| self.atoms[j + self.n]).find(|m| {
                let (mu, mv) = self.local(m.u, m.v);
                if av != mv || (au - mu) % self.width != 0 { return false; }
                let k = 1 + (au - mu) / self.width;
                k >= 0 && k < count
            });
            let Some(t) = target else { return false };
            if a.el != t.el { return false; }
            let mut wrong_b = a.b ^ t.b;
            let mut wrong_t = a.t ^ t.t;
            for d in 0..6 {
                if self.ignored(a.u + DIRS[d].0, a.v + DIRS[d].1, count) { wrong_b &= !(1 << d); wrong_t &= !(7 << (3 * d)); }
            }
            if wrong_b != 0 || wrong_t != 0 { return false; }
        }
        true
    }
}
#[derive(Clone, Debug)]
pub struct Runtime {
    pub arms: Vec<RtArm>, pub glyphs: Vec<RtGlyph>, pub inputs: Vec<Vec<Cell>>, pub outputs: Vec<RtOutput>,
    /// per input: one cell of each disconnected part, when it has several
    pub rings: Vec<Vec<usize>>,
    pub footprint: Vec<u32>, pub target: u32, pub period: i32,
}

pub const MOTION: &[u8] = b"adqewsgt";

/// Expand reset ('X') into concrete moves and trim leading/trailing waits (as the game stores tapes).
pub fn expand_tape(arm: &ArmPart) -> (Vec<u8>, i32) {
    let mut out: Vec<u8> = Vec::with_capacity(arm.tape.len() + 8);
    let (mut rot, mut len, mut grab, mut tp) = (0i32, arm.len, false, 0i32);
    let track_n = arm.track.as_ref().map_or(0, |t| t.hexes.len());
    let piston = arm.kind.piston();
    for c in arm.tape.bytes() {
        if c == b'X' {
            if grab { out.push(b'r'); }
            while tp > 0 { out.push(b't'); tp -= 1; }
            while tp < 0 { out.push(b'g'); tp += 1; }
            let r = mod6(rot);
            if r <= 3 { for _ in 0..r { out.push(b'd'); } } else { for _ in 0..(6 - r) { out.push(b'a'); } }
            while len > arm.len { out.push(b's'); len -= 1; }
            while len < arm.len { out.push(b'w'); len += 1; }
            rot = 0; grab = false; continue;
        }
        out.push(c);
        match c {
            b'f' => grab = true, b'r' => grab = false, b'a' => rot += 1, b'd' => rot -= 1,
            b'w' if piston && len < 3 => len += 1, b's' if piston && len > 1 => len -= 1,
            b'g' if track_n > 0 => tp += 1, b't' if track_n > 0 => tp -= 1,
            _ => {}
        }
    }
    let s = out.iter().take_while(|&&c| c == b'O').count();
    let mut e = out.len();
    while e > s && out[e - 1] == b'O' { e -= 1; }
    (out[s..e].to_vec(), s as i32)
}

#[derive(Default, Clone, Copy)]
pub struct CompileOpts { pub allow_empty: bool, pub partial: bool }

/// One cell per bonded part of a molecule that has several. Such parts are held together by invisible links.
fn disjoint_ring(cells: &[Cell]) -> Vec<usize> {
    let mut seen = vec![false; cells.len()];
    let mut ring = vec![];
    for i in 0..cells.len() {
        if seen[i] { continue; }
        seen[i] = true;
        ring.push(i);
        let mut stack = vec![i];
        while let Some(k) = stack.pop() {
            let c = cells[k];
            for d in 0..6 {
                if c.b & (1 << d) == 0 && tri_dir(c.t, d) == 0 { continue; }
                let (u, v) = (c.u + DIRS[d].0, c.v + DIRS[d].1);
                if let Some(j) = cells.iter().position(|x| x.u == u && x.v == v) { if !seen[j] { seen[j] = true; stack.push(j); } }
            }
        }
    }
    if ring.len() > 1 { ring } else { vec![] }
}
pub fn compile(p: &Puzzle, sol: &Solution, opts: CompileOpts) -> Result<Runtime, String> {
    let mut rt = Runtime { arms: vec![], glyphs: vec![], inputs: vec![], rings: vec![], outputs: vec![], footprint: vec![], target: 6 * p.output_scale.max(1), period: 0 };
    let mut occ: FxHashMap<u32, i32> = FxHashMap::default(); // tag: -1 part, >=0 track of arm i
    fn claim(occ: &mut FxHashMap<u32, i32>, u: i32, v: i32, tag: i32, rt: &mut Runtime) -> Result<(), String> {
        let k = hex_key(u, v);
        if occ.contains_key(&k) { return Err(format!("parts overlap at ({u},{v})")); }
        occ.insert(k, tag); rt.footprint.push(k); Ok(())
    }
    for inp in &sol.inputs {
        let mol = p.reagents.get(inp.idx).ok_or("bad reagent index")?;
        let cells = place_molecule(mol, inp.u, inp.v, inp.rot);
        for c in &cells { claim(&mut occ, c.u, c.v, -1, &mut rt)?; }
        rt.rings.push(disjoint_ring(&cells));
        rt.inputs.push(cells);
    }
    for (i, o) in sol.outputs.iter().enumerate() {
        if sol.outputs[..i].iter().any(|x| x.idx == o.idx) { return Err("a product can only be placed once".into()); }
        let mol = p.products.get(o.idx).ok_or("bad product index")?;
        let cells = place_molecule(mol, o.u, o.v, o.rot);
        let poly = Polymer::new(&cells, o.u, o.v);
        let mut map = FxHashMap::default();
        for c in cells.iter().filter(|c| c.el != REPEAT) { claim(&mut occ, c.u, c.v, -1, &mut rt)?; map.insert(hex_key(c.u, c.v), *c); }
        // the rest of the chain is part of the output: omsim counts any part placed on it as overlap (`initial_setup`
        // marks every atom of the repeated molecule), and an overlap machine is not legal for Sum
        if let Some(p) = &poly {
            let mut own: Vec<u32> = vec![];
            for (u, v) in p.atoms[p.n..].iter().map(|c| (c.u, c.v)).chain(p.ends.iter().copied()) {
                let k = hex_key(u, v);
                if map.contains_key(&k) || own.contains(&k) { continue; }
                if occ.contains_key(&k) { return Err(format!("parts overlap at ({u},{v})")); }
                own.push(k);
            }
            for k in own { occ.insert(k, -1); if !rt.footprint.contains(&k) { rt.footprint.push(k); } }
        }
        rt.outputs.push(RtOutput { cells, map, idx: o.idx, poly });
    }
    if !p.products.is_empty() && !opts.partial {
        let mut seen: Vec<usize> = sol.outputs.iter().map(|o| o.idx).collect(); seen.sort(); seen.dedup();
        if seen.len() < p.products.len() { return Err("every product needs an output".into()); }
    }
    for g in &sol.glyphs {
        let cells: Vec<(i32, i32)> = g.kind.cells().iter().map(|&(cu, cv)| { let (ru, rv) = rot_hex(cu, cv, g.rot); (g.u + ru, g.v + rv) }).collect();
        for &(u, v) in &cells { claim(&mut occ, u, v, -1, &mut rt)?; }
        rt.glyphs.push(RtGlyph { kind: g.kind, cells, d: mod6(g.rot) as usize });
    }
    for &(u, v) in &sol.spare_track { claim(&mut occ, u, v, -1, &mut rt)?; }
    let mut claimed_tracks: Vec<&Vec<(i32, i32)>> = vec![];
    for (_i, a) in sol.arms.iter().enumerate() {
        let mut track = None; let mut track_idx = -1;
        if let Some(t) = a.track.as_ref().filter(|t| !t.hexes.is_empty()) {
            let shared = claimed_tracks.iter().any(|h| **h == t.hexes);
            if !shared { claimed_tracks.push(&t.hexes); }
            for (j, &(u, v)) in t.hexes.iter().enumerate() {
                if !shared { claim(&mut occ, u, v, 1000, &mut rt)?; }
                if j > 0 && hex_dist(u - t.hexes[j - 1].0, v - t.hexes[j - 1].1) != 1 { return Err("track is not contiguous".into()); }
            }
            let n = t.hexes.len();
            let looped = n > 2 && hex_dist(t.hexes[0].0 - t.hexes[n - 1].0, t.hexes[0].1 - t.hexes[n - 1].1) == 1;
            track_idx = t.hexes.iter().position(|&(u, v)| u == a.u && v == a.v).map_or(-1, |x| x as i32);
            if track_idx < 0 { return Err("arm is not on its track".into()); }
            track = Some(RtTrack { hexes: t.hexes.clone(), looped });
        }
        let k = hex_key(a.u, a.v);
        match occ.get(&k) {
            Some(&tag) if !(tag == 1000 && track_idx >= 0) => return Err(format!("arm base on another part at ({},{})", a.u, a.v)),
            Some(_) => {}
            None => { occ.insert(k, -2); rt.footprint.push(k); }
            #[allow(unreachable_patterns)] _ => {}
        }
        let (mut tape, lead) = expand_tape(a);
        let halt = tape.iter().position(|&c| c == b'B');
        if let Some(h) = halt { tape.truncate(h); }
        rt.arms.push(RtArm { halts: halt.is_some(), kind: a.kind, grips: a.kind.grips(), piston: a.kind.piston(), u: a.u, v: a.v, rot: mod6(a.rot), len: a.len.clamp(1, 3), start: a.start + lead, tape, track, track_idx });
    }
    rt.period = rt.arms.iter().filter(|a| !a.halts).map(|a| a.tape.len() as i32).max().unwrap_or(0);
    if rt.arms.iter().all(|a| a.tape.is_empty()) && !opts.allow_empty { return Err("no instructions".into()); }
    if let Some(m) = rt.arms.iter().filter(|a| !a.tape.is_empty()).map(|a| a.start).min() {
        for a in &mut rt.arms { a.start = (a.start - m).max(0); }
    }
    Ok(rt)
}

// ---------------------------------------------------------------- state
pub const NO_ATOM: u32 = u32::MAX;
#[derive(Clone, Copy, Debug)]
pub struct Atom { pub id: u32, pub u: i32, pub v: i32, pub el: u8, pub b: u8, pub t: u32, pub g: u8, pub alive: bool, pub wheel: bool, pub link: u32 }
#[derive(Clone, Debug)]
pub struct ArmState { pub u: i32, pub v: i32, pub rot: i32, pub len: i32, pub track_idx: i32, pub grabbing: bool, pub held: [u32; 6] }

/// Reaction counters (for reaction-progress fitness), indexed by GlyphType::idx().
pub type Events = [u32; crate::chem::N_GLYPHS];

#[derive(Clone, Debug)]
pub struct State {
    pub cycle: u32,
    pub atoms: Vec<Atom>,
    pub grid: FxHashMap<u32, u32>,
    free: Vec<u32>,
    pub next_id: u32,
    pub err: Option<String>,
    pub err_at: Option<(i32, i32)>,
    pub done: bool,
    pub arms: Vec<ArmState>,
    pub out_count: Vec<u32>,
    pub area: Option<FxHashSet<u32>>,
    pub ev: Option<Events>,
    pub producing: Vec<(i32, i32, u8)>,
    /// Hexes each arm's instructions touch, for `foundry`'s retimer. `None` everywhere else, and then free.
    pub trace: Option<Box<Vec<Touch>>>,
}

/// One hex an arm's instruction touched in a cycle. `rest`: an atom ends a half there, or a gripper grabs or drops
/// there (what glyphs, inputs and outputs see). Otherwise the hex lies within one hex spacing of a moving atom or base,
/// which any collision with that motion needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Touch { pub cycle: u32, pub arm: u16, pub hex: u32, pub rest: bool }

/// Every hex whose centre lies within one hex spacing of the point: two atoms closer than a collision always share
/// one, and so do an atom and a base.
fn touch_near(tr: &mut Vec<Touch>, cycle: u32, arm: usize, x: f64, y: f64) {
    let (hu, hv) = from_xy(x, y);
    for d in -1i32..6 {
        let (u, v) = if d < 0 { (hu, hv) } else { (hu + DIRS[d as usize].0, hv + DIRS[d as usize].1) };
        let (cx, cy) = (u as f64 + v as f64 / 2.0, v as f64 * SQ3_2);
        if (x - cx) * (x - cx) + (y - cy) * (y - cy) < 1.0 { tr.push(Touch { cycle, arm: arm as u16, hex: hex_key(u, v), rest: false }); }
    }
}

impl State {
    pub fn new(rt: &Runtime, area: bool, events: bool) -> State {
        let mut st = State {
            cycle: 0, atoms: Vec::with_capacity(32), grid: FxHashMap::default(), free: vec![], next_id: 1, err: None, err_at: None, done: false,
            arms: rt.arms.iter().map(|a| ArmState { u: a.u, v: a.v, rot: a.rot, len: a.len, track_idx: a.track_idx, grabbing: false, held: [NO_ATOM; 6] }).collect(),
            out_count: vec![0; rt.outputs.len()],
            area: if area { Some(rt.footprint.iter().copied().collect()) } else { None },
            ev: if events { Some([0; crate::chem::N_GLYPHS]) } else { None },
            producing: vec![],
            trace: None,
        };
        st.mount_wheels(rt);
        st.spawn_inputs(rt);
        st.mark_arm_area(rt);
        st
    }
    /// A copy for search (no area tracking, no event counters).
    pub fn search_clone(&self) -> State {
        State { area: None, ev: None, err: None, err_at: None, trace: None, ..self.clone() }
    }
    #[inline] pub fn at(&self, u: i32, v: i32) -> Option<u32> { self.grid.get(&hex_key(u, v)).copied() }
    #[inline] fn mark(&mut self, u: i32, v: i32) { if let Some(a) = self.area.as_mut() { a.insert(hex_key(u, v)); } }
    fn fail(&mut self, msg: &str, u: i32, v: i32) { if self.err.is_none() { self.err = Some(msg.to_string()); self.err_at = Some((u, v)); } }
    fn evt(&mut self, g: GlyphType) { if let Some(e) = self.ev.as_mut() { e[g.idx()] += 1; } }
    fn insert_atom(&mut self, u: i32, v: i32, el: u8, b: u8, t: u32) {
        let a = Atom { id: self.next_id, u, v, el, b, t, g: 0, alive: true, wheel: false, link: NO_ATOM };
        self.next_id += 1;
        let slot = if let Some(s) = self.free.pop() { self.atoms[s as usize] = a; s } else { self.atoms.push(a); (self.atoms.len() - 1) as u32 };
        self.grid.insert(hex_key(u, v), slot);
        self.mark(u, v);
    }
    fn remove_atom(&mut self, slot: u32) {
        let a = self.atoms[slot as usize];
        self.grid.remove(&hex_key(a.u, a.v));
        self.atoms[slot as usize].alive = false;
        self.free.push(slot);
    }
    pub fn alive_atoms(&self) -> impl Iterator<Item = (u32, &Atom)> { self.atoms.iter().enumerate().filter(|(_, a)| a.alive).map(|(i, a)| (i as u32, a)) }

    /// A wheel holds six atoms for good. Only duplication and proliferation can see them, as their source.
    fn mount_wheels(&mut self, rt: &Runtime) {
        for (i, arm) in rt.arms.iter().enumerate() {
            if !arm.kind.wheel() { continue; }
            self.arms[i].grabbing = true;
            let els = if arm.kind == ArmType::Wheel { [SALT, WATER, AIR, SALT, FIRE, EARTH] } else { [TIN, LEAD, GOLD, SILVER, COPPER, IRON] };
            for (gi, el) in els.into_iter().enumerate() {
                let (u, v) = Self::grip_pos(arm, &self.arms[i], gi);
                self.insert_atom(u, v, el, 0, 0);
                let a = self.at(u, v).unwrap();
                self.atoms[a as usize].g = 1;
                self.atoms[a as usize].wheel = true;
                self.arms[i].held[gi] = a;
            }
        }
    }
    fn spawn_inputs(&mut self, rt: &Runtime) {
        for (cells, ring) in rt.inputs.iter().zip(&rt.rings) {
            if cells.iter().any(|c| self.grid.contains_key(&hex_key(c.u, c.v))) { continue; }
            for c in cells { self.insert_atom(c.u, c.v, c.el, c.b, c.t); }
            for (k, &i) in ring.iter().enumerate() {
                let (a, b) = (cells[i], cells[ring[(k + 1) % ring.len()]]);
                let (x, y) = (self.at(a.u, a.v).unwrap(), self.at(b.u, b.v).unwrap());
                self.atoms[x as usize].link = y;
            }
        }
    }
    fn mark_arm_area(&mut self, rt: &Runtime) {
        if self.area.is_none() { return; }
        for (i, a) in rt.arms.iter().enumerate() {
            let s = self.arms[i].clone();
            self.mark(s.u, s.v);
            for &g in a.grips {
                let d = DIRS[mod6(s.rot + g) as usize];
                for l in 1..=s.len { self.mark(s.u + d.0 * l, s.v + d.1 * l); }
            }
        }
    }
    /// Connected molecule (by normal or triplex bonds) containing `start`.
    pub fn component(&self, start: u32) -> Vec<u32> {
        let mut out = vec![start];
        let mut i = 0;
        while i < out.len() {
            let a = self.atoms[out[i] as usize];
            i += 1;
            if a.link != NO_ATOM && !out.contains(&a.link) { out.push(a.link); }
            if a.b == 0 && a.t == 0 { continue; }
            for d in 0..6 {
                if a.b & (1 << d) == 0 && tri_dir(a.t, d) == 0 { continue; }
                if let Some(n) = self.at(a.u + DIRS[d].0, a.v + DIRS[d].1) { if !out.contains(&n) { out.push(n); } }
            }
        }
        out
    }
    pub fn components(&self) -> Vec<Vec<u32>> {
        let mut seen = FxHashSet::default();
        let mut comps = vec![];
        for (s, _) in self.alive_atoms() {
            if seen.contains(&s) { continue; }
            let c = self.component(s);
            for &x in &c { seen.insert(x); }
            comps.push(c);
        }
        comps
    }

    fn add_bond(&mut self, sa: u32, sb: u32, d: usize, colour: u32) {
        let e = (d + 3) % 6;
        let (a, b) = (self.atoms[sa as usize], self.atoms[sb as usize]);
        if colour == 0 {
            if tri_dir(a.t, d) != 0 { return; }
            if a.b & (1 << d) == 0 { self.evt(GlyphType::Bonder); }
            self.atoms[sa as usize].b |= 1 << d; self.atoms[sb as usize].b |= 1 << e;
            let _ = b;
            return;
        }
        if a.b & (1 << d) != 0 { return; }
        if tri_dir(a.t, d) & colour == 0 { self.evt(GlyphType::Triplex); }
        self.atoms[sa as usize].t |= colour << (3 * d); self.atoms[sb as usize].t |= colour << (3 * e);
    }

    fn apply_glyphs(&mut self, rt: &Runtime, half: u8) {
        use GlyphType as G;
        // conversion outputs announced in the first half-cycle appear now (after the motion phase)
        if half == 2 && !self.producing.is_empty() {
            let prod = std::mem::take(&mut self.producing);
            for (u, v, el) in prod {
                if self.grid.contains_key(&hex_key(u, v)) { self.fail("atom moved onto a conversion output", u, v); return; }
                self.insert_atom(u, v, el, 0, 0);
            }
        }
        for g in &rt.glyphs {
            let c = &g.cells;
            let at = |s: &State, i: usize| s.at(c[i].0, c[i].1).filter(|&x| !s.atoms[x as usize].wheel);
            let is_free = |s: &State, x: Option<u32>| x.map_or(false, |x| { let a = s.atoms[x as usize]; a.b == 0 && a.t == 0 && a.g == 0 && a.link == NO_ATOM });
            let el = |s: &State, x: u32| s.atoms[x as usize].el;
            match g.kind {
                G::Bonder => { if let (Some(a), Some(b)) = (at(self, 0), at(self, 1)) { self.add_bond(a, b, g.d, 0); } }
                G::Multi => {
                    if let Some(cen) = at(self, 0) {
                        for i in 1..4 { if let Some(o) = at(self, i) { if let Some(d) = dir_of(c[i].0 - c[0].0, c[i].1 - c[0].1) { self.add_bond(cen, o, d, 0); } } }
                    }
                }
                G::Triplex => {
                    // cells: 0 = ky, 1 = yr, 2 = rk; colour bits R=1, Y=2, K=4, only between fire atoms
                    for (i, j, col) in [(0usize, 1usize, 2u32), (1, 2, 1), (2, 0, 4)] {
                        if let (Some(a), Some(b)) = (at(self, i), at(self, j)) {
                            if el(self, a) == FIRE && el(self, b) == FIRE { if let Some(d) = dir_of(c[j].0 - c[i].0, c[j].1 - c[i].1) { self.add_bond(a, b, d, col); } }
                        }
                    }
                }
                G::Unbonder => {
                    if let (Some(a), Some(b)) = (at(self, 0), at(self, 1)) {
                        let (d, e) = (g.d, (g.d + 3) % 6);
                        let aa = self.atoms[a as usize];
                        if aa.b & (1 << d) != 0 || tri_dir(aa.t, d) != 0 {
                            self.evt(G::Unbonder);
                            // breaking any bond also breaks the molecule's invisible links
                            for x in self.component(a) { self.atoms[x as usize].link = NO_ATOM; }
                            self.atoms[a as usize].b &= !(1 << d); self.atoms[b as usize].b &= !(1 << e);
                            self.atoms[a as usize].t &= !(7 << (3 * d)); self.atoms[b as usize].t &= !(7 << (3 * e));
                        }
                    }
                }
                G::Calc => { if let Some(a) = at(self, 0) { if is_cardinal(el(self, a)) { self.atoms[a as usize].el = SALT; self.evt(G::Calc); } } }
                G::Dup => {
                    if let (Some(a), Some(b)) = (self.at(c[0].0, c[0].1), at(self, 1)) {
                        if is_cardinal(el(self, a)) && el(self, b) == SALT { self.atoms[b as usize].el = el(self, a); self.evt(G::Dup); }
                    }
                }
                G::Proj => {
                    if let (Some(q), Some(m)) = (at(self, 0), at(self, 1)) {
                        let (qa, me) = (self.atoms[q as usize], el(self, m));
                        if qa.el == QS && qa.b == 0 && qa.t == 0 && qa.g == 0 && qa.link == NO_ATOM && is_metal(me) && me != GOLD { self.remove_atom(q); self.atoms[m as usize].el -= 1; self.evt(G::Proj); }
                    }
                }
                G::Disposal => { if let Some(a) = at(self, 0) { if is_free(self, Some(a)) { self.remove_atom(a); self.evt(G::Disposal); } } }
                G::Reject => {
                    if let Some(a) = at(self, 0) {
                        let free = !self.grid.contains_key(&hex_key(c[1].0, c[1].1)) && !self.producing.iter().any(|p| p.0 == c[1].0 && p.1 == c[1].1);
                        if is_metal(el(self, a)) && el(self, a) != LEAD && free {
                            self.insert_atom(c[1].0, c[1].1, QS, 0, 0);
                            self.atoms[a as usize].el += 1;
                            self.evt(G::Reject);
                        }
                    }
                }
                G::Purif | G::Anim | G::Disp | G::Unif | G::Divide | G::Prolif => {
                    if half != 1 { continue; }
                    let out_free = |s: &State, cc: (i32, i32)| !s.grid.contains_key(&hex_key(cc.0, cc.1)) && !s.producing.iter().any(|p| p.0 == cc.0 && p.1 == cc.1);
                    let mut consume: Option<(Vec<u32>, Vec<((i32, i32), u8)>)> = None;
                    match g.kind {
                        G::Purif => {
                            let (a, b) = (at(self, 0), at(self, 1));
                            if is_free(self, a) && is_free(self, b) {
                                let (ea, eb) = (el(self, a.unwrap()), el(self, b.unwrap()));
                                if ea == eb && is_metal(ea) && ea != GOLD && out_free(self, c[2]) { consume = Some((vec![a.unwrap(), b.unwrap()], vec![(c[2], ea - 1)])); }
                            }
                        }
                        G::Divide => {
                            let a = at(self, 0);
                            if is_free(self, a) && is_metal(el(self, a.unwrap())) && el(self, a.unwrap()) != LEAD && out_free(self, c[1]) && out_free(self, c[2]) {
                                let (x, y) = division_levels((12 - el(self, a.unwrap())) as usize);
                                consume = Some((vec![a.unwrap()], vec![(c[1], 12 - x as u8), (c[2], 12 - y as u8)]));
                            }
                        }
                        G::Prolif => {
                            let (m, q) = (self.at(c[0].0, c[0].1), at(self, 1));
                            if let Some(m) = m {
                                if is_metal(el(self, m)) && is_free(self, q) && el(self, q.unwrap()) == QS && out_free(self, c[2]) { consume = Some((vec![q.unwrap()], vec![(c[2], el(self, m))])); }
                            }
                        }
                        G::Anim => {
                            let (a, b) = (at(self, 0), at(self, 1));
                            if is_free(self, a) && is_free(self, b) && el(self, a.unwrap()) == SALT && el(self, b.unwrap()) == SALT && out_free(self, c[2]) && out_free(self, c[3]) {
                                consume = Some((vec![a.unwrap(), b.unwrap()], vec![(c[2], VITAE), (c[3], MORS)]));
                            }
                        }
                        G::Disp => {
                            let a = at(self, 0);
                            if is_free(self, a) && el(self, a.unwrap()) == QUINT && (1..5).all(|i| out_free(self, c[i])) {
                                consume = Some((vec![a.unwrap()], vec![(c[1], EARTH), (c[2], WATER), (c[3], FIRE), (c[4], AIR)]));
                            }
                        }
                        _ => {
                            let ins: Vec<Option<u32>> = (1..5).map(|i| at(self, i)).collect();
                            if ins.iter().all(|&x| is_free(self, x)) {
                                let mut els: Vec<u8> = ins.iter().map(|x| el(self, x.unwrap())).collect();
                                els.sort(); els.dedup();
                                if els.len() == 4 && els.iter().all(|&e| is_cardinal(e)) && out_free(self, c[0]) {
                                    consume = Some((ins.iter().map(|x| x.unwrap()).collect(), vec![(c[0], QUINT)]));
                                }
                            }
                        }
                    }
                    if let Some((ins, outs)) = consume {
                        for s in ins { self.remove_atom(s); }
                        for ((u, v), e) in outs { self.producing.push((u, v, e)); }
                        self.evt(g.kind);
                    }
                }
            }
        }
    }

    fn consume_outputs(&mut self, rt: &Runtime) {
        for (i, o) in rt.outputs.iter().enumerate() {
            if let Some(p) = &o.poly {
                let Some(a) = self.at(p.center.0, p.center.1) else { continue };
                let comp = self.component(a);
                let scale = rt.target / 6;
                let mut count = 1 + self.out_count[i] / scale;
                while count <= 1000 && p.matches(self, &comp, count as i32) { self.out_count[i] = count * scale; count += 1; }
                continue;
            }
            let c = o.cells[0];
            let Some(a) = self.at(c.u, c.v).filter(|&a| !self.atoms[a as usize].wheel) else { continue };
            let comp = self.component(a);
            if comp.len() != o.cells.len() { continue; }
            let ok = comp.iter().all(|&x| {
                let x = self.atoms[x as usize];
                x.g == 0 && o.map.get(&hex_key(x.u, x.v)).map_or(false, |e| e.el == x.el && e.b == x.b && e.t == x.t)
            });
            if !ok { continue; }
            for x in comp { self.remove_atom(x); }
            self.out_count[i] += 1;
        }
    }
    fn post_half(&mut self, rt: &Runtime, half: u8) {
        self.mark_arm_area(rt);
        self.spawn_inputs(rt);
        self.apply_glyphs(rt, half);
        if self.err.is_none() { self.consume_outputs(rt); }
    }
    #[inline]
    fn inst_for(&self, rt: &Runtime, i: usize, ov: Option<&[u8]>) -> u8 {
        if let Some(o) = ov { return o.get(i).copied().unwrap_or(b'O'); }
        let a = &rt.arms[i];
        if a.tape.is_empty() { return b'O'; }
        let idx = self.cycle as i64 - a.start as i64;
        if idx < 0 { return b'O'; }
        // a halted arm plays its tape once; the rest loop
        let idx = if a.halts { idx as usize } else { (idx % rt.period as i64) as usize };
        if idx < a.tape.len() { a.tape[idx] } else { b'O' }
    }
    pub fn grip_pos(arm: &RtArm, s: &ArmState, gi: usize) -> (i32, i32) {
        let d = DIRS[mod6(s.rot + arm.grips[gi]) as usize];
        (s.u + d.0 * s.len, s.v + d.1 * s.len)
    }
    fn grab_phase(&mut self, rt: &Runtime, ov: Option<&[u8]>) {
        for i in 0..rt.arms.len() {
            let c = self.inst_for(rt, i, ov);
            let arm = &rt.arms[i];
            if arm.kind.wheel() { continue; }
            if (c == b'f' || c == b'r') && self.trace.is_some() {
                let cycle = self.cycle;
                let hexes: Vec<u32> = (0..arm.grips.len()).map(|gi| { let (u, v) = Self::grip_pos(arm, &self.arms[i], gi); hex_key(u, v) }).collect();
                if let Some(tr) = self.trace.as_mut() { for hex in hexes { tr.push(Touch { cycle, arm: i as u16, hex, rest: true }); } }
            }
            if c == b'f' && !self.arms[i].grabbing {
                self.arms[i].grabbing = true;
                for gi in 0..arm.grips.len() {
                    let (u, v) = Self::grip_pos(arm, &self.arms[i], gi);
                    if let Some(a) = self.at(u, v).filter(|&a| !self.atoms[a as usize].wheel) { self.atoms[a as usize].g += 1; self.arms[i].held[gi] = a; }
                }
            } else if c == b'r' && self.arms[i].grabbing {
                self.arms[i].grabbing = false;
                for gi in 0..6 { let h = self.arms[i].held[gi]; if h != NO_ATOM { self.atoms[h as usize].g -= 1; self.arms[i].held[gi] = NO_ATOM; } }
            }
        }
    }

    /// omsim's `record_swing_area`: hexes a long arm sweeps when it rotates (marked as area).
    fn swing_area(&mut self, base: (i32, i32), pos: (i32, i32), k: i32) {
        if self.area.is_none() { return; }
        let mut o = (pos.0 - base.0, pos.1 - base.1);
        if k == -1 { o = (o.0 + o.1, -o.0); }
        let len = o.0.abs() | o.1.abs();
        let o = (o.0.signum(), o.1.signum());
        let m = |s: &mut State, a: i32, b: i32, c: i32, d: i32| s.mark(base.0 + a * o.0 + b * o.1, base.1 + c * o.0 + d * o.1);
        if len >= 3 { m(self, 3, -1, 1, 4); m(self, 2, -2, 2, 4); m(self, 1, -3, 3, 4); }
        if len >= 2 { m(self, 2, -1, 1, 3); m(self, 1, -1, 1, 2); m(self, 1, -2, 2, 3); }
    }

    /// Motion half-cycle, following omsim: every gripper holding an atom produces a movement of its
    /// molecule; a molecule may be moved twice only by identical movements; an arm that holds a
    /// moving atom while executing no motion itself fails; then continuous collision checks.
    fn motion_phase(&mut self, rt: &Runtime, ov: Option<&[u8]>) {
        #[derive(Clone)]
        struct Mv { rot: bool, cu: i32, cv: i32, k: i32, du: i32, dv: i32, atoms: Vec<u32>, px: f64, py: f64, dx: f64, dy: f64 }
        let equal = |a: &Mv, b: &Mv| if !a.rot && !b.rot { a.du == b.du && a.dv == b.dv } else { a.rot && b.rot && a.k == b.k && a.cu == b.cu && a.cv == b.cv };
        struct Upd { arm: usize, rot: i32, len: i32, tr: Option<(i32, i32, i32)> }
        let mut moves: Vec<Mv> = vec![];
        let mut atom_move: Vec<i32> = vec![-1; self.atoms.len()];
        let mut upds: Vec<Upd> = vec![];
        let mut moved = vec![false; rt.arms.len()];
        let tracing = self.trace.is_some();
        let mut mv_arms: Vec<Vec<usize>> = vec![];
        for i in 0..rt.arms.len() {
            let c = self.inst_for(rt, i, ov);
            if !MOTION.contains(&c) { continue; }
            let arm = &rt.arms[i];
            let s = self.arms[i].clone();
            let mut upd: Option<Upd> = None;
            // validate
            let mut tr_motion = (0, 0, 0);
            match c {
                b'w' | b's' => {
                    if !arm.piston { self.fail("extend/retract on a non-piston arm", s.u, s.v); return; }
                    if (c == b'w' && s.len >= 3) || (c == b's' && s.len <= 1) { continue; }
                }
                b'g' | b't' => {
                    let Some(tr) = arm.track.as_ref() else { self.fail("track move without a track", s.u, s.v); return; };
                    let n = tr.hexes.len() as i32;
                    let mut j = s.track_idx + if c == b'g' { 1 } else { -1 };
                    if tr.looped { j = (j + n) % n; } else if j < 0 || j >= n { continue; }
                    let (nu, nv) = tr.hexes[j as usize];
                    tr_motion = (nu - s.u, nv - s.v, j);
                }
                _ => {}
            }
            moved[i] = true;
            let k = if c == b'a' || c == b'q' { 1 } else { -1 };
            for gi in 0..arm.grips.len() {
                let gp = State::grip_pos(arm, &s, gi);
                if c == b'a' || c == b'd' { self.swing_area((s.u, s.v), gp, k); }
                let h = s.held[gi];
                if !s.grabbing || h == NO_ATOM { continue; }
                let mut mv = match c {
                    b'a' | b'd' => Mv { rot: true, cu: s.u, cv: s.v, k, du: 0, dv: 0, atoms: vec![], px: 0.0, py: 0.0, dx: 0.0, dy: 0.0 },
                    b'q' | b'e' => Mv { rot: true, cu: gp.0, cv: gp.1, k, du: 0, dv: 0, atoms: vec![], px: 0.0, py: 0.0, dx: 0.0, dy: 0.0 },
                    b'w' | b's' => { let d = DIRS[mod6(s.rot) as usize]; let dl = if c == b'w' { 1 } else { -1 }; Mv { rot: false, cu: 0, cv: 0, k: 0, du: d.0 * dl, dv: d.1 * dl, atoms: vec![], px: 0.0, py: 0.0, dx: 0.0, dy: 0.0 } }
                    _ => Mv { rot: false, cu: 0, cv: 0, k: 0, du: tr_motion.0, dv: tr_motion.1, atoms: vec![], px: 0.0, py: 0.0, dx: 0.0, dy: 0.0 },
                };
                let prev = atom_move[h as usize];
                if prev >= 0 {
                    if !equal(&moves[prev as usize], &mv) { let a = self.atoms[h as usize]; self.fail("atom moved in two directions simultaneously", a.u, a.v); return; }
                    if tracing && !mv_arms[prev as usize].contains(&i) { mv_arms[prev as usize].push(i); }
                    continue;
                }
                let idx = moves.len() as i32;
                if tracing { mv_arms.push(vec![i]); }
                for a in self.component(h) { if atom_move[a as usize] < 0 { atom_move[a as usize] = idx; mv.atoms.push(a); } }
                moves.push(mv);
            }
            match c {
                b'a' | b'd' => upd = Some(Upd { arm: i, rot: k, len: 0, tr: None }),
                b'w' | b's' => upd = Some(Upd { arm: i, rot: 0, len: if c == b'w' { 1 } else { -1 }, tr: None }),
                b'g' | b't' => upd = Some(Upd { arm: i, rot: 0, len: 0, tr: Some(tr_motion) }),
                _ => {}
            }
            if let Some(u) = upd { upds.push(u); }
        }
        // a static arm (no motion instruction this cycle, tape started) holding a moving atom
        for j in 0..rt.arms.len() {
            if moved[j] || !self.arms[j].grabbing { continue; }
            let started = ov.is_some() || (!rt.arms[j].tape.is_empty() && self.cycle as i64 >= rt.arms[j].start as i64);
            if !started { continue; }
            for &h in self.arms[j].held.iter() {
                if h != NO_ATOM && atom_move[h as usize] >= 0 { let a = self.atoms[h as usize]; self.fail("atom moved while being held stationary by another arm", a.u, a.v); return; }
            }
        }
        if moves.is_empty() && !upds.iter().any(|u| u.tr.is_some()) { self.apply_arm_updates(upds.iter().map(|u| (u.arm, u.rot, u.len, u.tr))); return; }
        // ---- continuous collision check (omsim's sampling: fixed fractions, end point excluded)
        struct Mover { slot: u32, mv: usize, x0: f64, y0: f64 }
        let mut movers: Vec<Mover> = vec![];
        let mut max_rot = 1;
        for (mi, mv) in moves.iter_mut().enumerate() {
            if mv.rot { let (px, py) = to_xy(mv.cu, mv.cv); mv.px = px; mv.py = py; } else { let (dx, dy) = to_xy(mv.du, mv.dv); mv.dx = dx; mv.dy = dy; }
            for &a in &mv.atoms {
                let at = self.atoms[a as usize];
                let (x, y) = to_xy(at.u, at.v);
                movers.push(Mover { slot: a, mv: mi, x0: x, y0: y });
                if mv.rot { let d = hex_dist(at.u - mv.cu, at.v - mv.cv); if d > max_rot { max_rot = d; } }
            }
        }
        let mut inc = 0.25 / 2f64.powf((max_rot as f64).log2().round());
        if !(inc <= 0.125) { inc = 0.125; }
        struct Base { x: f64, y: f64, dx: f64, dy: f64, moving: bool }
        let bases: Vec<Base> = (0..rt.arms.len()).map(|i| {
            let s = &self.arms[i];
            let (x, y) = to_xy(s.u, s.v);
            let tr = upds.iter().find(|u| u.arm == i && u.tr.is_some()).and_then(|u| u.tr);
            let (dx, dy) = tr.map_or((0.0, 0.0), |t| to_xy(t.0, t.1));
            Base { x, y, dx, dy, moving: tr.is_some() }
        }).collect();
        if tracing {
            // fine samples, independent of the step this cycle uses, so the record covers any cycle it joins later
            let cycle = self.cycle;
            let mut tr = std::mem::take(self.trace.as_mut().unwrap().as_mut());
            for mo in &movers {
                let mv = &moves[mo.mv];
                let at = self.atoms[mo.slot as usize];
                let mut end = (0.0, 0.0);
                for k in 0..=32 {
                    let t = k as f64 / 32.0;
                    let (x, y) = if mv.rot {
                        let ang = t * std::f64::consts::PI / 3.0;
                        let sn = if mv.k > 0 { ang.sin() } else { -ang.sin() };
                        let (rx, ry) = (mo.x0 - mv.px, mo.y0 - mv.py);
                        (mv.px + rx * ang.cos() - ry * sn, mv.py + rx * sn + ry * ang.cos())
                    } else { (mo.x0 + mv.dx * t, mo.y0 + mv.dy * t) };
                    for &a in &mv_arms[mo.mv] { touch_near(&mut tr, cycle, a, x, y); }
                    end = (x, y);
                }
                let (eu, ev) = from_xy(end.0, end.1);
                for &a in &mv_arms[mo.mv] {
                    tr.push(Touch { cycle, arm: a as u16, hex: hex_key(at.u, at.v), rest: true });
                    tr.push(Touch { cycle, arm: a as u16, hex: hex_key(eu, ev), rest: true });
                }
            }
            for (i, b) in bases.iter().enumerate() {
                if !b.moving { continue; }
                for k in 0..=32 { let t = k as f64 / 32.0; touch_near(&mut tr, cycle, i, b.x + b.dx * t, b.y + b.dy * t); }
            }
            *self.trace.as_mut().unwrap().as_mut() = tr;
        }
        let r2 = |a: f64| a * a;
        let aa2 = r2(2.0 * ATOM_R); let ab2 = r2(ATOM_R + BASE_R); let ap2 = r2(ATOM_R + PRODUCED_R); let bb2 = r2(2.0 * BASE_R); let bp2 = r2(BASE_R + PRODUCED_R);
        let mut stat: Vec<(f64, f64, i32, i32)> = vec![];
        for (s, a) in self.alive_atoms() { if atom_move[s as usize] < 0 { stat.push((a.u as f64 + a.v as f64 / 2.0, a.v as f64 * SQ3_2, a.u, a.v)); } }
        let prod: Vec<(f64, f64, i32, i32)> = self.producing.iter().map(|p| (p.0 as f64 + p.1 as f64 / 2.0, p.1 as f64 * SQ3_2, p.0, p.1)).collect();
        let mut pos = vec![(0.0f64, 0.0f64); movers.len()];
        let mut progress = inc;
        while progress < 1.0 {
            let t = progress;
            let ang = t * std::f64::consts::PI / 3.0;
            let (csp, snp) = (ang.cos(), ang.sin());
            // moving arm bases: vs board atoms, static bases, produced atoms and each other
            let mb: Vec<(f64, f64)> = bases.iter().filter(|b| b.moving).map(|b| (b.x + b.dx * t, b.y + b.dy * t)).collect();
            for (bi, &(bx, by)) in mb.iter().enumerate() {
                for s in &stat { if r2(bx - s.0) + r2(by - s.1) < ab2 { self.fail("arm base hit an atom", s.2, s.3); return; } }
                for b in bases.iter().filter(|b| !b.moving) { if r2(bx - b.x) + r2(by - b.y) < bb2 { let (u, v) = from_xy(bx, by); self.fail("arm bases collided", u, v); return; } }
                for o in &mb[..bi] { if r2(bx - o.0) + r2(by - o.1) < bb2 { let (u, v) = from_xy(bx, by); self.fail("arm bases collided", u, v); return; } }
                for s in &prod { if r2(bx - s.0) + r2(by - s.1) < bp2 { self.fail("arm base hit an atom being produced", s.2, s.3); return; } }
            }
            for (m, mo) in movers.iter().enumerate() {
                let mv = &moves[mo.mv];
                let (x, y) = if mv.rot {
                    let sn = if mv.k > 0 { snp } else { -snp };
                    let (rx, ry) = (mo.x0 - mv.px, mo.y0 - mv.py);
                    (mv.px + rx * csp - ry * sn, mv.py + rx * sn + ry * csp)
                } else { (mo.x0 + mv.dx * t, mo.y0 + mv.dy * t) };
                pos[m] = (x, y);
                for s in &stat { if r2(x - s.0) + r2(y - s.1) < aa2 { self.fail("collision with an atom", s.2, s.3); return; } }
                for s in &prod { if r2(x - s.0) + r2(y - s.1) < ap2 { self.fail("collision with an atom being produced", s.2, s.3); return; } }
                for b in bases.iter().filter(|b| !b.moving) { if r2(x - b.x) + r2(y - b.y) < ab2 { let (u, v) = from_xy(b.x, b.y); self.fail("atom hit an arm base", u, v); return; } }
                for &(bx, by) in &mb { if r2(x - bx) + r2(y - by) < ab2 { let (u, v) = from_xy(bx, by); self.fail("atom hit an arm base", u, v); return; } }
                if self.area.is_some() {
                    let (hu, hv) = from_xy(x, y);
                    for d in -1i32..6 {
                        let (nu, nv) = if d < 0 { (hu, hv) } else { (hu + DIRS[d as usize].0, hv + DIRS[d as usize].1) };
                        let (cx, cy) = (nu as f64 + nv as f64 / 2.0, nv as f64 * SQ3_2);
                        if r2(x - cx) + r2(y - cy) < aa2 { self.mark(nu, nv); }
                    }
                }
            }
            if moves.len() > 1 {
                for m in 0..movers.len() { for n in (m + 1)..movers.len() {
                    if movers[m].mv == movers[n].mv { continue; }
                    if r2(pos[m].0 - pos[n].0) + r2(pos[m].1 - pos[n].1) < aa2 { let (u, v) = from_xy(pos[m].0, pos[m].1); self.fail("moving atoms collided", u, v); return; }
                }}
            }
            progress += inc;
        }
        // ---- apply
        for mo in &movers { let a = self.atoms[mo.slot as usize]; self.grid.remove(&hex_key(a.u, a.v)); }
        for mo in &movers {
            let mv = &moves[mo.mv];
            let a = &mut self.atoms[mo.slot as usize];
            if mv.rot {
                let (ru, rv) = rot_hex(a.u - mv.cu, a.v - mv.cv, mv.k);
                a.u = mv.cu + ru; a.v = mv.cv + rv; a.b = rot_mask(a.b, mv.k); a.t = rot_tri(a.t, mv.k);
            } else { a.u += mv.du; a.v += mv.dv; }
            let (u, v) = (a.u, a.v);
            let k = hex_key(u, v);
            if self.grid.contains_key(&k) { self.fail("atoms overlap", u, v); return; }
            self.grid.insert(k, mo.slot);
            self.mark(u, v);
        }
        self.apply_arm_updates(upds.iter().map(|u| (u.arm, u.rot, u.len, u.tr)));
    }

    fn apply_arm_updates(&mut self, ups: impl Iterator<Item = (usize, i32, i32, Option<(i32, i32, i32)>)>) {
        for (arm, rot, len, tr) in ups {
            let s = &mut self.arms[arm];
            if rot != 0 { s.rot = mod6(s.rot + rot); }
            if len != 0 { s.len += len; }
            if let Some((du, dv, j)) = tr { s.u += du; s.v += dv; s.track_idx = j; }
        }
    }

    /// One cycle. `ov` overrides the tape instruction per arm (used by the planners).
    pub fn step(&mut self, rt: &Runtime, ov: Option<&[u8]>) {
        self.grab_phase(rt, ov);
        self.post_half(rt, 1);
        self.motion_phase(rt, ov);
        if self.err.is_none() { self.post_half(rt, 2); }
        self.cycle += 1;
        if self.err.is_none() && !rt.outputs.is_empty() {
            self.done = self.out_count.iter().min().copied().unwrap_or(0) >= rt.target;
        }
    }
}

// ---------------------------------------------------------------- scoring
pub fn solution_cost(sol: &Solution) -> u32 {
    let mut c = 0;
    let mut seen: Vec<&Vec<(i32, i32)>> = vec![];
    for a in &sol.arms {
        c += a.kind.cost();
        if let Some(t) = &a.track { if !seen.contains(&&t.hexes) { seen.push(&t.hexes); c += TRACK_COST * t.hexes.len() as u32; } }
    }
    for g in &sol.glyphs { c += g.kind.cost(); }
    c + TRACK_COST * sol.spare_track.len() as u32
}
pub fn instruction_count(sol: &Solution) -> u32 { sol.arms.iter().map(|a| a.tape.bytes().filter(|&c| c != b'O').count() as u32).sum() }

/// A product prepared for partial matching: its cells in all 6 rotations.
pub struct Prep { pub size: usize, pub rots: Vec<(Vec<Cell>, FxHashMap<u32, Cell>)> }
pub fn prep_product(m: &Molecule) -> Prep {
    Prep { size: m.atoms.len(), rots: (0..6).map(|r| { let cells = place_molecule(m, 0, 0, r); let map = cells.iter().map(|c| (hex_key(c.u, c.v), *c)).collect(); (cells, map) }).collect() }
}
/// How close is element `have` to the wanted element (1 = same, partial = can still be converted).
#[inline]
pub fn el_credit(have: u8, want: u8) -> f64 {
    if have == want { return 1.0; }
    if is_metal(have) && is_metal(want) && have > want { return 0.55 - 0.07 * (have - want) as f64; }
    if is_cardinal(have) && want == SALT { return 0.6; }
    0.0
}
pub fn match_component(st: &State, comp: &[u32], prep: &Prep) -> f64 {
    let mut best = 0.0f64;
    for (cells, map) in &prep.rots {
        for &sa in comp {
            let a = st.atoms[sa as usize];
            for c in cells {
                if el_credit(a.el, c.el) == 0.0 { continue; }
                let (ou, ov) = (c.u - a.u, c.v - a.v);
                let mut m = 0.0;
                for &sx in comp {
                    let x = st.atoms[sx as usize];
                    if let Some(e) = map.get(&hex_key(x.u + ou, x.v + ov)) {
                        let cr = el_credit(x.el, e.el);
                        if cr > 0.0 { m += cr * if e.b == x.b && e.t == x.t { 1.0 } else { 0.75 }; }
                    }
                }
                if m > best { best = m; }
            }
        }
    }
    let extra = comp.len().saturating_sub(prep.size) as f64;
    (best - 0.5 * extra).max(0.0)
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct EvalResult {
    pub ok: bool, pub compile_error: bool, pub err: Option<String>, pub cycles: u32, pub outputs: u32,
    pub out_frac: f64, pub best_out: f64, pub best_asm: f64, pub period: i32,
    #[serde(skip)] pub events: Option<Events>, pub score: Option<Score>,
}
#[derive(Clone, Copy, Debug)]
pub struct EvalOpts { pub max_cycles: u32, pub progress: bool, pub early_stop: u32, pub area: bool }
impl Default for EvalOpts { fn default() -> Self { EvalOpts { max_cycles: 3000, progress: false, early_stop: 0, area: true } } }
impl EvalOpts {
    /// For a machine that is already known to work: constructed ones can take long.
    pub fn stored() -> Self { EvalOpts { max_cycles: 30000, ..Default::default() } }
}

pub fn evaluate(p: &Puzzle, sol: &Solution, opts: EvalOpts) -> EvalResult {
    let rt = match compile(p, sol, CompileOpts::default()) { Ok(r) => r, Err(e) => return EvalResult { compile_error: true, err: Some(e), ..Default::default() } };
    let mut st = State::new(&rt, opts.area, opts.progress);
    let (mut best_out, mut best_asm) = (0.0f64, 0.0f64);
    let preps: Vec<Prep> = if opts.progress { p.products.iter().map(prep_product).collect() } else { vec![] };
    while !st.done && st.err.is_none() && st.cycle < opts.max_cycles {
        st.step(&rt, None);
        if opts.progress && st.err.is_none() {
            let mut s = 0.0;
            for o in &rt.outputs {
                let mut m = 0.0;
                for c in &o.cells {
                    if let Some(a) = st.at(c.u, c.v) {
                        let a = st.atoms[a as usize];
                        let cr = el_credit(a.el, c.el);
                        if cr > 0.0 { m += cr * if a.b == c.b { 1.0 } else { 0.6 }; }
                    }
                }
                s += m / o.cells.len() as f64;
            }
            s /= rt.outputs.len().max(1) as f64;
            if s > best_out { best_out = s; }
            if st.cycle & 1 == 0 {
                for comp in st.components() { for p in &preps { let m = match_component(&st, &comp, p) / p.size as f64; if m > best_asm { best_asm = m; } } }
            }
        }
        if opts.early_stop > 0 && st.cycle >= opts.early_stop && st.out_count.iter().sum::<u32>() == 0 { break; }
    }
    let outputs: u32 = st.out_count.iter().map(|&c| c.min(rt.target)).sum();
    let mut res = EvalResult {
        ok: st.done && st.err.is_none(), compile_error: false, err: st.err.clone(), cycles: st.cycle, outputs,
        out_frac: outputs as f64 / (rt.target as f64 * rt.outputs.len().max(1) as f64), best_out, best_asm, period: rt.period, events: st.ev, score: None,
    };
    if !res.ok && res.err.is_none() { res.err = Some(if st.cycle >= opts.max_cycles { "did not finish".into() } else { "stopped early (no output)".into() }); }
    if res.ok {
        let cost = solution_cost(sol);
        let area = st.area.as_ref().map_or(0, |a| a.len() as u32);
        res.score = Some(Score { cost, cycles: st.cycle, area, instr: instruction_count(sol), sum: cost + st.cycle + area });
    }
    res
}
