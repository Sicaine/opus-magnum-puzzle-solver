//! Elements, parts, molecules and recipe analysis (port of the JS engine's analysis).

use crate::geom::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::time::Instant;

// ---------------------------------------------------------------- elements (game ids)
pub const SALT: u8 = 1;
pub const AIR: u8 = 2;
pub const EARTH: u8 = 3;
pub const FIRE: u8 = 4;
pub const WATER: u8 = 5;
pub const QS: u8 = 6;
pub const GOLD: u8 = 7;
pub const SILVER: u8 = 8;
pub const COPPER: u8 = 9;
pub const IRON: u8 = 10;
pub const TIN: u8 = 11;
pub const LEAD: u8 = 12;
pub const VITAE: u8 = 13;
pub const MORS: u8 = 14;
pub const REPEAT: u8 = 15;
pub const QUINT: u8 = 16;

#[inline] pub fn is_cardinal(e: u8) -> bool { (2..=5).contains(&e) }
#[inline] pub fn is_metal(e: u8) -> bool { (7..=12).contains(&e) }
pub fn el_sym(e: u8) -> &'static str {
    ["?", "Sa", "Ai", "Ea", "Fi", "Wa", "Qs", "Au", "Ag", "Cu", "Fe", "Sn", "Pb", "Vi", "Mo", "··", "Qn"].get(e as usize).copied().unwrap_or("?")
}

// ---------------------------------------------------------------- parts
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GlyphType { Bonder, Unbonder, Triplex, Multi, Calc, Dup, Proj, Purif, Anim, Disp, Unif, Disposal, Reject, Divide, Prolif }
pub const N_GLYPHS: usize = 15;
pub const ALL_GLYPHS: [GlyphType; N_GLYPHS] = [GlyphType::Reject, GlyphType::Divide, GlyphType::Prolif, GlyphType::Bonder, GlyphType::Unbonder, GlyphType::Triplex, GlyphType::Multi, GlyphType::Calc, GlyphType::Dup, GlyphType::Proj, GlyphType::Purif, GlyphType::Anim, GlyphType::Disp, GlyphType::Unif, GlyphType::Disposal];
/// order in which solvers place the glyphs a recipe needs
pub const GLYPH_ORDER: [GlyphType; 14] = [GlyphType::Unbonder, GlyphType::Prolif, GlyphType::Divide, GlyphType::Reject, GlyphType::Disp, GlyphType::Unif, GlyphType::Anim, GlyphType::Dup, GlyphType::Calc, GlyphType::Purif, GlyphType::Proj, GlyphType::Bonder, GlyphType::Triplex, GlyphType::Disposal];

