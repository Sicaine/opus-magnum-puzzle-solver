//! Layouts as moves: an episode can start by placing the machine's parts, under the same search and reward as
//! the program that follows. At each step the environment offers up to 11 placements for the next part; each shows
//! on the board as tokens labelled with its action, and the network picks one with its usual policy outputs.
//! Offers depend only on the task's seed and the parts placed so far, so an episode replays from its actions.

use super::env::*;
use crate::chem::*;
use crate::geom::*;
use crate::sim::*;
use crate::solvers::layout::*;
use rustc_hash::FxHashSet;

/// Offers per step: the actions other than END.
pub const MAX_OFFERS: usize = N_ACT - 1;
const MAX_ARMS: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub enum Item { Arm, MoreArms, Input(usize), Glyph(GlyphType), Output(usize) }

#[derive(Clone, Debug)]
pub enum Offer {
    Arm(ArmPart),
    Enough,
    Input(IoPart),
    Glyph(GlyphPart),
    Output(IoPart),
}

/// The design phase of an episode.
#[derive(Clone, Debug)]
pub struct Design {
    pub sol: Solution,
    pub todo: Vec<Item>,
    pub offers: Vec<Offer>,
    pub seed: u32,
    pub an: std::sync::Arc<Analysis>,
}

fn hexes(cells: &[(i32, i32)], u: i32, v: i32, rot: i32) -> Vec<(i32, i32)> { cells_at(cells, u, v, rot) }

