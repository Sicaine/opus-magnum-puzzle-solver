//! Layout helpers shared by the solvers: reach sets, anchored part placement, tracks, the uniform
//! and the learned (policy-driven) hub-layout samplers, and tape builders.

use super::{choose, Decision, Policy};
use crate::chem::*;
use crate::geom::*;
use crate::sim::*;
use rustc_hash::FxHashSet;

pub fn arm_weight(a: ArmType) -> f64 { match a { ArmType::Arm1 => 4.0, ArmType::Piston => 1.2, ArmType::Arm2 => 2.0, _ => 1.5 } }
pub fn pick_arm_type(rng: &mut Rng, an: &Analysis) -> ArmType {
    let types: Vec<(ArmType, f64)> = if an.arm_types.is_empty() { vec![(ArmType::Arm1, 1.0)] } else { an.arm_types.iter().map(|&a| (a, arm_weight(a))).collect() };
    rng.weighted(&types)
}

/// Hexes a gripper of `arm` can reach (over every track position, every length for pistons).
pub fn reach_list(arm: &ArmPart) -> Vec<(i32, i32)> {
    let lens: Vec<i32> = if arm.kind.piston() { vec![1, 2, 3] } else { vec![arm.len] };
    let bases: Vec<(i32, i32)> = arm.track.as_ref().map_or(vec![(arm.u, arm.v)], |t| t.hexes.clone());
    let own: FxHashSet<u32> = bases.iter().map(|&(u, v)| hex_key(u, v)).collect();
    let mut seen = FxHashSet::default();
    let mut out = vec![];
    for &(bu, bv) in &bases { for &l in &lens { for d in DIRS {
        let (u, v) = (bu + d.0 * l, bv + d.1 * l);
        let k = hex_key(u, v);
        if !own.contains(&k) && seen.insert(k) { out.push((u, v)); }
    }}}
    out
}
/// Which parts of a layout some gripper can reach, as [inputs, outputs, bonder, unbonder, projection].
/// Every input and output needs one reachable cell, and a two-cell glyph needs both, on at least one
/// glyph of its type (parts the layout does not have count as reachable). It ignores collisions and
/// molecules carried onto a cell, see `tests/rl.rs` for how it does on real machines.
pub fn reachable_parts(p: &Puzzle, sol: &Solution) -> [bool; 5] {
    let reach: FxHashSet<u32> = sol.arms.iter().flat_map(reach_list).map(|(u, v)| hex_key(u, v)).collect();
    let on = |&(u, v): &(i32, i32)| reach.contains(&hex_key(u, v));
    let io = |parts: &[IoPart], mols: &[Molecule]| parts.iter().all(|x| {
        let cells: Vec<(i32, i32)> = mols[x.idx].atoms.iter().map(|a| (a.u, a.v)).collect();
        cells_at(&cells, x.u, x.v, x.rot).iter().any(on)
    });
    let glyph = |k: GlyphType| { let mut g = sol.glyphs.iter().filter(|g| g.kind == k).peekable(); g.peek().is_none() || g.any(|g| cells_at(g.kind.cells(), g.u, g.v, g.rot).iter().all(on)) };
    [io(&sol.inputs, &p.reagents), io(&sol.outputs, &p.products), glyph(GlyphType::Bonder), glyph(GlyphType::Unbonder), glyph(GlyphType::Proj)]
}
pub fn straight_track(rng: &mut Rng, arm: &ArmPart, n: usize) -> Track {
    let d = DIRS[rng.int(6)];
    Track { hexes: (0..n as i32).map(|i| (arm.u + d.0 * i, arm.v + d.1 * i)).collect() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartRef { Input(usize), Output(usize), Glyph(usize) }
pub fn all_parts(sol: &Solution) -> Vec<PartRef> {
    (0..sol.inputs.len()).map(PartRef::Input).chain((0..sol.outputs.len()).map(PartRef::Output)).chain((0..sol.glyphs.len()).map(PartRef::Glyph)).collect()
}
pub fn part_pose(sol: &Solution, r: PartRef) -> (i32, i32, i32) {
    match r { PartRef::Input(i) => (sol.inputs[i].u, sol.inputs[i].v, sol.inputs[i].rot), PartRef::Output(i) => (sol.outputs[i].u, sol.outputs[i].v, sol.outputs[i].rot), PartRef::Glyph(i) => (sol.glyphs[i].u, sol.glyphs[i].v, sol.glyphs[i].rot) }
}
pub fn set_pose(sol: &mut Solution, r: PartRef, (u, v, rot): (i32, i32, i32)) {
    match r { PartRef::Input(i) => { let x = &mut sol.inputs[i]; x.u = u; x.v = v; x.rot = rot; } PartRef::Output(i) => { let x = &mut sol.outputs[i]; x.u = u; x.v = v; x.rot = rot; } PartRef::Glyph(i) => { let x = &mut sol.glyphs[i]; x.u = u; x.v = v; x.rot = rot; } }
}
pub fn part_cells(p: &Puzzle, sol: &Solution, r: PartRef) -> Vec<(i32, i32)> {
    match r {
        PartRef::Input(i) => p.reagents[sol.inputs[i].idx].atoms.iter().map(|a| (a.u, a.v)).collect(),
        PartRef::Output(i) => p.products[sol.outputs[i].idx].atoms.iter().map(|a| (a.u, a.v)).collect(),
        PartRef::Glyph(i) => sol.glyphs[i].kind.cells().to_vec(),
    }
}
pub fn cells_at(cells: &[(i32, i32)], u: i32, v: i32, rot: i32) -> Vec<(i32, i32)> {
    cells.iter().map(|&(cu, cv)| { let (ru, rv) = rot_hex(cu, cv, rot); (u + ru, v + rv) }).collect()
}
pub fn occupied_by(p: &Puzzle, sol: &Solution, skip: Option<PartRef>) -> FxHashSet<u32> {
    let mut occ = FxHashSet::default();
    for a in &sol.arms {
        occ.insert(hex_key(a.u, a.v));
        if let Some(t) = &a.track { for &(u, v) in &t.hexes { occ.insert(hex_key(u, v)); } }
    }
    for r in all_parts(sol) {
        if Some(r) == skip { continue; }
        let (u, v, rot) = part_pose(sol, r);
        for (x, y) in cells_at(&part_cells(p, sol, r), u, v, rot) { occ.insert(hex_key(x, y)); }
    }
    occ
}
/// Place a part so one of its cells lands on a random anchor, without overlapping `occ`.
pub fn place_anchored(rng: &mut Rng, cells: &[(i32, i32)], anchors: &[(i32, i32)], occ: &mut FxHashSet<u32>, tries: usize, anchor_set: Option<&FxHashSet<u32>>, want_two: bool) -> Option<(i32, i32, i32)> {
    if anchors.is_empty() { return None; }
    for _ in 0..tries {
        let rot = rng.int(6) as i32;
        let rc = cells_at(cells, 0, 0, rot);
        let ci = rng.int(rc.len());
        let a = *rng.pick(anchors);
        let (u, v) = (a.0 - rc[ci].0, a.1 - rc[ci].1);
        let abs = cells_at(cells, u, v, rot);
        if abs.iter().any(|&(x, y)| occ.contains(&hex_key(x, y))) { continue; }
        if want_two { if let Some(s) = anchor_set { if abs.iter().filter(|&&(x, y)| s.contains(&hex_key(x, y))).count() < 2 { continue; } } }
        for (x, y) in abs { occ.insert(hex_key(x, y)); }
        return Some((u, v, rot));
    }
    None
}
pub fn glyph_list(rng: &mut Rng, an: &Analysis, extra_bonder: f64) -> Vec<GlyphType> {
    let mut out: Vec<GlyphType> = GLYPH_ORDER.iter().copied().chain([GlyphType::Multi]).filter(|g| an.need(*g)).collect();
    if an.need(GlyphType::Bonder) && extra_bonder > 0.0 && rng.chance(extra_bonder) { out.push(GlyphType::Bonder); }
    out
}
/// Place every part the recipe needs around the given arms (anchored on reachable hexes).
pub fn layout_around(p: &Puzzle, an: &Analysis, rng: &mut Rng, arms: Vec<ArmPart>, free_p: f64, extra_bonder: f64) -> Option<Solution> {
    let mut sol = Solution { arms, ..Default::default() };
    let mut anchors = vec![]; let mut anchor_set = FxHashSet::default();
    for a in &sol.arms { for h in reach_list(a) { if anchor_set.insert(hex_key(h.0, h.1)) { anchors.push(h); } } }
    let mut occ: FxHashSet<u32> = FxHashSet::default();
    for a in &sol.arms { occ.insert(hex_key(a.u, a.v)); if let Some(t) = &a.track { for &(u, v) in &t.hexes { occ.insert(hex_key(u, v)); } } }
    let place = |rng: &mut Rng, cells: &[(i32, i32)], two: bool, occ: &mut FxHashSet<u32>| -> Option<(i32, i32, i32)> {
        if free_p > 0.0 && rng.chance(free_p) {
            let fake: Vec<(i32, i32)> = (0..8).map(|_| (rng.range(-4, 4), rng.range(-4, 4))).collect();
            return place_anchored(rng, cells, &fake, occ, 20, None, false);
        }
        place_anchored(rng, cells, &anchors, occ, 40, Some(&anchor_set), two)
    };
    for &i in &an.reagents_used {
        let cells: Vec<(i32, i32)> = p.reagents[i].atoms.iter().map(|a| (a.u, a.v)).collect();
        let (u, v, rot) = place(rng, &cells, false, &mut occ)?;
        sol.inputs.push(IoPart { idx: i, u, v, rot });
    }
    for g in glyph_list(rng, an, extra_bonder) {
        let two = g == GlyphType::Bonder && rng.chance(0.5);
        let pos = place(rng, g.cells(), two, &mut occ).or_else(|| if two { place(rng, g.cells(), false, &mut occ) } else { None })?;
        sol.glyphs.push(GlyphPart { kind: g, u: pos.0, v: pos.1, rot: pos.2 });
    }
    for i in 0..p.products.len() {
        let cells: Vec<(i32, i32)> = p.products[i].atoms.iter().map(|a| (a.u, a.v)).collect();
        let (u, v, rot) = place(rng, &cells, false, &mut occ)?;
        sol.outputs.push(IoPart { idx: i, u, v, rot });
    }
    Some(sol)
}
pub fn hub_layout(p: &Puzzle, an: &Analysis, rng: &mut Rng, kind: Option<ArmType>, len: i32, track_n: usize) -> Option<Solution> {
    let kind = kind.unwrap_or_else(|| pick_arm_type(rng, an));
    let len = if len > 0 { len } else if kind.piston() { rng.weighted(&[(1, 3.0), (2, 1.0)]) } else { rng.weighted(&[(1, 6.0), (2, 3.0), (3, 1.0)]) };
    let mut arm = ArmPart { kind, u: 0, v: 0, rot: 0, len, start: 0, tape: String::new(), track: None };
    if track_n > 0 && an.allowed_track { arm.track = Some(Track { hexes: (0..track_n as i32).map(|i| (i, 0)).collect() }); }
    layout_around(p, an, rng, vec![arm], 0.0, 0.15)
}

/// Hub layout where every choice (arm type/length, track, each part's exact placement) is drawn
/// from a policy; `seq` records the decisions, `force` reproduces a given layout's decisions.
pub fn sample_hub_layout(p: &Puzzle, an: &Analysis, rng: &mut Rng, pol: Option<&Policy>, mut seq: Option<&mut Vec<Decision>>, force: Option<&Solution>, tracks: bool) -> Option<Solution> {
    let types = if an.arm_types.is_empty() { vec![ArmType::Arm1] } else { an.arm_types.clone() };
    let mut arm_c = vec![];
    for t in types { for l in if t.piston() { vec![1, 2] } else { vec![1, 2, 3] } { arm_c.push((format!("A:{}:{}", t.name(), l), (t, l))); } }
    let fa = force.map(|f| &f.arms[0]);
    let want = fa.map(|a| format!("A:{}:{}", a.kind.name(), a.len));
    let (_, (kind, len)) = choose(&arm_c, pol, rng, seq.as_deref_mut(), want.as_deref());
    let mut arm = ArmPart { kind, u: 0, v: 0, rot: 0, len, start: 0, tape: String::new(), track: None };
    if tracks && an.allowed_track {
        let ft = force.map(|f| match &f.arms[0].track { Some(t) => format!("T:{}", t.hexes.len()), None => "T:0".into() });
        let tc: Vec<(String, usize)> = [0usize, 2, 3, 4].iter().map(|&n| (format!("T:{n}"), n)).collect();
        let (_, n) = choose(&tc, pol, rng, seq.as_deref_mut(), ft.as_deref());
        if n > 0 { arm.track = Some(Track { hexes: (0..n as i32).map(|i| (i, 0)).collect() }); }
    }
    let anchors = reach_list(&arm);
    let mut occ: FxHashSet<u32> = FxHashSet::default();
    occ.insert(hex_key(0, 0));
    if let Some(t) = &arm.track { for &(u, v) in &t.hexes { occ.insert(hex_key(u, v)); } }
    // items: inputs, glyphs, optional extra bonder, outputs
    #[derive(Clone)] enum It { In(usize), Gl(GlyphType), Out(usize) }
    let mut items: Vec<It> = an.reagents_used.iter().map(|&i| It::In(i)).collect();
    for g in GLYPH_ORDER.iter().copied().chain([GlyphType::Multi]) { if an.need(g) { items.push(It::Gl(g)); } }
    if an.need(GlyphType::Bonder) {
        let want_xb = force.map(|f| if f.glyphs.iter().filter(|g| g.kind == GlyphType::Bonder).count() > 1 { "XB:1" } else { "XB:0" });
        let (c, _) = choose(&[("XB:0".to_string(), ()), ("XB:1".to_string(), ())], pol, rng, seq.as_deref_mut(), want_xb);
        if c == "XB:1" { items.push(It::Gl(GlyphType::Bonder)); }
    }
    for i in 0..p.products.len() { items.push(It::Out(i)); }
    let mut sol = Solution { arms: vec![arm], ..Default::default() };
    let mut queue_in: Vec<IoPart> = force.map_or(vec![], |f| f.inputs.clone());
    let mut queue_out: Vec<IoPart> = force.map_or(vec![], |f| f.outputs.clone());
    let mut queue_gl: Vec<GlyphPart> = force.map_or(vec![], |f| f.glyphs.clone());
    // nothing reads the decision codes: the same uniform draw without a string per candidate
    let plain = pol.is_none() && seq.is_none() && force.is_none();
    for (j, it) in items.iter().enumerate() {
        let (kind_s, key_s, cells): (&str, String, Vec<(i32, i32)>) = match it {
            It::In(i) => ("input", i.to_string(), p.reagents[*i].atoms.iter().map(|a| (a.u, a.v)).collect()),
            It::Out(i) => ("output", i.to_string(), p.products[*i].atoms.iter().map(|a| (a.u, a.v)).collect()),
            It::Gl(g) => ("glyph", g.name().to_string(), g.cells().to_vec()),
        };
        if plain {
            let mut seen = FxHashSet::default();
            let mut cands: Vec<(i32, i32, i32)> = vec![];
            for a in &anchors { for rot in 0..6 {
                for c in cells_at(&cells, 0, 0, rot) {
                    let (u, v) = (a.0 - c.0, a.1 - c.1);
                    if !seen.insert((u, v, rot)) { continue; }
                    if cells_at(&cells, u, v, rot).iter().any(|&(x, y)| occ.contains(&hex_key(x, y))) { continue; }
                    cands.push((u, v, rot));
                }
            }}
            if cands.is_empty() { return None; }
            let (u, v, rot) = cands[((rng.next_f64() * cands.len() as f64) as usize).min(cands.len() - 1)];
            for (x, y) in cells_at(&cells, u, v, rot) { occ.insert(hex_key(x, y)); }
            match it {
                It::In(i) => sol.inputs.push(IoPart { idx: *i, u, v, rot }),
                It::Out(i) => sol.outputs.push(IoPart { idx: *i, u, v, rot }),
                It::Gl(g) => sol.glyphs.push(GlyphPart { kind: *g, u, v, rot }),
            }
            continue;
        }
        let mut seen = FxHashSet::default();
        let mut cands: Vec<(String, (i32, i32, i32))> = vec![];
        for a in &anchors { for rot in 0..6 {
            for c in cells_at(&cells, 0, 0, rot) {
                let (u, v) = (a.0 - c.0, a.1 - c.1);
                let code = format!("P:{kind_s}:{key_s}:{j}:{u},{v},{rot}");
                if !seen.insert(code.clone()) { continue; }
                if cells_at(&cells, u, v, rot).iter().any(|&(x, y)| occ.contains(&hex_key(x, y))) { continue; }
                cands.push((code, (u, v, rot)));
            }
        }}
        if cands.is_empty() { return None; }
        let want: Option<String> = if force.is_some() {
            let t: Option<(i32, i32, i32)> = match it {
                It::In(i) => queue_in.iter().position(|x| x.idx == *i).map(|k| { let x = queue_in.remove(k); (x.u, x.v, x.rot) }),
                It::Out(i) => queue_out.iter().position(|x| x.idx == *i).map(|k| { let x = queue_out.remove(k); (x.u, x.v, x.rot) }),
                It::Gl(g) => queue_gl.iter().position(|x| x.kind == *g).map(|k| { let x = queue_gl.remove(k); (x.u, x.v, x.rot) }),
            };
            t.map(|(u, v, rot)| format!("P:{kind_s}:{key_s}:{j}:{u},{v},{rot}"))
        } else { None };
        let (_, (u, v, rot)) = choose(&cands, pol, rng, seq.as_deref_mut(), want.as_deref());
        for (x, y) in cells_at(&cells, u, v, rot) { occ.insert(hex_key(x, y)); }
        match it {
            It::In(i) => sol.inputs.push(IoPart { idx: *i, u, v, rot }),
            It::Out(i) => sol.outputs.push(IoPart { idx: *i, u, v, rot }),
            It::Gl(g) => sol.glyphs.push(GlyphPart { kind: *g, u, v, rot }),
        }
    }
    Some(sol)
}

// ---------------------------------------------------------------- tapes
const TAPE_W: [(u8, f64); 7] = [(b'f', 2.0), (b'r', 2.0), (b'a', 2.2), (b'd', 2.2), (b'q', 0.6), (b'e', 0.6), (b'O', 0.5)];
pub fn rand_instr(rng: &mut Rng, arm: &ArmPart) -> u8 {
    let mut w: Vec<(u8, f64)> = TAPE_W.to_vec();
    if arm.kind.piston() { w.push((b'w', 1.0)); w.push((b's', 1.0)); }
    rng.weighted(&w)
}
pub fn random_tape(rng: &mut Rng, arm: &ArmPart) -> String {
    let n = rng.range(4, 12);
    let mut t: String = (0..n).map(|_| rand_instr(rng, arm) as char).collect();
    if rng.chance(0.6) { t.push('X'); }
    t
}
fn turn(k: i32) -> String { (if k > 0 { "a" } else { "d" }).repeat(k.unsigned_abs() as usize) }
/// "turn to a pick-up spot, grab, turn k (maybe pivot / extend), drop"
pub fn macro_move(rng: &mut Rng, arm: &ArmPart) -> String {
    let mut m = if rng.chance(0.4) { turn(*rng.pick(&[-2, -1, 1, 2])) } else { String::new() };
    m.push('f');
    if arm.kind.piston() && rng.chance(0.4) { m.push(*rng.pick(&['w', 's'])); }
    m += &turn(*rng.pick(&[-3, -2, -1, 1, 2, 3]));
    if rng.chance(0.25) { m.push(*rng.pick(&['q', 'e'])); }
    m.push('r');
    m
}
pub fn macro_tape(rng: &mut Rng, arm: &ArmPart) -> String {
    let n = rng.weighted(&[(1, 3.0), (2, 3.0), (3, 1.0)]);
    let mut t = String::new();
    for _ in 0..n { t += &macro_move(rng, arm); }
    t + "X"
}
#[derive(Clone, Debug)]
pub struct Station { pub i: i32, pub d: i32, pub kind: String }
/// Where the parts sit around an arm: (track offset, direction, part kind) for every reachable cell.
pub fn arm_stations(p: &Puzzle, sol: &Solution, arm: &ArmPart) -> Vec<Station> {
    let mut owner = rustc_hash::FxHashMap::default();
    for r in all_parts(sol) {
        let (u, v, rot) = part_pose(sol, r);
        let kind = match r { PartRef::Input(_) => "input".to_string(), PartRef::Output(_) => "output".to_string(), PartRef::Glyph(i) => format!("glyph:{}", sol.glyphs[i].kind.name()) };
        for (x, y) in cells_at(&part_cells(p, sol, r), u, v, rot) { owner.insert(hex_key(x, y), kind.clone()); }
    }
    let bases: Vec<(i32, i32)> = arm.track.as_ref().map_or(vec![(arm.u, arm.v)], |t| t.hexes.clone());
    let i0 = bases.iter().position(|&(u, v)| u == arm.u && v == arm.v).unwrap_or(0) as i32;
    let mut out = vec![];
    for (i, &(bu, bv)) in bases.iter().enumerate() {
        for d in 0..6 {
            let k = hex_key(bu + DIRS[d].0 * arm.len, bv + DIRS[d].1 * arm.len);
            if let Some(kind) = owner.get(&k) { out.push(Station { i: i as i32 - i0, d: d as i32, kind: kind.clone() }); }
        }
    }
    out
}
/// Station-aware route: "turn (and travel) to a part, grab, turn to another part, drop", repeated.
pub fn route_tape(rng: &mut Rng, arm: &ArmPart, st: &[Station], transfers: usize) -> String {
    if st.is_empty() { return macro_tape(rng, arm); }
    let (mut cur, mut pos) = (arm.rot, 0i32);
    let mut t = String::new();
    let go = |t: &mut String, s: &Station, cur: &mut i32, pos: &mut i32| {
        while *pos < s.i { t.push('g'); *pos += 1; }
        while *pos > s.i { t.push('t'); *pos -= 1; }
        let mut k = mod6(s.d - *cur); if k > 3 { k -= 6; }
        *t += &turn(k); *cur = s.d;
    };
    let ins: Vec<&Station> = st.iter().filter(|x| x.kind == "input").collect();
    let mids: Vec<&Station> = st.iter().filter(|x| x.kind.starts_with("glyph")).collect();
    let outs: Vec<&Station> = st.iter().filter(|x| x.kind == "output").collect();
    let all: Vec<&Station> = st.iter().collect();
    let n = if transfers > 0 { transfers } else { rng.weighted(&[(1usize, 2.0), (2, 3.0), (3, 3.0), (4, 2.0), (5, 1.0)]) };
    for _ in 0..n {
        let from_pool = if !ins.is_empty() && (rng.chance(0.65) || mids.is_empty()) { &ins } else if !mids.is_empty() { &mids } else { &all };
        let from = (*rng.pick(from_pool)).clone();
        let to_pool = if rng.chance(0.5) && !mids.is_empty() { &mids } else if !outs.is_empty() && rng.chance(0.6) { &outs } else { &all };
        let to = (*rng.pick(to_pool)).clone();
        go(&mut t, &from, &mut cur, &mut pos); t.push('f');
        if to.d == from.d && to.i == from.i { t.push(*rng.pick(&['a', 'd'])); if !rng.chance(0.5) { t.push('a'); } }
        go(&mut t, &to, &mut cur, &mut pos);
        if rng.chance(0.2) { t.push(*rng.pick(&['q', 'e'])); }
        t.push('r');
    }
    t + "X"
}
