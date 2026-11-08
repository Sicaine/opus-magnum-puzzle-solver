//! Featurisation: a board state becomes a set of tokens on the hex grid. Each token has
//! `N_SLOTS` small categorical features (embedded and summed by the network) and an axial
//! position; the network only uses *relative* positions (attention bias), so the encoding is
//! translation-invariant. `rot` rotates the whole board (data augmentation: instructions are
//! rotation-invariant, so the targets do not change).

use super::env::*;
use crate::chem::GlyphType;
use crate::geom::*;
use crate::sim::*;

pub const N_SLOTS: usize = 17;

/// Tokens and positions of a task's starting state, cut to its length.
pub fn root_obs(task: &std::sync::Arc<Task>, max_len: u32) -> (Vec<u8>, Vec<i16>) {
    const MAX: usize = 256;
    let (mut toks, mut pos) = (vec![0u8; MAX * N_SLOTS], vec![0i16; MAX * 2]);
    let n = Env::new(task.clone(), max_len).observe(0, &mut toks, &mut pos, MAX);
    toks.truncate(n * N_SLOTS); pos.truncate(n * 2);
    (toks, pos)
}
/// Vocabulary size of every slot (index 0 always means "absent").
pub const SLOT_VOCAB: [usize; N_SLOTS] = [16, 32, 64, 64, 128, 8, 24, 16, 16, 16, 16, 16, 16, 128, 128, 16, 64];
pub const SLOT_NAMES: [&str; N_SLOTS] = ["kind", "element", "bonds", "triplex", "glyph", "arm_kind", "arm_pose", "flags", "io", "hist1", "hist2", "hist3", "pending", "time", "loop", "arm_id", "pointer"];

pub const T_CLS: u8 = 1;
pub const T_ATOM: u8 = 2;
pub const T_GLYPH: u8 = 3;
pub const T_INPUT: u8 = 4;
pub const T_OUTPUT: u8 = 5;
pub const T_ARM: u8 = 6;
pub const T_GRIP: u8 = 7;
pub const T_TRACK: u8 = 8;
/// The teacher's direction: a token on the hex the arm being decided should head for.
pub const T_DIRECTION: u8 = 9;
/// A placement on offer while an episode designs its layout: slot 15 holds the action that takes it.
pub const T_OFFER: u8 = 10;
pub const DIR_INPUT: u8 = 1;
pub const DIR_TRANSMUTE: u8 = 2;
pub const DIR_BOND: u8 = 3;
pub const DIR_OUTPUT: u8 = 4;
pub const DIR_UNBOND: u8 = 5;

/// Teacher on/off for the whole process (a setting of the run): observations carry the direction token.
pub static TEACHER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const F_GRABBING: u8 = 1;
const F_QUERY: u8 = 2;
const F_HELD: u8 = 4;
const F_GRIP_FULL: u8 = 8;

fn tri_dirs(t: u32) -> u8 { (0..6).fold(0u8, |m, d| if (t >> (3 * d)) & 7 != 0 { m | 1 << d } else { m }) }
fn c(x: usize, vocab: usize) -> u8 { x.min(vocab - 1) as u8 }

struct Out<'a> { toks: &'a mut [u8], pos: &'a mut [i16], n: usize, max: usize, rot: i32 }
impl Out<'_> {
    fn push(&mut self, kind: u8, u: i32, v: i32) -> Option<&mut [u8]> {
        if self.n >= self.max { return None; }
        let (ru, rv) = rot_hex(u, v, self.rot);
        self.pos[2 * self.n] = ru as i16; self.pos[2 * self.n + 1] = rv as i16;
        let s = &mut self.toks[self.n * N_SLOTS..(self.n + 1) * N_SLOTS];
        s.fill(0); s[0] = kind;
        self.n += 1;
        Some(s)
    }
}