impl GlyphType {
    pub fn name(self) -> &'static str {
        use GlyphType::*;
        match self { Bonder => "bonder", Unbonder => "unbonder", Triplex => "triplex", Multi => "multi", Calc => "calc", Dup => "dup", Proj => "proj", Purif => "purif", Anim => "anim", Disp => "disp", Unif => "unif", Disposal => "disposal", Reject => "reject", Divide => "divide", Prolif => "prolif" }
    }
    pub fn from_name(s: &str) -> Option<Self> { ALL_GLYPHS.iter().copied().find(|g| g.name() == s) }
    pub fn label(self) -> &'static str {
        use GlyphType::*;
        match self { Bonder => "Bonder", Unbonder => "Unbonder", Triplex => "Triplex bonder", Multi => "Multi-bonder", Calc => "Calcification", Dup => "Duplication", Proj => "Projection", Purif => "Purification", Anim => "Animismus", Disp => "Dispersion", Unif => "Unification", Disposal => "Disposal", Reject => "Rejection", Divide => "Division", Prolif => "Proliferation" }
    }
    pub fn file_name(self) -> &'static str {
        use GlyphType::*;
        match self { Bonder => "bonder", Unbonder => "unbonder", Triplex => "bonder-prisma", Multi => "bonder-speed", Calc => "glyph-calcification", Dup => "glyph-duplication", Proj => "glyph-projection", Purif => "glyph-purification", Anim => "glyph-life-and-death", Disp => "glyph-dispersion", Unif => "glyph-unification", Disposal => "glyph-disposal", Reject => "glyph-rejection", Divide => "glyph-division", Prolif => "glyph-proliferation" }
    }
    pub fn cost(self) -> u32 {
        use GlyphType::*;
        match self { Bonder | Unbonder | Calc => 10, Triplex | Dup | Proj | Purif | Anim | Disp | Unif | Reject | Divide => 20, Multi => 30, Prolif => 40, Disposal => 0 }
    }
    pub fn bit(self) -> u32 {
        use GlyphType::*;
        match self { Bonder => 8, Unbonder => 9, Triplex => 11, Multi => 10, Calc => 12, Dup => 13, Proj => 14, Purif => 15, Anim => 16, Disp | Unif => 18, Disposal => 17, Reject => 19, Divide => 20, Prolif => 21 }
    }
    pub fn cells(self) -> &'static [(i32, i32)] {
        use GlyphType::*;
        match self {
            Bonder | Unbonder | Dup | Proj => &[(0, 0), (1, 0)],
            Triplex => &[(0, 0), (0, 1), (1, 0)],
            Multi => &[(0, 0), (1, 0), (0, -1), (-1, 1)],
            Calc => &[(0, 0)],
            Purif => &[(0, 0), (1, 0), (0, 1)],
            Anim => &[(0, 0), (1, 0), (0, 1), (1, -1)],
            Disp => &[(0, 0), (1, 0), (1, -1), (0, -1), (-1, 0)],
            Unif => &[(0, 0), (0, 1), (-1, 1), (0, -1), (1, -1)],
            Disposal => &[(0, 0), (1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)],
            Reject => &[(0, 0), (1, 0)],
            Divide => &[(0, 0), (1, 0), (-1, 0)],
            // source metal, quicksilver, output, then two cells that only take up room
            Prolif => &[(-1, 1), (1, 1), (1, -1), (1, 0), (0, 1), (0, 0)],
        }
    }
    pub fn idx(self) -> usize { self as usize }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArmType { Arm1, Arm2, Arm3, Arm6, Piston, Wheel, Ravari }
pub const ALL_ARMS: [ArmType; 5] = [ArmType::Arm1, ArmType::Arm2, ArmType::Arm3, ArmType::Arm6, ArmType::Piston];
impl ArmType {
    pub fn name(self) -> &'static str { match self { ArmType::Arm1 => "arm1", ArmType::Arm2 => "arm2", ArmType::Arm3 => "arm3", ArmType::Arm6 => "arm6", ArmType::Piston => "piston", ArmType::Wheel => "baron", ArmType::Ravari => "ravari" } }
    pub fn from_name(s: &str) -> Option<Self> { ALL_ARMS.iter().copied().chain([ArmType::Wheel, ArmType::Ravari]).find(|a| a.name() == s) }
    pub fn cost(self) -> u32 { match self { ArmType::Arm1 => 20, ArmType::Piston => 40, _ => 30 } }
    pub fn grips(self) -> &'static [i32] { match self { ArmType::Arm2 => &[0, 3], ArmType::Arm3 => &[0, 2, 4], ArmType::Arm6 | ArmType::Wheel | ArmType::Ravari => &[0, 1, 2, 3, 4, 5], _ => &[0] } }
    pub fn piston(self) -> bool { self == ArmType::Piston }
    pub fn bit(self) -> u32 { match self { ArmType::Arm1 => 0, ArmType::Piston => 2, ArmType::Wheel => 28, ArmType::Ravari => 29, _ => 1 } }
    pub fn wheel(self) -> bool { matches!(self, ArmType::Wheel | ArmType::Ravari) }
}
pub const TRACK_COST: u32 = 5;

macro_rules! name_serde {
    ($t:ty) => {
        impl Serialize for $t { fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(self.name()) } }
        impl<'de> Deserialize<'de> for $t {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = String::deserialize(d)?;
                <$t>::from_name(&s).ok_or_else(|| serde::de::Error::custom(format!("unknown part {s}")))
            }
        }
    };
}
name_serde!(GlyphType);
name_serde!(ArmType);