impl Design {
    pub fn new(p: &Puzzle, seed: u32) -> Option<Design> {
        let an = crate::solvers::pipeline::analysis(p);
        if !an.supported { return None; }
        let mut rng = Rng::new(seed.max(1));
        let mut todo = vec![Item::Arm, Item::MoreArms];
        todo.extend(an.reagents_used.iter().map(|&i| Item::Input(i)));
        todo.extend(glyph_list(&mut rng, &an, 0.0).into_iter().map(Item::Glyph));
        todo.extend((0..p.products.len()).map(Item::Output));
        Some(Design { sol: Solution::default(), todo, offers: vec![], seed, an: std::sync::Arc::new(an) })
    }
    fn rng(&self) -> Rng {
        let parts = (self.sol.arms.len() + self.sol.inputs.len() + self.sol.glyphs.len() + self.sol.outputs.len()) as u32;
        Rng::new(self.seed.wrapping_mul(2654435761).wrapping_add(parts.wrapping_mul(40503) + 1).max(1))
    }
    fn arm_offer(&self, rng: &mut Rng, at: (i32, i32)) -> ArmPart {
        let kinds = if self.an.arm_types.is_empty() { vec![ArmType::Arm1] } else { self.an.arm_types.clone() };
        let kind = *rng.pick(&kinds);
        let len = if kind.piston() { 1 } else { rng.range(1, 3) };
        let mut arm = ArmPart { kind, u: at.0, v: at.1, rot: rng.int(6) as i32, len, start: 0, tape: String::new(), track: None };
        let n = if self.an.allowed_track && rng.chance(0.5) { rng.range(2, 8) as usize } else { 0 };
        if n > 0 { arm.track = Some(straight_track(rng, &arm, n)); }
        arm
    }
    /// The placements on offer for the next part.
    pub fn offer(&mut self, p: &Puzzle) {
        let mut rng = self.rng();
        self.offers.clear();
        let Some(item) = self.todo.first().cloned() else { return };
        let occ = occupied_by(p, &self.sol, None);
        let reach: Vec<(i32, i32)> = self.sol.arms.iter().flat_map(reach_list).collect();
        let set: FxHashSet<u32> = reach.iter().map(|h| hex_key(h.0, h.1)).collect();
        // cells of the part, how many of them must be reachable, and how to make the offer
        let spot = |rng: &mut Rng, cells: &[(i32, i32)], need: usize, occ: &FxHashSet<u32>| -> Vec<(i32, i32, i32)> {
            let mut out: Vec<(i32, i32, i32)> = vec![];
            for _ in 0..200 {
                if out.len() >= MAX_OFFERS || reach.is_empty() { break; }
                let rot = rng.int(6) as i32;
                let rc = hexes(cells, 0, 0, rot);
                let (c, a) = (rng.int(rc.len().max(1)), *rng.pick(&reach));
                let (u, v) = (a.0 - rc[c].0, a.1 - rc[c].1);
                let abs = hexes(cells, u, v, rot);
                if abs.iter().any(|h| occ.contains(&hex_key(h.0, h.1))) || abs.iter().filter(|h| set.contains(&hex_key(h.0, h.1))).count() < need { continue; }
                if !out.contains(&(u, v, rot)) { out.push((u, v, rot)); }
            }
            out
        };
        match item {
            Item::Arm => { for _ in 0..MAX_OFFERS { let a = self.arm_offer(&mut rng, (0, 0)); self.offers.push(Offer::Arm(a)); } }
            Item::MoreArms => {
                self.offers.push(Offer::Enough);
                if self.sol.arms.len() < MAX_ARMS {
                    let mut tries = 0;
                    while self.offers.len() < MAX_OFFERS && tries < 60 {
                        tries += 1;
                        let a = *rng.pick(&reach);
                        let d = DIRS[rng.int(6)];
                        let at = (a.0 + d.0 * rng.range(0, 3), a.1 + d.1 * rng.range(0, 3));
                        let arm = self.arm_offer(&mut rng, at);
                        let own: Vec<(i32, i32)> = arm.track.as_ref().map_or(vec![at], |t| t.hexes.clone());
                        if own.iter().all(|h| !occ.contains(&hex_key(h.0, h.1))) { self.offers.push(Offer::Arm(arm)); }
                    }
                }
            }
            Item::Input(idx) => {
                let cells: Vec<(i32, i32)> = p.reagents[idx].atoms.iter().map(|a| (a.u, a.v)).collect();
                self.offers = spot(&mut rng, &cells, 1, &occ).into_iter().map(|(u, v, rot)| Offer::Input(IoPart { idx, u, v, rot })).collect();
            }
            Item::Glyph(kind) => {
                let need = if matches!(kind, GlyphType::Calc | GlyphType::Disposal) { 1 } else { 2 };
                self.offers = spot(&mut rng, kind.cells(), need, &occ).into_iter().map(|(u, v, rot)| Offer::Glyph(GlyphPart { kind, u, v, rot })).collect();
            }
            Item::Output(idx) => {
                let cells: Vec<(i32, i32)> = p.products[idx].atoms.iter().filter(|a| a.el != REPEAT).map(|a| (a.u, a.v)).collect();
                self.offers = spot(&mut rng, &cells, 1, &occ).into_iter().map(|(u, v, rot)| Offer::Output(IoPart { idx, u, v, rot })).collect();
            }
        }
    }
    /// Take offer `a`.
    pub fn take(&mut self, a: usize) {
        let Some(o) = self.offers.get(a).cloned() else { return };
        match o {
            Offer::Arm(arm) => {
                let more = self.todo.first() == Some(&Item::MoreArms);
                self.sol.arms.push(arm);
                if !more { self.todo.remove(0); }
            }
            Offer::Enough => { self.todo.remove(0); }
            Offer::Input(x) => { self.sol.inputs.push(x); self.todo.remove(0); }
            Offer::Glyph(x) => { self.sol.glyphs.push(x); self.todo.remove(0); }
            Offer::Output(x) => { self.sol.outputs.push(x); self.todo.remove(0); }
        }
    }
    /// The hexes of an offer, for the network to see: (u, v, element, bonds).
    pub fn cells(&self, p: &Puzzle, o: &Offer) -> Vec<(i32, i32, u8, u8)> {
        let mol = |m: &Molecule, x: &IoPart| place_molecule(m, x.u, x.v, x.rot).into_iter().filter(|c| c.el != REPEAT).map(|c| (c.u, c.v, c.el, c.b)).collect::<Vec<_>>();
        match o {
            Offer::Arm(a) => a.track.as_ref().map_or(vec![(a.u, a.v)], |t| t.hexes.clone()).into_iter().map(|h| (h.0, h.1, 0, 0)).collect(),
            Offer::Enough => vec![],
            Offer::Input(x) => mol(&p.reagents[x.idx], x),
            Offer::Output(x) => mol(&p.products[x.idx], x),
            Offer::Glyph(g) => hexes(g.kind.cells(), g.u, g.v, g.rot).into_iter().map(|h| (h.0, h.1, 0, 0)).collect(),
        }
    }
    pub fn glyph_index(o: &Offer) -> usize { if let Offer::Glyph(g) = o { 1 + g.kind.idx() } else { 0 } }
}