impl Env {
    /// The teacher reads the puzzle and what arm `q` holds, and names the next place to go: an input
    /// while the arm is empty; with a molecule in hand, the unbonder while it is too big, a transmutation glyph while it has elements the
    /// product lacks, a bonding glyph while bonds are missing, and the output once it is the product.
    pub fn direction(&self, q: usize) -> Option<(u8, i32, i32)> {
        let rt = &self.task.rt;
        let (arm, s) = (rt.arms.get(q)?, self.st.arms.get(q)?);
        let (gu, gv) = State::grip_pos(arm, s, 0);
        let nearest = |cells: &mut dyn Iterator<Item = (i32, i32)>| cells.min_by_key(|&(u, v)| hex_dist(u - gu, v - gv));
        let Some(&slot) = s.held.iter().find(|&&h| h != NO_ATOM) else {
            let (u, v) = nearest(&mut rt.inputs.iter().flatten().map(|c| (c.u, c.v)))?;
            return Some((DIR_INPUT, u, v));
        };
        let out = rt.outputs.iter().enumerate().find(|(i, _)| self.st.out_count[*i] < rt.target).or(rt.outputs.first().map(|o| (0, o)))?.1;
        let comp = self.st.component(slot);
        let mut have: Vec<u8> = comp.iter().map(|&a| self.st.atoms[a as usize].el).collect();
        let mut want: Vec<u8> = out.cells.iter().map(|c| c.el).collect();
        have.sort(); want.sort();
        let bonds = |m: &mut dyn Iterator<Item = u8>| m.map(|b| b.count_ones()).sum::<u32>() / 2;
        let bonded = bonds(&mut comp.iter().map(|&a| self.st.atoms[a as usize].b));
        let wanted = bonds(&mut out.cells.iter().map(|c| c.b));
        if have == want && bonded >= wanted {
            let c = out.cells.first()?;
            return Some((DIR_OUTPUT, c.u, c.v));
        }
        let glyph = |kinds: &[GlyphType]| nearest(&mut rt.glyphs.iter().filter(|g| kinds.contains(&g.kind)).flat_map(|g| g.cells.iter().copied()));
        use GlyphType as G;
        if have.len() > want.len() || bonded > wanted {
            if let Some((u, v)) = glyph(&[G::Unbonder]) { return Some((DIR_UNBOND, u, v)); }
        }
        if have.iter().any(|e| !want.contains(e)) {
            if let Some((u, v)) = glyph(&[G::Calc, G::Proj, G::Purif, G::Anim, G::Disp, G::Dup, G::Unif]) { return Some((DIR_TRANSMUTE, u, v)); }
        }
        let (u, v) = glyph(&[G::Bonder, G::Multi, G::Triplex])?;
        Some((DIR_BOND, u, v))
    }