// ---------------------------------------------------------------- molecules
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MolAtom { pub el: u8, pub u: i32, pub v: i32 }

/// A bond between atom indices; `triplex` = full triplex bond. JSON: [i, j] or [i, j, "t"].
#[derive(Clone, Debug, PartialEq)]
pub struct Bond { pub i: usize, pub j: usize, pub triplex: bool, pub colors: u8 }
impl Serialize for Bond {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut q = s.serialize_seq(Some(if !self.triplex { 2 } else if self.colors == 7 { 3 } else { 4 }))?;
        q.serialize_element(&self.i)?; q.serialize_element(&self.j)?;
        if self.triplex { q.serialize_element("t")?; }
        if self.triplex && self.colors != 7 { q.serialize_element(&self.colors)?; }
        q.end()
    }
}
impl<'de> Deserialize<'de> for Bond {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v: Vec<serde_json::Value> = Vec::deserialize(d)?;
        let i = v.first().and_then(|x| x.as_u64()).ok_or_else(|| serde::de::Error::custom("bond"))? as usize;
        let j = v.get(1).and_then(|x| x.as_u64()).ok_or_else(|| serde::de::Error::custom("bond"))? as usize;
        let triplex = v.get(2).and_then(|x| x.as_str()) == Some("t");
        Ok(Bond { i, j, triplex, colors: v.get(3).and_then(|x| x.as_u64()).unwrap_or(if triplex { 7 } else { 0 }) as u8 })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Molecule {
    pub atoms: Vec<MolAtom>, pub bonds: Vec<Bond>,
    /// a polymer's bonds that end on an empty hex, where the next monomer goes: (atom, direction, normal, triplex colours)
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub open: Vec<(usize, u8, bool, u8)>,
}

/// A placed atom of a molecule: position, element, normal bond mask, triplex mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell { pub u: i32, pub v: i32, pub el: u8, pub b: u8, pub t: u32 }

pub fn mol_masks(m: &Molecule) -> (Vec<u8>, Vec<u32>) {
    let mut masks = vec![0u8; m.atoms.len()];
    let mut tri = vec![0u32; m.atoms.len()];
    for b in &m.bonds {
        let (a, c) = (&m.atoms[b.i], &m.atoms[b.j]);
        let Some(d) = dir_of(c.u - a.u, c.v - a.v) else { continue };
        let e = (d + 3) % 6;
        if b.triplex { tri[b.i] |= (b.colors as u32) << (3 * d); tri[b.j] |= (b.colors as u32) << (3 * e); }
        else { masks[b.i] |= 1 << d; masks[b.j] |= 1 << e; }
    }
    for &(i, d, normal, colors) in &m.open {
        if normal { masks[i] |= 1 << d; }
        tri[i] |= (colors as u32) << (3 * d as u32);
    }
    (masks, tri)
}
pub fn place_molecule(m: &Molecule, u0: i32, v0: i32, rot: i32) -> Vec<Cell> {
    let (masks, tri) = mol_masks(m);
    m.atoms.iter().enumerate().map(|(i, a)| {
        let (ru, rv) = rot_hex(a.u, a.v, rot);
        Cell { u: u0 + ru, v: v0 + rv, el: a.el, b: rot_mask(masks[i], rot), t: rot_tri(tri[i], rot) }
    }).collect()
}
pub fn normalize_mol(m: &Molecule) -> Molecule {
    let (ou, ov) = (m.atoms[0].u, m.atoms[0].v);
    Molecule { atoms: m.atoms.iter().map(|a| MolAtom { el: a.el, u: a.u - ou, v: a.v - ov }).collect(), bonds: m.bonds.clone(), open: m.open.clone() }
}
fn mol_signature(cells: &[Cell]) -> Vec<(i32, i32, u8, u8, u32)> {
    let (mut mu, mut mv) = (i32::MAX, i32::MAX);
    for c in cells { if c.u < mu || (c.u == mu && c.v < mv) { mu = c.u; mv = c.v; } }
    let mut s: Vec<_> = cells.iter().map(|c| (c.u - mu, c.v - mv, c.el, c.b, c.t)).collect();
    s.sort();
    s
}
pub fn mol_isomorphic(a: &Molecule, b: &Molecule) -> bool {
    if a.atoms.len() != b.atoms.len() || a.bonds.len() != b.bonds.len() { return false; }
    let sa = mol_signature(&place_molecule(a, 0, 0, 0));
    (0..6).any(|r| mol_signature(&place_molecule(b, 0, 0, r)) == sa)
}
/// Can molecule a be laid onto b (same elements, every bond of a also present in b)?
pub fn mol_embeds(a: &Molecule, b: &Molecule) -> bool {
    let pb = place_molecule(b, 0, 0, 0);
    for r in 0..6 {
        let pa = place_molecule(a, 0, 0, r);
        for anchor in &pb {
            let (ou, ov) = (anchor.u - pa[0].u, anchor.v - pa[0].v);
            if pa.iter().all(|c| pb.iter().any(|t| t.u == c.u + ou && t.v == c.v + ov && t.el == c.el && (c.b & t.b) == c.b && (c.t & t.t) == c.t)) { return true; }
        }
    }
    false
}
pub fn mol_formula(m: &Molecule) -> String {
    let mut c = [0usize; 17];
    for a in &m.atoms { c[a.el as usize] += 1; }
    (1..17).filter(|&e| c[e] > 0).map(|e| if c[e] > 1 { format!("{}{}", el_sym(e as u8), c[e]) } else { el_sym(e as u8).to_string() }).collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------- puzzles
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Puzzle {
    #[serde(default)] pub id: String,
    #[serde(default)] pub name: String,
    #[serde(default)] pub file_id: Option<String>,
    pub reagents: Vec<Molecule>,
    pub products: Vec<Molecule>,
    #[serde(default = "one")] pub output_scale: u32,
    #[serde(default)] pub parts_available: Option<f64>,
    #[serde(default)] pub production: bool,
    #[serde(default)] pub unsupported_feature: Option<String>,
    #[serde(default)] pub category: Option<String>,
    #[serde(default)] pub title: Option<String>,
    #[serde(default)] pub difficulty: Option<f64>,
}
fn one() -> u32 { 1 }

// ---------------------------------------------------------------- recipe / analysis
#[derive(Clone, Debug, Default, Serialize)]
pub struct Recipe {
    pub rej: i32, pub div: i32, pub prol: i32, pub calc: i32, pub proj: i32, pub purif: i32, pub dup: i32, pub anim: i32, pub disp: i32, pub unif: i32, pub waste: i32,
    pub score: f64, pub reagents: Vec<i32>, pub products: i32, pub product_counts: Vec<i32>,
}
impl Recipe {
    pub fn count(&self, g: GlyphType) -> i32 {
        match g { GlyphType::Reject => self.rej, GlyphType::Divide => self.div, GlyphType::Prolif => self.prol, GlyphType::Calc => self.calc, GlyphType::Proj => self.proj, GlyphType::Purif => self.purif, GlyphType::Dup => self.dup, GlyphType::Anim => self.anim, GlyphType::Disp => self.disp, GlyphType::Unif => self.unif, _ => 0 }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Analysis {
    pub supported: bool,
    pub reason: String,
    /// indexed by GlyphType::idx()
    pub needs: [bool; N_GLYPHS],
    pub allowed_glyph: [bool; N_GLYPHS],
    pub allowed_arm: [bool; 5],
    pub allowed_track: bool,
    pub wheel: bool,
    pub ravari: bool,
    pub recipe: Option<Recipe>,
    pub reagents_used: Vec<usize>,
    pub arm_types: Vec<ArmType>,
}
impl Analysis {
    pub fn need(&self, g: GlyphType) -> bool { self.needs[g.idx()] }
    pub fn allowed(&self, g: GlyphType) -> bool { self.allowed_glyph[g.idx()] }
}

pub fn element_counts(mols: &[Molecule], mult: Option<&[i32]>) -> [i32; 17] {
    let mut c = [0i32; 17];
    for (i, m) in mols.iter().enumerate() { let k = mult.map_or(1, |x| x[i]); for a in &m.atoms { c[a.el as usize] += k; } }
    c
}

struct MetalPlan { cost: i32, proj: i32, purif: i32, waste: i32, rej: i32, div: i32, prol: i32 }
/// Metals per level (lead 0 .. gold 5): projection raises one atom (+1 quicksilver), purification merges two.
fn metal_plan(avail: &[i32; 6], need: &[i32; 6], qs_budget: i32, allow_proj: bool, allow_purif: bool) -> Option<MetalPlan> {
    use std::collections::HashMap;
    fn rec(l: usize, carry: i32, qs: i32, a: &[i32; 6], n: &[i32; 6], ap: bool, au: bool, memo: &mut HashMap<(usize, i32, i32), Option<(i32, i32, i32, i32)>>) -> Option<(i32, i32, i32, i32)> {
        if let Some(r) = memo.get(&(l, carry, qs)) { return *r; }
        let mut res: Option<(i32, i32, i32, i32)> = None;
        let have = a[l] + carry;
        if have >= n[l] {
            let s = have - n[l];
            if l == 5 { res = Some((3 * s, 0, 0, s)); } else {
                let pmax = if ap { s.min(qs) } else { 0 };
                for p in 0..=pmax {
                    let qmax = if au { (s - p) / 2 } else { 0 };
                    for q in 0..=qmax {
                        let w = s - p - 2 * q;
                        if let Some(r) = rec(l + 1, p + q, qs - p, a, n, ap, au, memo) {
                            let c = r.0 + p + q + 3 * w;
                            if res.map_or(true, |x| c < x.0) { res = Some((c, r.1 + p, r.2 + q, r.3 + w)); }
                        }
                    }
                }
            }
        }
        memo.insert((l, carry, qs), res);
        res
    }
    let mut memo = HashMap::new();
    rec(0, 0, qs_budget.max(0), avail, need, allow_proj, allow_purif, &mut memo).map(|(cost, proj, purif, waste)| MetalPlan { cost, proj, purif, waste, rej: 0, div: 0, prol: 0 })
}

/// The two metals division makes from level `l` (omsim: walk down from one below and up from lead until they meet).
pub fn division_levels(l: usize) -> (usize, usize) {
    let (mut a, mut b) = (l - 1, 0);
    while a > b { a -= 1; b += 1; }
    (a, b)
}
/// Breadth-first over metal counts for glyphs that also lower metals or copy them: the fewest reactions, tried in a
/// fixed order so the JS engine agrees. Waste counts spare metals and quicksilver.
/// `deep`: a finite run's larger search (depth 40, 300,000 states) instead of 14 and 2,000.
fn metal_search(avail: &[i32; 6], need: &[i32; 6], qs: i32, need_qs: i32, al: [bool; 5], disposal: bool, ravari: bool, deep: bool) -> Option<MetalPlan> {
    let (depth, states) = if deep { (40, 300_000) } else { (14, 2000) };
    type S = ([i32; 6], i32, [i32; 5]);
    let start: S = (*avail, qs, [0; 5]);
    let mut seen = std::collections::HashSet::new();
    seen.insert((start.0, start.1));
    let mut layer = vec![start];
    for _ in 0..=depth {
        let mut next: Vec<S> = vec![];
        for s in &layer {
            if (0..6).all(|l| s.0[l] >= need[l]) && s.1 >= need_qs {
                let w: i32 = (0..6).map(|l| s.0[l] - need[l]).sum();
                let total = w + s.1 - need_qs;
                if total == 0 || disposal {
                    let [p, u, r, d, f] = s.2;
                    return Some(MetalPlan { cost: 0, proj: p, purif: u, rej: r, div: d, prol: f, waste: total - (qs - need_qs - p) });
                }
            }
            let mut push = |c: [i32; 6], q: i32, k: usize| {
                if seen.len() < states && seen.insert((c, q)) { let mut n = s.2; n[k] += 1; next.push((c, q, n)); }
            };
            for l in 0..6 {
                let mut c = s.0;
                if al[0] && l < 5 && c[l] > 0 && s.1 > 0 { c[l] -= 1; c[l + 1] += 1; push(c, s.1 - 1, 0); c = s.0; }
                if al[1] && l < 5 && c[l] > 1 { c[l] -= 2; c[l + 1] += 1; push(c, s.1, 1); c = s.0; }
                if al[2] && l > 0 && c[l] > 0 { c[l] -= 1; c[l - 1] += 1; push(c, s.1 + 1, 2); c = s.0; }
                if al[3] && l > 0 && c[l] > 0 { let (a, b) = division_levels(l); c[l] -= 1; c[a] += 1; c[b] += 1; push(c, s.1, 3); c = s.0; }
                if al[4] && (c[l] > 0 || ravari) && s.1 > 0 { c[l] += 1; push(c, s.1 - 1, 4); }
            }
        }
        layer = next;
        if layer.is_empty() { break; }
    }
    None
}

/// Can `avail` be turned into exactly `need` with the allowed glyphs (waste only with disposal)?
/// `pile`: waste may stay on the board (a finite run of 6 products needs no loop), so no disposal is needed for it.
fn balance(avail: &[i32; 17], need: &[i32; 17], allowed: &[bool; N_GLYPHS], ravari: bool, searches: &mut i32, pile: bool) -> Option<Recipe> {
    use GlyphType as G;
    let al = |g: G| allowed[g.idx()];
    let dispose = al(G::Disposal) || pile;
    // conversions per loop: 6 at most for loops; a finite run may need more (13 vitae from salt in one product)
    let cap = if pile { 48 } else { 6 };
    let (q, vi, mo) = (QUINT as usize, VITAE as usize, MORS as usize);
    let mut best: Option<Recipe> = None;
    let max_d = if al(G::Disp) { cap.min(avail[q]) } else { 0 };
    let card_avail = avail[2].min(avail[3]).min(avail[4]).min(avail[5]);
    let max_u = if al(G::Unif) { cap.min(need[q] + 1).min(card_avail + if al(G::Dup) { cap } else { 0 } + if max_d > 0 { cap } else { 0 }) } else { 0 };
    let max_a = if al(G::Anim) { cap.min(need[vi].max(need[mo])) } else { 0 };
    for d in 0..=max_d { for u in 0..=max_u { for an in 0..=max_a {
        let mut a = *avail;
        a[q] += u - d;
        for e in 2..=5 { a[e] += d - u; }
        a[1] -= 2 * an; a[vi] += an; a[mo] += an;
        if a[q] < need[q] || a[vi] < need[vi] || a[mo] < need[mo] { continue; }
        let mut waste = (a[q] - need[q]) + (a[vi] - need[vi]) + (a[mo] - need[mo]);
        let (mut dup, mut calc, mut salt) = (0, 0, a[1]);
        let mut bad = false;
        for e in 2..=5 {
            let diff = a[e] - need[e];
            if diff < 0 { if !al(G::Dup) { bad = true; break; } dup += -diff; salt += diff; }
            else if diff > 0 { if al(G::Calc) { calc += diff; salt += diff; } else { waste += diff; } }
        }
        if bad || salt < need[1] { continue; }
        waste += salt - need[1];
        let qs_budget = a[6] - need[6];
        let extra = al(G::Reject) || al(G::Divide) || al(G::Prolif);
        if qs_budget < 0 && !al(G::Reject) { continue; }
        let mut av = [0; 6]; let mut nd = [0; 6];
        for l in 0..6 { av[l] = a[12 - l]; nd[l] = need[12 - l]; }
        let plain = if qs_budget < 0 { None } else { metal_plan(&av, &nd, qs_budget, al(G::Proj), al(G::Purif)) };
        let plain = plain.filter(|m| !extra || dispose || m.waste + qs_budget - m.proj == 0);
        let Some(mp) = plain.or_else(|| if extra && *searches > 0 { *searches -= 1; metal_search(&av, &nd, a[6], need[6], [al(G::Proj), al(G::Purif), al(G::Reject), al(G::Divide), al(G::Prolif)], dispose, ravari, pile) } else { None }) else { continue };
        waste += mp.waste + (qs_budget - mp.proj);
        if waste > 0 && !dispose { continue; }
        // every extra glyph type costs a part and layout room, weighted by the glyph's size
        let used = [(calc, 1), (mp.proj, 2), (mp.purif, 3), (dup, 2), (an, 4), (d, 5), (u, 5), (mp.rej, 2), (mp.div, 3), (mp.prol, 3)];
        let kinds: i32 = used.iter().filter(|x| x.0 > 0).map(|x| 1 + x.1).sum();
        let score = (calc + mp.proj + mp.purif + dup + an + d + u + mp.rej + mp.div + mp.prol + 3 * waste + kinds) as f64;
        let _ = mp.cost;
        if best.as_ref().map_or(true, |b| score < b.score) {
            best = Some(Recipe { calc, proj: mp.proj, purif: mp.purif, dup, anim: an, disp: d, unif: u, waste, score, rej: mp.rej, div: mp.div, prol: mp.prol, ..Default::default() });
        }
    }}}
    best
}

pub fn analyze_puzzle(p: &Puzzle) -> Analysis { analyze_puzzle_with(p, false) }

/// `finite`: for `foundry`. Waste may pile on the board (only 6 products are needed, no loop has to close), and a
/// product bond whose glyph the puzzle forbids is not fatal (it may come from a reagent kept whole). Off for every
/// other caller, so their analysis does not change.
pub fn analyze_puzzle_with(p: &Puzzle, finite: bool) -> Analysis {
    use GlyphType as G;
    let mut res = Analysis { supported: true, ..Default::default() };
    let bits = p.parts_available;
    let allow = |bit: u32| bits.map_or(true, |b| ((b as u64) >> bit) & 1 == 1);
    for g in ALL_GLYPHS { res.allowed_glyph[g.idx()] = allow(g.bit()); }
    for (i, a) in ALL_ARMS.iter().enumerate() { res.allowed_arm[i] = allow(a.bit()); }
    res.allowed_track = allow(3);
    res.wheel = allow(ArmType::Wheel.bit());
    res.ravari = allow(ArmType::Ravari.bit());
    if p.production { res.supported = false; res.reason = "production puzzles are not simulated".into(); return res; }
    if let Some(f) = &p.unsupported_feature { res.supported = false; res.reason = f.clone(); return res; }
    let (nr, np) = (p.reagents.len(), p.products.len());
    // identical reagents are interchangeable: search counts per group, represented by its first reagent
    struct Group { rep: usize, size: i32, counts: [i32; 17] }
    let mut groups: Vec<Group> = Vec::new();
    for (i, r) in p.reagents.iter().enumerate() {
        if groups.iter().any(|g| mol_isomorphic(&p.reagents[g.rep], r)) { continue; }
        groups.push(Group { rep: i, size: r.atoms.len() as i32, counts: element_counts(std::slice::from_ref(r), None) });
    }
    let mut pm_list: Vec<Vec<i32>> = (1..=3).map(|k| vec![k; np]).collect();
    if np > 1 && np <= 3 {
        let mut extra = Vec::new();
        fn rec_p(i: usize, np: usize, cur: &mut Vec<i32>, out: &mut Vec<Vec<i32>>) {
            if i == np { let mut s = cur.clone(); s.sort(); s.dedup(); if s.len() > 1 { out.push(cur.clone()); } return; }
            for c in 1..=4 { cur.push(c); rec_p(i + 1, np, cur, out); cur.pop(); }
        }
        rec_p(0, np, &mut Vec::new(), &mut extra);
        extra.sort_by_key(|x| x.iter().sum::<i32>());
        pm_list.extend(extra);
    }
    let mut best: Option<Recipe> = None;
    let mut mult = vec![0i32; groups.len()];
    for pmv in &pm_list {
        if best.is_some() { break; }
        let mut need = [0i32; 17];
        for (j, prod) in p.products.iter().enumerate() { for at in &prod.atoms { need[at.el as usize] += pmv[j]; } }
        let need_atoms: i32 = need.iter().sum();
        // a fixed amount of work, not time: the JS engine must reach the same answer, and every product count gets a turn
        let mut searches = if finite { 4000 } else { 200 };
        let cap = 80.max(need_atoms * 2 + 6);
        let mut t = 1;
        let t1 = Instant::now();
        while t <= cap && best.is_none() && t1.elapsed().as_millis() < if finite { 6000 } else { 1500 } {
            fn rec(gi: usize, left: i32, t: i32, groups: &[Group], mult: &mut Vec<i32>, need: &[i32; 17], allowed: &[bool; N_GLYPHS], ravari: bool, searches: &mut i32, nr: usize, pmv: &[i32], best: &mut Option<Recipe>, pile: bool) {
                if gi == groups.len() {
                    if left != 0 { return; }
                    let mut avail = [0i32; 17];
                    for (j, g) in groups.iter().enumerate() { if mult[j] > 0 { for e in 0..17 { avail[e] += g.counts[e] * mult[j]; } } }
                    if let Some(mut bal) = balance(&avail, need, allowed, ravari, searches, pile) {
                        let score = t as f64 + bal.score;
                        if best.as_ref().map_or(true, |b| score < b.score) {
                            let mut reagents = vec![0; nr];
                            for (j, g) in groups.iter().enumerate() { reagents[g.rep] = mult[j]; }
                            bal.score = score; bal.reagents = reagents; bal.products = pmv[0]; bal.product_counts = pmv.to_vec();
                            *best = Some(bal);
                        }
                    }
                    return;
                }
                let g = &groups[gi];
                let mut m = 0;
                while m * g.size <= left { mult[gi] = m; rec(gi + 1, left - m * g.size, t, groups, mult, need, allowed, ravari, searches, nr, pmv, best, pile); m += 1; }
                mult[gi] = 0;
            }
            rec(0, t, t, &groups, &mut mult, &need, &res.allowed_glyph, res.ravari, &mut searches, nr, pmv, &mut best, finite);
            t += 1;
        }
    }
    let Some(best) = best else {
        res.supported = false; res.reason = "no way to balance the elements with the glyphs this puzzle allows".into(); return res;
    };
    let mut needs = [false; N_GLYPHS];
    for g in [G::Calc, G::Proj, G::Purif, G::Dup, G::Anim, G::Disp, G::Unif, G::Reject, G::Divide, G::Prolif] { needs[g.idx()] = best.count(g) > 0; }
    needs[G::Disposal.idx()] = best.waste > 0 && !(finite && !res.allowed(G::Disposal));
    for prod in &p.products {
        if p.reagents.iter().any(|r| mol_isomorphic(r, prod)) { continue; }
        if prod.bonds.iter().any(|b| !b.triplex) { needs[G::Bonder.idx()] = true; }
        if prod.bonds.iter().any(|b| b.triplex) { needs[G::Triplex.idx()] = true; }
    }
    for (i, r) in p.reagents.iter().enumerate() {
        if best.reagents[i] > 0 && !r.bonds.is_empty() && !p.products.iter().any(|q| mol_embeds(r, q)) { needs[G::Unbonder.idx()] = true; }
    }
    if needs[G::Bonder.idx()] && !res.allowed(G::Bonder) && res.allowed(G::Multi) { needs[G::Bonder.idx()] = false; needs[G::Multi.idx()] = true; }
    for g in ALL_GLYPHS {
        let from_reagents = finite && matches!(g, G::Bonder | G::Triplex);
        if needs[g.idx()] && !res.allowed(g) && !from_reagents { res.supported = false; res.reason = format!("needs {} which the puzzle forbids", g.label()); }
    }
    res.needs = needs;
    res.reagents_used = best.reagents.iter().enumerate().filter(|(_, &m)| m > 0).map(|(i, _)| i).collect();
    res.arm_types = ALL_ARMS.iter().enumerate().filter(|(i, _)| res.allowed_arm[*i]).map(|(_, a)| *a).collect();
    if res.arm_types.is_empty() { res.supported = false; res.reason = "no arms allowed".into(); }
    res.recipe = Some(best);
    res
}