    /// Writes up to `max_tok` tokens (`toks`: max_tok × N_SLOTS, `pos`: max_tok × 2) and returns how
    /// many were written. Token 0 is the global token; the arm being decided carries `F_QUERY`.
    pub fn observe(&self, rot: i32, toks: &mut [u8], pos: &mut [i16], max_tok: usize) -> usize {
        let rt = &self.task.rt;
        let rot = mod6(rot);
        let mut o = Out { toks, pos, n: 0, max: max_tok, rot };
        let n_arms = rt.arms.len();
        let q = self.k.min(n_arms.saturating_sub(1));
        let made: u32 = self.st.out_count.iter().sum();
        // the global token sits on the arm being decided (positions are only used relatively)
        let (qu, qv) = self.st.arms.get(q).map_or((0, 0), |s| (s.u, s.v));
        if let Some(s) = o.push(T_CLS, qu, qv) {
            s[8] = c(1 + rt.outputs.len(), 16);
            s[9] = c(1 + rt.target as usize, 16);
            s[10] = c(1 + self.open_arms(), 16);
            s[12] = c(1 + n_arms, 16);
            // the clock keeps moving on long programs: exact to 96 cycles, then in steps of 128
            let t = self.t as usize;
            s[13] = c(1 + if t < 96 { t } else { 96 + (t - 96) / 128 }, 128);
            s[14] = c(1 + made as usize, 128);
            s[15] = c(1 + self.k, 16);
            if let Some(m) = &self.macros { s[11] = c(1 + m.level as usize, 16); }
        }
        // a macro episode: its picks first, so that a full board never cuts them off
        let mut labelled: Vec<(u32, usize)> = vec![];
        let mut chosen: Vec<u32> = vec![];
        if let Some(m) = &self.macros {
            use super::macros::Pick;
            if m.level > 0 { if let Some(s) = self.st.alive_atoms().find(|(_, a)| a.id == m.atom).map(|(s, _)| s) { chosen = self.st.component(s).into_iter().map(|x| self.st.atoms[x as usize].id).collect(); } }
            for (i, p) in m.picks.iter().enumerate() {
                let lab = c(1 + i, 64);
                match p {
                    Pick::Atom(x) => labelled.push((*x, i)),
                    Pick::Wheel(w) => { let s = &self.st.arms[*w as usize]; if let Some(t) = o.push(T_OFFER, s.u, s.v) { t[5] = 1 + rt.arms[*w as usize].kind as u8; t[16] = lab; } }
                    Pick::Cell(h) => { if let Some(t) = o.push(T_OFFER, h.0, h.1) { t[16] = lab; } }
                    Pick::Turn(_, pose) => {
                        for &(id, h) in pose {
                            let Some((_, a)) = self.st.alive_atoms().find(|(_, a)| a.id == id) else { continue };
                            if let Some(t) = o.push(T_OFFER, h.0, h.1) { t[1] = c(a.el as usize, 32); t[16] = lab; }
                        }
                    }
                }
            }
            let mut atoms: Vec<&Atom> = self.st.alive_atoms().map(|(_, a)| a).collect();
            atoms.sort_by_key(|a| (labelled.iter().position(|l| l.0 == a.id).unwrap_or(usize::MAX), a.id));
            for a in atoms {
                if let Some(t) = o.push(T_ATOM, a.u, a.v) {
                    t[1] = c(a.el as usize, 32); t[2] = rot_mask(a.b, rot); t[3] = tri_dirs(rot_tri(a.t, rot));
                    t[7] = if a.g > 0 { F_HELD } else { 0 } | if chosen.contains(&a.id) { F_QUERY } else { 0 };
                    if let Some(l) = labelled.iter().find(|l| l.0 == a.id) { t[16] = c(1 + l.1, 64); }
                }
            }
        }
        // arms, their grippers and tracks
        for (i, (arm, s)) in rt.arms.iter().zip(&self.st.arms).enumerate() {
            let query = if i == q { F_QUERY } else { 0 };
            let row = &self.grid[i];
            let hist = |j: usize| if row.len() >= j { 1 + action_index(row[row.len() - j]) } else { 0 };
            let first = row.iter().position(|&x| x != b'O').map_or(0, |p| p + 1);
            let s0 = &self.arm0[i];
            let dtr = (s.track_idx - s0.track_idx).clamp(-3, 3) + 3;
            let lp = 1 + mod6(s.rot - s0.rot) as usize * 7 + dtr as usize + if s.len != s0.len { 42 } else { 0 };
            let pend = if i < self.pending.len() { 1 + action_index(self.pending[i]) } else { 0 };
            if let Some(t) = o.push(T_ARM, s.u, s.v) {
                t[5] = 1 + arm.kind as u8;
                t[6] = (1 + mod6(s.rot + rot) * 3 + (s.len - 1).clamp(0, 2)) as u8;
                t[7] = query | if s.grabbing { F_GRABBING } else { 0 };
                t[9] = c(hist(1), 16); t[10] = c(hist(2), 16); t[11] = c(hist(3), 16);
                t[12] = c(pend, 16);
                t[13] = c(first, 128);
                t[14] = c(lp, 128);
                t[15] = c(1 + i, 16);
            }
            for g in 0..arm.grips.len() {
                let (u, v) = State::grip_pos(arm, s, g);
                if let Some(t) = o.push(T_GRIP, u, v) {
                    t[6] = c(1 + g, 24);
                    t[7] = query | if s.grabbing { F_GRABBING } else { 0 } | if s.held[g] != NO_ATOM { F_GRIP_FULL } else { 0 };
                    t[15] = c(1 + i, 16);
                }
            }
            if let (Some(tr), None) = (&arm.track, &self.macros) {
                for (j, &(u, v)) in tr.hexes.iter().enumerate() {
                    if let Some(t) = o.push(T_TRACK, u, v) { t[6] = c(1 + j, 24); t[7] = query; t[15] = c(1 + i, 16); }
                }
            }
        }
        if let Some(d) = &self.design {
            for (i, x) in d.offers.iter().enumerate() {
                if let Some(t) = o.push(T_OFFER, qu, qv) { t[15] = c(1 + i, 16); t[4] = c(super::design::Design::glyph_index(x), 128); }
                for (u, v, el, b) in d.cells(&self.task.puzzle, x) {
                    if let Some(t) = o.push(T_OFFER, u, v) { t[15] = c(1 + i, 16); t[1] = c(el as usize, 32); t[2] = rot_mask(b, rot); t[4] = c(super::design::Design::glyph_index(x), 128); }
                }
            }
        }
        if TEACHER.load(std::sync::atomic::Ordering::Relaxed) {
            if let Some((kind, u, v)) = self.direction(q) {
                if let Some(t) = o.push(T_DIRECTION, u, v) { t[6] = kind; t[15] = c(1 + q, 16); }
            }
        }
        for g in &rt.glyphs {
            for (j, &(u, v)) in g.cells.iter().enumerate() {
                if let Some(t) = o.push(T_GLYPH, u, v) { t[4] = c(1 + g.kind.idx() * 8 + j.min(7), 128); }
            }
        }
        for (oi, out) in rt.outputs.iter().enumerate() {
            let left = rt.target.saturating_sub(self.st.out_count[oi]);
            for cell in &out.cells {
                if let Some(t) = o.push(T_OUTPUT, cell.u, cell.v) {
                    t[1] = c(cell.el as usize, 32); t[2] = rot_mask(cell.b, rot); t[3] = tri_dirs(rot_tri(cell.t, rot));
                    t[8] = c(1 + out.idx, 16); t[9] = c(1 + left as usize, 16);
                }
            }
        }
        for (ii, cells) in rt.inputs.iter().enumerate() {
            let idx = self.task.layout.inputs.get(ii).map_or(ii, |x| x.idx);
            for cell in cells {
                if let Some(t) = o.push(T_INPUT, cell.u, cell.v) {
                    t[1] = c(cell.el as usize, 32); t[2] = rot_mask(cell.b, rot); t[3] = tri_dirs(rot_tri(cell.t, rot)); t[8] = c(1 + idx, 16);
                }
            }
        }
        if self.macros.is_some() { return o.n; }
        // atoms, nearest to the arm being decided first (they are dropped last when space runs out)
        let mut atoms: Vec<&Atom> = self.st.alive_atoms().map(|(_, a)| a).collect();
        atoms.sort_by_key(|a| (hex_dist(a.u - qu, a.v - qv), a.id));
        for a in atoms {
            if let Some(t) = o.push(T_ATOM, a.u, a.v) {
                t[1] = c(a.el as usize, 32); t[2] = rot_mask(a.b, rot); t[3] = tri_dirs(rot_tri(a.t, rot));
                t[7] = if a.g > 0 { F_HELD } else { 0 };
            }
        }
        o.n
    }
}
