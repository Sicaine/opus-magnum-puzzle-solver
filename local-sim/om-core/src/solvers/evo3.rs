//! Evolution v3: quality-diversity search over working machines. Planner and Width supply valid machines;
//! a MAP-Elites archive keeps the best machine per shape (arms, grippers, period), so a machine that costs
//! one more arm survives long enough to get faster. Sum on real puzzles is mostly cycles, and strong
//! machines are pipelines, so the main variation is an architecture change, not a point mutation:
//! `split` is gene duplication. It copies an arm, gives the copy a run of the original's transfers and
//! turns the copy and the parts only it uses rigidly about the hex where it meets the rest of the machine.
//! The result does the same work on the same schedule, and `tighten` then shortens the shared period.
//! Operators are chosen by a bandit on archive improvements. Every machine is checked by the simulator.

use super::evo::{neighbourhood, Polisher};
use super::layout::*;
use super::planner::{Planner, Version};
use super::width::Width;
use super::*;
use crate::chem::place_molecule;
use crate::geom::*;
use crate::sim::*;
use rustc_hash::{FxHashMap, FxHashSet};

// ---------------------------------------------------------------- machines in period form
/// One period of work: every tape has exactly `period` slots, and arm i starts at cycle `starts[i]`.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Mach { pub(crate) tapes: Vec<Vec<u8>>, pub(crate) starts: Vec<i32>, pub(crate) period: usize }

impl Mach {
    pub(crate) fn of(sol: &Solution) -> Mach {
        let exp: Vec<(Vec<u8>, i32)> = sol.arms.iter().map(expand_tape).collect();
        let period = exp.iter().map(|e| e.0.len()).max().unwrap_or(0);
        let starts = sol.arms.iter().zip(&exp).map(|(a, e)| a.start + e.1).collect();
        let tapes = exp.into_iter().map(|(mut t, _)| {
            // grips that change nothing only held the period open
            let mut held = false;
            for c in &mut t {
                match *c { b'f' if held => *c = b'O', b'r' if !held => *c = b'O', b'f' => held = true, b'r' => held = false, _ => {} }
            }
            t.resize(period, b'O');
            t
        }).collect();
        Mach { tapes, starts, period }
    }
    /// The machine as a solution; `sol` supplies the parts. A do-nothing grip at the last slot keeps the period
    /// when every arm ends on a blank.
    pub(crate) fn apply(&self, sol: &Solution) -> Solution {
        let mut s = sol.clone();
        let mut tapes: Vec<(Vec<u8>, i32)> = self.tapes.iter().zip(&self.starts).map(|(t, &st)| {
            let f = t.iter().position(|&c| c != b'O').unwrap_or(0);
            let mut r = t[f..].to_vec(); r.extend_from_slice(&t[..f]);
            (r, st + f as i32)
        }).collect();
        if !tapes.iter().any(|t| t.0.last().map_or(false, |&c| c != b'O')) {
            if let Some(t) = tapes.iter_mut().find(|t| t.0.iter().any(|&c| c != b'O')) {
                let held = t.0.iter().rev().find(|&&c| c == b'f' || c == b'r') == Some(&b'f');
                *t.0.last_mut().unwrap() = if held { b'f' } else { b'r' };
            }
        }
        for (a, (t, st)) in s.arms.iter_mut().zip(tapes) { a.tape = String::from_utf8(t).unwrap(); a.start = st; }
        s
    }
    /// Add `n` blank slots to every tape at absolute cycle `tau`, so timing between arms stays as it was.
    fn stretch(&mut self, tau: i32, n: usize) {
        if n == 0 { return; }
        let p = self.period as i32;
        for (t, &st) in self.tapes.iter_mut().zip(&self.starts) {
            let i = (tau - st).rem_euclid(p) as usize;
            for _ in 0..n { t.insert(i, b'O'); }
        }
        self.period += n;
    }
    /// Drop one slot from the period: every arm loses a blank at or after cycle `tau`.
    pub(crate) fn cut(&mut self, tau: i32) -> bool {
        if self.period < 2 || self.tapes.iter().any(|t| !t.contains(&b'O')) { return false; }
        let p = self.period as i32;
        for (t, &st) in self.tapes.iter_mut().zip(&self.starts) {
            let i = (tau - st).rem_euclid(p);
            let k = (0..p).map(|d| ((i + d) % p) as usize).find(|&k| t[k] == b'O').unwrap();
            t.remove(k);
        }
        self.period -= 1;
        true
    }
    /// Move one blank elsewhere on its tape: the same work with different timing.
    fn slide(&mut self, rng: &mut Rng) -> bool {
        let a = rng.int(self.tapes.len());
        let t = &mut self.tapes[a];
        let blanks: Vec<usize> = (0..t.len()).filter(|&i| t[i] == b'O').collect();
        if blanks.is_empty() { return false; }
        let i = *rng.pick(&blanks);
        let j = (i as i32 + rng.range(-4, 4)).clamp(0, t.len() as i32 - 1) as usize;
        if i == j { return false; }
        t.remove(i); t.insert(j, b'O');
        true
    }
    fn phase(&mut self, rng: &mut Rng) -> bool {
        let a = rng.int(self.tapes.len());
        let d = if rng.chance(0.7) { -1 } else { 1 };
        if self.starts[a] + d < 0 { return false; }
        self.starts[a] += d;
        true
    }
}

// ---------------------------------------------------------------- what an arm does over one period
#[derive(Clone, Copy, PartialEq, Debug)]
struct Pose { tr: i32, rot: i32, len: i32 }
impl Pose {
    fn of(a: &ArmPart) -> Pose { Pose { tr: a.track.as_ref().and_then(|t| t.hexes.iter().position(|&h| h == (a.u, a.v))).unwrap_or(0) as i32, rot: a.rot, len: a.len } }
    fn step(&mut self, a: &ArmPart, c: u8) {
        let n = a.track.as_ref().map_or(0, |t| t.hexes.len() as i32);
        match c {
            b'a' => self.rot += 1, b'd' => self.rot -= 1,
            b'w' if a.kind.piston() && self.len < 3 => self.len += 1,
            b's' if a.kind.piston() && self.len > 1 => self.len -= 1,
            b'g' if self.tr + 1 < n => self.tr += 1,
            b't' if n > 0 && self.tr > 0 => self.tr -= 1,
            _ => {}
        }
    }
    fn same(&self, o: &Pose) -> bool { self.tr == o.tr && self.len == o.len && mod6(self.rot - o.rot) == 0 }
    fn base(&self, a: &ArmPart) -> (i32, i32) { a.track.as_ref().map_or((a.u, a.v), |t| t.hexes[self.tr as usize]) }
    fn grip(&self, a: &ArmPart) -> (i32, i32) { let (b, d) = (self.base(a), DIRS[mod6(self.rot) as usize]); (b.0 + d.0 * self.len, b.1 + d.1 * self.len) }
    /// The shortest instructions from this pose to `to`.
    fn path(&self, to: &Pose) -> Vec<u8> {
        let mut m = vec![];
        for _ in self.tr..to.tr { m.push(b'g'); }
        for _ in to.tr..self.tr { m.push(b't'); }
        let k = mod6(to.rot - self.rot);
        if k <= 3 { m.resize(m.len() + k as usize, b'a'); } else { m.resize(m.len() + (6 - k) as usize, b'd'); }
        for _ in self.len..to.len { m.push(b'w'); }
        for _ in to.len..self.len { m.push(b's'); }
        m
    }
}
/// A transfer: grabbed at slot `t0` on hex `from`, dropped at slot `t1` on hex `to`.
#[derive(Clone, Copy, Debug)]
struct Hold { t0: usize, t1: usize, from: (i32, i32), to: (i32, i32) }
/// Poses before each slot and the transfers, for a one-gripper arm whose tape returns to its start.
fn trace(a: &ArmPart, t: &[u8]) -> Option<(Vec<Pose>, Vec<Hold>)> {
    if a.kind.grips().len() != 1 { return None; }
    let (mut p, mut poses, mut holds, mut open) = (Pose::of(a), vec![], vec![], None);
    for (i, &c) in t.iter().enumerate() {
        poses.push(p);
        match c {
            b'f' => open = Some((i, p.grip(a))),
            b'r' => { let (t0, from) = open.take()?; holds.push(Hold { t0, t1: i, from, to: p.grip(a) }); }
            _ => p.step(a, c),
        }
    }
    if open.is_some() || !p.same(&poses[0]) { return None; }
    poses.push(p);
    Some((poses, holds))
}
/// Hexes an arm grabs or releases on, whatever its grippers.
fn touches(a: &ArmPart, t: &[u8]) -> Vec<(i32, i32)> {
    let mut p = Pose::of(a);
    let mut out = vec![];
    for &c in t {
        if c == b'f' || c == b'r' { for &g in a.kind.grips() { let (b, d) = (p.base(a), DIRS[mod6(p.rot + g) as usize]); out.push((b.0 + d.0 * p.len, b.1 + d.1 * p.len)); } }
        else { p.step(a, c); }
    }
    out
}
/// Cut track an arm never rides.
fn trim_tracks(sol: &mut Solution) {
    for a in &mut sol.arms {
        if a.track.is_none() { continue; }
        let mut p = Pose::of(a);
        let (mut lo, mut hi) = (p.tr, p.tr);
        for c in a.tape.clone().bytes() { p.step(a, c); lo = lo.min(p.tr); hi = hi.max(p.tr); }
        let t = a.track.as_mut().unwrap();
        t.hexes = t.hexes[lo as usize..=hi as usize].to_vec();
        if t.hexes.len() < 2 { a.track = None; }
    }
}
/// A full tape means the period cannot shrink; only allow a short look for a better phase.
fn budget_spent(budget: usize, left: usize) -> bool { budget - left > 16 }
fn turned(h: (i32, i32), c: (i32, i32), k: i32) -> (i32, i32) { let (u, v) = rot_hex(h.0 - c.0, h.1 - c.1, k); (u + c.0, v + c.1) }

/// Duplicate arm `ai`: the copy takes transfers `i..=j`, turned by `k` sextants about `c` along with `moved`
/// parts. With `pivots` it also corrects the molecule's orientation where it meets the rest of the machine.
#[derive(Clone, Copy, Debug)]
struct Split { ai: usize, i: usize, j: usize, c: (i32, i32), k: i32, pivots: i32 }

fn apply_split(sol: &Solution, m: &Mach, s: &Split, poses: &[Pose], holds: &[Hold], moved: &[PartRef]) -> Option<(Solution, Mach)> {
    let a = &sol.arms[s.ai];
    let (w0, w1) = (holds[s.i].t0, holds[s.j].t1);
    let mut out = sol.clone();
    for &r in moved {
        let (u, v, rot) = part_pose(sol, r);
        let h = turned((u, v), s.c, s.k);
        set_pose(&mut out, r, (h.0, h.1, mod6(rot + s.k)));
    }
    let mut m = m.clone();
    let mut block = m.tapes[s.ai][w0..=w1].to_vec();
    let at = if s.pivots > 0 { 1 } else { block.len() - 1 };
    for _ in 0..s.pivots.abs() { block.insert(at, if s.pivots > 0 { b'q' } else { b'e' }); }
    let p0 = poses[w0];
    block.extend(poses[w1].path(&p0));
    let (bu, bv) = turned(p0.base(a), s.c, s.k);
    let track = a.track.as_ref().map(|t| Track { hexes: t.hexes.iter().map(|&h| turned(h, s.c, s.k)).collect() });
    out.arms.push(ArmPart { kind: a.kind, u: bu, v: bv, rot: mod6(p0.rot + s.k), len: p0.len, start: 0, tape: String::new(), track });
    let tail = s.pivots.unsigned_abs() as usize;
    hand_over(&mut m, s.ai, w0, w1, poses, block, 0, tail)?;
    Some((out, m))
}
/// Empty slots `w0..=w1` of arm `ai`: it only walks across the gap.
fn vacate(m: &mut Mach, ai: usize, w0: usize, w1: usize, poses: &[Pose]) -> Option<()> {
    let walk = poses[w0].path(&poses[w1]);
    if walk.len() > w1 - w0 + 1 { return None; }
    let tape = &mut m.tapes[ai];
    for x in &mut tape[w0..=w1] { *x = b'O'; }
    tape[w0..w0 + walk.len()].copy_from_slice(&walk);
    Some(())
}
/// Vacate the gap and add a tape that starts `lead` slots into it, making the gap `extra` slots longer.
fn hand_over(m: &mut Mach, ai: usize, w0: usize, w1: usize, poses: &[Pose], block: Vec<u8>, lead: i32, extra: usize) -> Option<()> {
    vacate(m, ai, w0, w1, poses)?;
    let start = m.starts[ai] + w0 as i32;
    m.stretch(start + (w1 - w0) as i32, extra);
    if block.len() > m.period { return None; }
    let mut b = block;
    b.resize(m.period, b'O');
    m.tapes.push(b);
    m.starts.push(start + lead);
    Some(())
}
/// An arm with nothing left to do goes, and its track with it.
fn drop_idle(sol: &mut Solution, m: &mut Mach, ai: usize) {
    if !m.tapes[ai].contains(&b'f') { sol.arms.remove(ai); m.tapes.remove(ai); m.starts.remove(ai); }
}

/// Give one transfer to a new arm on any seat around its ends. Unlike a rigid copy this may change the swing, so
/// the part the transfer owns gets a new pose in which the molecule still arrives the same way round.
#[derive(Clone, Copy, Debug)]
struct Reseat { ai: usize, h: usize, base: (i32, i32), len: i32, rot: i32, turn: i32, pivots: i32, lead_to_drop: bool, part: Option<(PartRef, (i32, i32, i32))> }

impl Reseat {
    /// Grab, swing, pivot, drop.
    fn core(&self) -> Vec<u8> {
        let mut c = vec![b'f'];
        c.resize(1 + self.turn.unsigned_abs() as usize, if self.turn > 0 { b'a' } else { b'd' });
        c.resize(c.len() + self.pivots.unsigned_abs() as usize, if self.pivots > 0 { b'q' } else { b'e' });
        c.push(b'r');
        c
    }
}
fn apply_reseat(sol: &Solution, m: &Mach, s: &Reseat, poses: &[Pose], holds: &[Hold]) -> Option<(Solution, Mach)> {
    let a = &sol.arms[s.ai];
    let (w0, w1) = (holds[s.h].t0, holds[s.h].t1);
    let mut out = sol.clone();
    if let Some((r, pose)) = s.part { set_pose(&mut out, r, pose); }
    let mut core = s.core();
    let (gap, n) = (w1 - w0 + 1, core.len());
    let extra = n.saturating_sub(gap);
    let lead = if s.lead_to_drop { gap.saturating_sub(n) as i32 } else { 0 };
    core.resize(n + s.turn.unsigned_abs() as usize, if s.turn > 0 { b'd' } else { b'a' });
    out.arms.push(ArmPart { kind: if a.kind.piston() { ArmType::Arm1 } else { a.kind }, u: s.base.0, v: s.base.1, rot: s.rot, len: s.len, start: 0, tape: String::new(), track: None });
    let mut m = m.clone();
    hand_over(&mut m, s.ai, w0, w1, poses, core, lead, extra)?;
    drop_idle(&mut out, &mut m, s.ai);
    Some((out, m))
}
/// Rotation of direction index for a gripper at `h` seen from `base`, for an arm of length `len`.
fn seat_dir(base: (i32, i32), h: (i32, i32), len: i32) -> Option<i32> {
    DIRS.iter().position(|d| (base.0 + d.0 * len, base.1 + d.1 * len) == h).map(|d| d as i32)
}
fn signed(k: i32) -> i32 { let k = mod6(k); if k > 3 { k - 6 } else { k } }
/// The pose of a part after the hex it is gripped on moves to `at` and it turns by `dr`.
fn reposed(pose: (i32, i32, i32), grip: (i32, i32), at: (i32, i32), dr: i32) -> (i32, i32, i32) {
    let (wu, wv) = rot_hex(pose.0 - grip.0, pose.1 - grip.1, dr);
    (at.0 + wu, at.1 + wv, mod6(pose.2 + dr))
}
fn reseats(p: &Puzzle, sol: &Solution, m: &Mach) -> Vec<Reseat> {
    let owner = owners(p, sol);
    let mut out = vec![];
    let lens: &[i32] = &[1, 2];
    for ai in 0..sol.arms.len() {
        let Some((poses, holds)) = trace(&sol.arms[ai], &m.tapes[ai]) else { continue };
        let others: Vec<(i32, i32)> = (0..sol.arms.len()).filter(|&x| x != ai).flat_map(|x| touches(&sol.arms[x], &m.tapes[x])).collect();
        for (h, x) in holds.iter().enumerate() {
            let outside: Vec<(i32, i32)> = holds.iter().enumerate().filter(|(y, _)| *y != h).flat_map(|(_, y)| [y.from, y.to]).chain(others.iter().copied()).collect();
            let foreign: Vec<PartRef> = outside.iter().filter_map(|y| owner.get(y).copied()).collect();
            let free = |y: (i32, i32)| owner.get(&y).copied().filter(|r| !foreign.contains(r));
            let (fr, tr) = (free(x.from), free(x.to));
            let swing = poses[x.t1].rot - poses[x.t0].rot;
            let twist: i32 = m.tapes[ai][x.t0..x.t1].iter().map(|&c| match c { b'q' => 1, b'e' => -1, _ => 0 }).sum();
            let kind_len = if sol.arms[ai].kind.piston() { 1 } else { sol.arms[ai].len };
            for &len in lens.iter().chain(std::iter::once(&kind_len)) {
                match (fr, tr) {
                    // both ends are in use elsewhere: only another common neighbour reaches both
                    (None, None) => {
                        if x.from == x.to { continue; }
                        for d in DIRS {
                            let base = (x.from.0 - d.0 * len, x.from.1 - d.1 * len);
                            let (Some(r0), Some(r1)) = (seat_dir(base, x.from, len), seat_dir(base, x.to, len)) else { continue };
                            let turn = signed(r1 - r0);
                            for piv in [twist, signed(swing + twist - turn)] {
                                out.push(Reseat { ai, h, base, len, rot: r0, turn, pivots: piv, lead_to_drop: false, part: None });
                            }
                        }
                    }
                    // one end is the hand-over: seat the arm around it and bring the other end along
                    (Some(r), None) | (None, Some(r)) => {
                        let drop_contact = tr.is_none();
                        let (c, far) = if drop_contact { (x.to, x.from) } else { (x.from, x.to) };
                        for d in 0..6i32 {
                            let dv = DIRS[d as usize];
                            let base = (c.0 - dv.0 * len, c.1 - dv.1 * len);
                            for turn in [-2, -1, 1, 2, 3] {
                                let far_dir = mod6(if drop_contact { d - turn } else { d + turn });
                                let fv = DIRS[far_dir as usize];
                                let at = (base.0 + fv.0 * len, base.1 + fv.1 * len);
                                let dr = if drop_contact { swing - turn } else { turn - swing };
                                let pose = reposed(part_pose(sol, r), far, at, dr);
                                let rot = if drop_contact { far_dir } else { d };
                                out.push(Reseat { ai, h, base, len, rot, turn, pivots: twist, lead_to_drop: drop_contact, part: Some((r, pose)) });
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    out
}
fn owners(p: &Puzzle, sol: &Solution) -> FxHashMap<(i32, i32), PartRef> {
    let mut owner = FxHashMap::default();
    for r in all_parts(sol) {
        let (u, v, rot) = part_pose(sol, r);
        for h in cells_at(&part_cells(p, sol, r), u, v, rot) { owner.insert(h, r); }
    }
    owner
}

/// Every way to hand a run of one arm's transfers to a new arm that meets the machine at one hex.
fn splits(p: &Puzzle, sol: &Solution, m: &Mach) -> Vec<(Split, Vec<PartRef>)> {
    let owner = owners(p, sol);
    let mut out = vec![];
    for ai in 0..sol.arms.len() {
        let Some((_, holds)) = trace(&sol.arms[ai], &m.tapes[ai]) else { continue };
        let others: Vec<(i32, i32)> = (0..sol.arms.len()).filter(|&x| x != ai).flat_map(|x| touches(&sol.arms[x], &m.tapes[x])).collect();
        for i in 0..holds.len() { for j in i..holds.len() {
            if i == 0 && j + 1 == holds.len() { continue; }
            let inside: Vec<(i32, i32)> = holds[i..=j].iter().flat_map(|h| [h.from, h.to]).collect();
            let outside: Vec<(i32, i32)> = holds.iter().enumerate().filter(|(x, _)| *x < i || *x > j).flat_map(|(_, h)| [h.from, h.to]).chain(others.iter().copied()).collect();
            let foreign: Vec<PartRef> = outside.iter().filter_map(|h| owner.get(h).copied()).collect();
            let mut moved: Vec<PartRef> = vec![];
            for r in inside.iter().filter_map(|h| owner.get(h).copied()) { if !foreign.contains(&r) && !moved.contains(&r) { moved.push(r); } }
            let mut contacts: Vec<(i32, i32)> = inside.iter().copied().filter(|h| owner.get(h).map_or(true, |r| !moved.contains(r))).collect();
            contacts.sort(); contacts.dedup();
            if contacts.len() != 1 { continue; }
            let c = contacts[0];
            for k in 1..6 {
                let turn = if k <= 3 { k } else { k - 6 };
                out.push((Split { ai, i, j, c, k, pivots: 0 }, moved.clone()));
                // the handed-over molecule keeps its orientation, so it has to turn to fit the rotated copy
                if holds[i].from == c { out.push((Split { ai, i, j, c, k, pivots: turn }, moved.clone())); }
                if holds[j].to == c { out.push((Split { ai, i, j, c, k, pivots: -turn }, moved.clone())); }
            }
        }}
    }
    out
}

/// Start arm `ai` at its first grab and close the loop by the shortest way home: walking out at the start of the
/// tape and back at its end costs twice.
fn rehome(sol: &Solution, m: &Mach, ai: usize) -> Option<(Solution, Mach)> {
    let a = &sol.arms[ai];
    let (poses, holds) = trace(a, &m.tapes[ai])?;
    let (first, last) = (holds.first()?, holds.last()?);
    let home = poses[first.t0];
    let back = poses[last.t1].path(&home);
    let used = last.t1 - first.t0 + 1;
    if used + back.len() > m.period || (first.t0 == 0 && back.len() + used == m.period) { return None; }
    let mut t = m.tapes[ai][first.t0..=last.t1].to_vec();
    t.extend(back);
    t.resize(m.period, b'O');
    let (mut s, mut n) = (sol.clone(), m.clone());
    n.tapes[ai] = t;
    n.starts[ai] += first.t0 as i32;
    let b = &mut s.arms[ai];
    (b.u, b.v) = home.base(a);
    b.rot = mod6(home.rot);
    b.len = home.len;
    Some((s, n))
}

/// Give a one-gripper arm more grippers: the empty walk between a drop and the next grab shrinks to what is left
/// modulo the gripper spacing, because another gripper is already in place. Grabs and drops keep their slots, so
/// other arms stay in step and `tighten` collects the blanks. The arm no longer returns to its start rotation.
/// `late` walks just before the grab instead of just after the drop.
fn regrip(sol: &Solution, m: &Mach, ai: usize, kind: ArmType, late: bool) -> Option<(Solution, Mach)> {
    let a = &sol.arms[ai];
    if a.kind != ArmType::Arm1 { return None; }
    let (poses, holds) = trace(a, &m.tapes[ai])?;
    let first = holds.first()?.t0;
    let home = poses[first];
    let mut b = a.clone();
    (b.u, b.v) = home.base(a);
    b.rot = mod6(home.rot);
    b.len = home.len;
    b.kind = kind;
    let mut tape = m.tapes[ai][first..].to_vec();
    tape.extend_from_slice(&m.tapes[ai][..first]);
    let single = ArmPart { kind: ArmType::Arm1, ..b.clone() };
    let (poses, holds) = trace(&single, &tape)?;
    let step = 6 / kind.grips().len() as i32;
    let mut shorter = false;
    for (i, h) in holds.iter().enumerate() {
        let (next, to) = holds.get(i + 1).map_or((tape.len(), poses[0]), |n| (n.t0, poses[n.t0]));
        let from = poses[h.t1];
        let left = mod6(to.rot - from.rot) % step;
        let turn = if left * 2 > step { left - step } else { left };
        let walk = from.path(&Pose { rot: from.rot + turn, ..to });
        let gap = next - h.t1 - 1;
        if walk.len() > gap { return None; }
        shorter |= walk.len() < tape[h.t1 + 1..next].iter().filter(|&&c| c != b'O').count();
        let at = h.t1 + 1 + if late { gap - walk.len() } else { 0 };
        for x in &mut tape[h.t1 + 1..next] { *x = b'O'; }
        tape[at..at + walk.len()].copy_from_slice(&walk);
    }
    if !shorter { return None; }
    let (mut out, mut n) = (sol.clone(), m.clone());
    out.arms[ai] = b;
    n.tapes[ai] = tape;
    n.starts[ai] += first as i32;
    Some((out, n))
}

/// Turns about a hex that leave a lone output's molecule exactly as it was.
fn output_symmetries(p: &Puzzle, sol: &Solution) -> Vec<((i32, i32), i32)> {
    let [o] = &sol.outputs[..] else { return vec![] };
    let mol = &p.products[o.idx];
    let mut cells = place_molecule(mol, o.u, o.v, o.rot);
    cells.sort_by_key(|c| (c.u, c.v));
    let mut out = vec![];
    for c in cells.iter().map(|c| (c.u, c.v)) {
        for k in 1..6 {
            let (u, v) = turned((o.u, o.v), c, k);
            let mut t = place_molecule(mol, u, v, mod6(o.rot + k));
            t.sort_by_key(|c| (c.u, c.v));
            if t == cells { out.push((c, k)); }
        }
    }
    out
}
/// The whole machine again, turned about `c` by each of `turns`, sharing only the output. A puzzle allows one output of
/// each product, so this works for molecules the turn leaves unchanged. Each copy runs a share of a period later, so
/// the output receives that many times as often for that many times the parts.
fn copies(sol: &Solution, c: (i32, i32), turns: &[i32], period: i32) -> Solution {
    let mut s = sol.clone();
    let n = turns.len() as i32 + 1;
    for (i, &k) in turns.iter().enumerate() {
        for a in &sol.arms {
            let mut x = a.clone();
            (x.u, x.v) = turned((a.u, a.v), c, k);
            x.rot = mod6(a.rot + k);
            x.start += (i as i32 + 1) * period / n;
            if let Some(t) = &mut x.track { for h in &mut t.hexes { *h = turned(*h, c, k); } }
            s.arms.push(x);
        }
        for g in &sol.glyphs { let mut x = g.clone(); (x.u, x.v) = turned((g.u, g.v), c, k); x.rot = mod6(g.rot + k); s.glyphs.push(x); }
        for o in &sol.inputs { let mut x = o.clone(); (x.u, x.v) = turned((o.u, o.v), c, k); x.rot = mod6(o.rot + k); s.inputs.push(x); }
    }
    s
}

/// Hold on instead of dropping and grabbing again where the arm ends up in the same pose: every hand-off costs cycles.
fn keep_hold(sol: &Solution, m: &Mach, ai: usize, i: usize) -> Option<Mach> {
    let (poses, holds) = trace(&sol.arms[ai], &m.tapes[ai])?;
    let (a, b) = (holds.get(i)?, holds.get(i + 1)?);
    if a.to != b.from || !poses[a.t1].same(&poses[b.t0]) { return None; }
    let mut n = m.clone();
    for x in &mut n.tapes[ai][a.t1..=b.t0] { *x = b'O'; }
    Some(n)
}
/// Cycles per output no machine can beat: with two arms on an input, one reagent a cycle.
fn rate_floor(an: &Analysis) -> usize { an.recipe.as_ref().map_or(1, |r| r.reagents.iter().copied().max().unwrap_or(1).max(1) as usize) }

// ---------------------------------------------------------------- the archive
/// Machine shape: number of arms, any track, the period in coarse steps, and which seed it descends from.
/// The lineage makes each seed an island: machines on different layouts do not compete until the end.
type Cell = (usize, bool, usize, u32);
fn cell_of(sol: &Solution, line: u32) -> Cell {
    let period = Mach::of(sol).period;
    (sol.arms.len(), sol.arms.iter().any(|a| a.track.is_some()), (period / 4).min(12), line)
}
struct Elite { sol: Solution, score: Score, line: u32 }
const LINES: u32 = 6;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Op { Split, Tighten, Reroute, Polish, Regrip, Copy, KeepHold, Neutral }
const OPS: [Op; 8] = [Op::Split, Op::Tighten, Op::Reroute, Op::Polish, Op::Regrip, Op::Copy, Op::KeepHold, Op::Neutral];

pub struct Evo3 {
    pub base: Base,
    /// Set by `foundry`: retimes every structural candidate (split, regrip, keep hold, copy, seeds), whose arms still
    /// take turns, so that the overlapped machine competes too. `None` for `evolution@*`, which then behaves as before.
    pub retime: Option<fn(&Puzzle, &Solution) -> Option<(Solution, Score)>>,
    /// Run the embedded Planner and Width (true for `evolution@*`). `foundry` turns it off on the Evolution it feeds,
    /// since another Evolution of its own already runs them.
    pub own_seeds: bool,
    /// See `slice`: more time for the seed engines while they have found nothing (off for `evolution@*`).
    pub seed_boost: bool,
    /// operators in use: v3 has the first four, then v4 five, v5 six, v6 all
    ops: usize,
    copied: FxHashSet<String>,
    foreign: Vec<Solution>,
    planner: Planner,
    width: Width,
    seen: FxHashSet<String>,
    seed_evals: u64,
    seeds: u32,
    archive: FxHashMap<Cell, Elite>,
    /// bandit state per operator: discounted tries and rewards (ME-MAP-Elites)
    plays: [f64; OPS.len()], wins: [f64; OPS.len()],
    polisher: Polisher,
    polished: FxHashSet<String>,
    splits_valid: u64, splits_tried: u64, best_arms: usize,
    regrips_valid: u64,
    copies_tried: u64, copies_valid: u64,
    total_plays: [u64; OPS.len()], total_wins: [u64; OPS.len()],
}

impl Evo3 {
    pub fn new(p: &Puzzle, seed: u32, version: u8) -> Evo3 {
        Evo3 { base: Base::new(p, seed), retime: None, own_seeds: true, seed_boost: false, ops: match version { 3 => 4, 4 => 5, 5 => 6, _ => OPS.len() }, copied: Default::default(), foreign: vec![], planner: Planner::new(p, seed ^ 0x5bd1_e995, Version::V3), width: Width::new(p, seed ^ 0x2545_f491, version >= 5), seen: Default::default(), seed_evals: 0, seeds: 0, archive: Default::default(),
               plays: [1.0; OPS.len()], wins: [1.0; OPS.len()], polisher: Polisher::new(), polished: Default::default(), splits_valid: 0, splits_tried: 0, best_arms: 0, regrips_valid: 0, copies_tried: 0, copies_valid: 0, total_plays: Default::default(), total_wins: Default::default() }
    }
    /// Simulate for at most `limit` cycles.
    fn run(&mut self, sol: &Solution, limit: u32) -> Option<Score> {
        self.base.evals += 1;
        evaluate(&self.base.p, sol, EvalOpts { max_cycles: limit, progress: false, early_stop: limit * 2 / 3 + 8, area: true }).score
    }
    /// Keep a machine if it beats its cell; true when the archive changed.
    fn offer(&mut self, sol: &Solution, sc: Score, line: u32, how: &str) -> bool {
        let mut changed = self.offer_plain(sol, sc, line, how);
        if let Some(f) = self.retime.filter(|_| matches!(how, "split" | "regrip" | "keep hold" | "copy" | "seed" | "seed from another runner")) {
            self.base.evals += 1;
            if let Some((s, r)) = f(&self.base.p, sol) { changed |= self.offer_plain(&s, r, line, &format!("{how}, retimed")); }
        }
        changed
    }
    fn offer_plain(&mut self, sol: &Solution, sc: Score, line: u32, how: &str) -> bool {
        if self.base.record(sol, sc, how) { self.best_arms = sol.arms.len(); }
        let cell = cell_of(sol, line);
        if self.archive.get(&cell).map_or(false, |e| e.score.sum <= sc.sum) { return false; }
        self.archive.insert(cell, Elite { sol: sol.clone(), score: sc, line });
        true
    }
    fn sync(&mut self) {
        let mut seeds: Vec<(Solution, Score)> = self.planner.pool.iter().take(8).cloned().collect();
        seeds.extend(self.width.pool.iter().cloned());
        seeds.extend([&self.planner.base.best, &self.width.base.best].into_iter().flatten().map(|b| (b.sol.clone(), b.score)));
        for (s, sc) in seeds {
            let k = serde_json::to_string(&s).unwrap_or_default();
            if self.seen.insert(k) { let line = self.seeds % LINES; self.seeds += 1; self.offer(&s, sc, line, "seed"); }
        }
        let total = self.planner.base.evals + self.width.base.evals;
        self.base.evals += total - self.seed_evals;
        self.seed_evals = total;
    }
    /// Good machines more often, every shape sometimes.
    fn parent(&mut self) -> Option<(Solution, Score, u32)> {
        let keys: Vec<Cell> = self.archive.keys().copied().collect();
        if keys.is_empty() { return None; }
        let rounds = if self.base.rng.chance(0.2) { 1 } else { 3 };
        let mut best: Option<Cell> = None;
        for _ in 0..rounds {
            let k = keys[self.base.rng.int(keys.len())];
            if best.map_or(true, |b| self.archive[&k].score.sum < self.archive[&b].score.sum) { best = Some(k); }
        }
        let e = &self.archive[&best.unwrap()];
        Some((e.sol.clone(), e.score, e.line))
    }
    /// Shorten the period: remove a blank slot from every arm, moving blanks around when that is stuck.
    fn tighten(&mut self, sol: &Solution, sc: Score, budget: usize) -> (Solution, Score) {
        let (mut cur, mut score, mut m) = (sol.clone(), sc, Mach::of(sol));
        let mut left = budget;
        while left > 0 {
            if m.tapes.iter().any(|t| !t.contains(&b'O')) && budget_spent(budget, left) { break; }
            let mut taus: Vec<i32> = (0..m.period as i32).map(|t| t + m.starts.iter().copied().min().unwrap_or(0)).collect();
            self.base.rng.shuffle(&mut taus);
            let mut moved = false;
            for tau in taus {
                if left == 0 { break; }
                let mut c = m.clone();
                if !c.cut(tau) { break; }
                left -= 1;
                let s = c.apply(&cur);
                if let Some(r) = self.run(&s, score.cycles + 3) {
                    if r.sum <= score.sum { (cur, score, m) = (s, r, c); moved = true; break; }
                }
            }
            if moved { continue; }
            // no slot can go at this timing: drift to an equally good one
            let mut drifted = false;
            for _ in 0..m.tapes.len() * 12 {
                if left == 0 { break; }
                left -= 1;
                let mut c = m.clone();
                let ok = if self.base.rng.chance(0.5) { c.slide(&mut self.base.rng) } else { c.phase(&mut self.base.rng) };
                if !ok { continue; }
                let s = c.apply(&cur);
                if let Some(r) = self.run(&s, score.cycles + 3) {
                    if r.sum <= score.sum { (cur, score, m) = (s, r, c); drifted = true; break; }
                }
            }
            if !drifted { break; }
        }
        (cur, score)
    }
    /// Move every arm's start to its first grab where the simulator accepts it.
    fn settle(&mut self, mut sol: Solution, mut sc: Score) -> (Solution, Score) {
        for ai in 0..sol.arms.len() {
            let m = Mach::of(&sol);
            let Some((s, n)) = rehome(&sol, &m, ai) else { continue };
            let t = n.apply(&s);
            if let Some(r) = self.run(&t, sc.cycles + 3) { if r.sum <= sc.sum { sol = t; sc = r; } }
        }
        (sol, sc)
    }
    /// Cut what the machine does not use, keeping the shorter of the two.
    fn tidy(&mut self, sol: Solution, sc: Score) -> (Solution, Score) {
        let mut t = sol.clone();
        trim_tracks(&mut t);
        if t != sol { if let Some(r) = self.run(&t, sc.cycles + 1) { if r.sum <= sc.sum { return (t, r); } } }
        (sol, sc)
    }
    /// Try ways to hand work to a new arm until two run; each one that runs gets its period tightened.
    fn do_split(&mut self, sol: &Solution, sc: Score, line: u32) -> bool {
        let m = Mach::of(sol);
        if self.ops > 6 && m.period <= rate_floor(&self.base.an) * self.base.p.output_scale.max(1) as usize { return false; }
        let mut list: Vec<(Option<(Split, Vec<PartRef>)>, Option<Reseat>)> = splits(&self.base.p, sol, &m).into_iter().map(|x| (Some(x), None)).collect();
        list.extend(reseats(&self.base.p, sol, &m).into_iter().map(|x| (None, Some(x))));
        self.base.rng.shuffle(&mut list);
        // only the busiest arm sets the period
        let busy = (0..m.tapes.len()).min_by_key(|&i| m.tapes[i].iter().filter(|&&c| c == b'O').count()).unwrap_or(0);
        let on = |x: &(Option<(Split, Vec<PartRef>)>, Option<Reseat>)| match (&x.0, &x.1) { (Some(y), _) => y.0.ai == busy, (_, Some(y)) => y.ai == busy, _ => false };
        if self.base.rng.chance(0.8) { list.sort_by_key(|x| !on(x)); }
        let mut changed = false;
        let mut valid = 0;
        for (rigid, seat) in list.into_iter().take(64) {
            let built = if let Some((s, moved)) = &rigid {
                trace(&sol.arms[s.ai], &m.tapes[s.ai]).and_then(|(poses, holds)| apply_split(sol, &m, s, &poses, &holds, moved))
            } else {
                let s = seat.unwrap();
                trace(&sol.arms[s.ai], &m.tapes[s.ai]).and_then(|(poses, holds)| apply_reseat(sol, &m, &s, &poses, &holds))
            };
            let Some((c, cm)) = built else { continue };
            let cand = cm.apply(&c);
            self.splits_tried += 1;
            if compile(&self.base.p, &cand, CompileOpts::default()).is_err() { continue; }
            let limit = sc.cycles + 2 * cm.period as u32 + 20;
            let Some(r) = self.run(&cand, limit) else { continue };
            self.splits_valid += 1;
            let (cand, r) = self.settle(cand, r);
            let (t, r) = self.tighten(&cand, r, 240);
            let (t, r) = self.tidy(t, r);
            changed |= self.offer(&t, r, line, "split");
            valid += 1;
            if valid >= 2 { break; }
        }
        changed
    }
    /// Swap a one-gripper arm for a multi-gripper one where that drops its empty walks.
    fn do_regrip(&mut self, sol: &Solution, sc: Score, line: u32) -> bool {
        let m = Mach::of(sol);
        let kinds: Vec<ArmType> = [ArmType::Arm2, ArmType::Arm3, ArmType::Arm6].into_iter().filter(|k| self.base.an.arm_types.contains(k)).collect();
        let mut list: Vec<(usize, ArmType, bool)> = (0..sol.arms.len()).flat_map(|ai| kinds.iter().flat_map(move |&k| [(ai, k, false), (ai, k, true)])).collect();
        self.base.rng.shuffle(&mut list);
        let mut changed = false;
        for (ai, kind, late) in list.into_iter().take(12) {
            let Some((c, cm)) = regrip(sol, &m, ai, kind, late) else { continue };
            let cand = cm.apply(&c);
            let Some(r) = self.run(&cand, sc.cycles + 2 * cm.period as u32 + 20) else { continue };
            self.regrips_valid += 1;
            let (t, r) = self.tighten(&cand, r, 240);
            let (t, r) = self.tidy(t, r);
            changed |= self.offer(&t, r, line, "regrip");
        }
        changed
    }
    /// Remove hand-offs that may not be needed.
    fn do_keep_hold(&mut self, sol: &Solution, sc: Score, line: u32) -> bool {
        let m = Mach::of(sol);
        let mut changed = false;
        for ai in 0..sol.arms.len() {
            for i in 0..trace(&sol.arms[ai], &m.tapes[ai]).map_or(0, |t| t.1.len()) {
                let Some(n) = keep_hold(sol, &m, ai, i) else { continue };
                let cand = n.apply(sol);
                let Some(r) = self.run(&cand, sc.cycles + 3) else { continue };
                let (t, r) = self.tighten(&cand, r, 120);
                changed |= self.offer(&t, r, line, "keep hold");
            }
        }
        changed
    }
    /// Take sideways steps: a neighbour with equal Sum replaces its parent, so the search can leave a plateau.
    fn do_neutral(&mut self, sol: &Solution, sc: Score, line: u32) -> bool {
        let mut list = neighbourhood(&self.base.p, &self.base.an, sol);
        self.base.rng.shuffle(&mut list);
        for cand in list.into_iter().take(32) {
            if cand == *sol { continue; }
            let Some(r) = self.run(&cand, sc.cycles + 3) else { continue };
            if r.sum < sc.sum { return self.offer(&cand, r, line, "neutral walk"); }
            if r.sum == sc.sum {
                let cell = cell_of(&cand, line);
                if self.archive.get(&cell).map_or(false, |e| e.score.sum == r.sum) { self.archive.insert(cell, Elite { sol: cand, score: r, line }); return false; }
            }
        }
        false
    }
    /// Run turned copies of a machine into its output.
    fn do_copy(&mut self, sol: &Solution, sc: Score, line: u32) -> bool {
        if !self.copied.insert(serde_json::to_string(sol).unwrap_or_default()) { return false; }
        let period = Mach::of(sol).period as i32;
        let sym = output_symmetries(&self.base.p, sol);
        let mut list: Vec<((i32, i32), Vec<i32>)> = vec![];
        for &(c, k) in &sym {
            list.push((c, vec![k]));
            if sym.contains(&(c, mod6(2 * k))) && mod6(3 * k) == 0 && mod6(2 * k) != 0 { list.push((c, vec![k, mod6(2 * k)])); }
        }
        let mut changed = false;
        for (c, turns) in list {
            let cand = copies(sol, c, &turns, period);
            if compile(&self.base.p, &cand, CompileOpts::default()).is_err() { continue; }
            self.copies_tried += 1;
            let Some(r) = self.run(&cand, sc.cycles + 20) else { continue };
            self.copies_valid += 1;
            let (t, r) = self.tighten(&cand, r, 60);
            changed |= self.offer(&t, r, line, "copy");
        }
        changed
    }
    /// Replace a stretch of one tape by the shortest way between its ends, keeping grips and pivots.
    fn do_reroute(&mut self, sol: &Solution, sc: Score, line: u32) -> bool {
        let m = Mach::of(sol);
        let ai = self.base.rng.int(sol.arms.len());
        let Some((poses, holds)) = trace(&sol.arms[ai], &m.tapes[ai]) else { return false };
        let t = &m.tapes[ai];
        let mut stops: Vec<usize> = vec![0, t.len()];
        for h in &holds { stops.push(h.t0); stops.push(h.t0 + 1); stops.push(h.t1); stops.push(h.t1 + 1); }
        stops.sort(); stops.dedup();
        let (homed, hsc) = self.settle(sol.clone(), sc);
        let mut changed = hsc.sum < sc.sum && self.offer(&homed, hsc, line, "reroute");
        for w in stops.windows(2) {
            let (i, j) = (w[0], w[1]);
            if j - i < 2 { continue; }
            let twist: i32 = t[i..j].iter().map(|&c| match c { b'q' => 1, b'e' => -1, _ => 0 }).sum();
            let mut seg = poses[i].path(&poses[j]);
            seg.resize(seg.len() + twist.unsigned_abs() as usize, if twist > 0 { b'q' } else { b'e' });
            if seg.len() >= t[i..j].iter().filter(|&&c| c != b'O').count() { continue; }
            seg.resize(j - i, b'O');
            let mut c = m.clone();
            c.tapes[ai][i..j].copy_from_slice(&seg);
            let s = c.apply(sol);
            if let Some(r) = self.run(&s, sc.cycles + 3) {
                let (s, r) = self.tighten(&s, r, 60);
                changed |= self.offer(&s, r, line, "reroute");
            }
        }
        changed
    }
    fn do_polish(&mut self, line: u32) -> bool {
        if self.polisher.done {
            let Some(b) = self.base.best.clone() else { return false };
            if !self.polished.insert(serde_json::to_string(&b.sol).unwrap_or_default()) { return false; }
            self.polisher.reset(&self.base.p, &self.base.an, &b.sol, b.score);
        }
        let got = self.polisher.run(&self.base.p, &self.base.an, deadline(6.0));
        self.base.evals += self.polisher.evals; self.polisher.evals = 0;
        got.map_or(false, |(s, sc)| self.offer(&s, sc, line, "descent"))
    }
    fn step(&mut self) {
        let Some((sol, sc, line)) = self.parent() else { return };
        // UCB1 on discounted counts: operators stop paying as the machines improve
        let n: f64 = self.plays.iter().sum();
        let score = |k: usize| self.wins[k] / self.plays[k] + (2.0 * n.ln() / self.plays[k]).sqrt() * 0.5;
        let k = (0..self.ops).max_by(|&a, &b| score(a).total_cmp(&score(b))).unwrap();
        let hit = match OPS[k] {
            Op::Split => self.do_split(&sol, sc, line),
            Op::Tighten => { let (s, r) = self.tighten(&sol, sc, 120); let (s, r) = self.tidy(s, r); self.offer(&s, r, line, "tighten") }
            Op::Reroute => self.do_reroute(&sol, sc, line),
            Op::Polish => self.do_polish(line),
            Op::Regrip => self.do_regrip(&sol, sc, line),
            Op::Copy => self.do_copy(&sol, sc, line),
            Op::KeepHold => self.do_keep_hold(&sol, sc, line),
            Op::Neutral => self.do_neutral(&sol, sc, line),
        };
        for x in 0..OPS.len() { self.plays[x] *= 0.995; self.wins[x] *= 0.995; }
        self.plays[k] += 1.0;
        if hit { self.wins[k] += 1.0; }
        self.total_plays[k] += 1;
        self.total_wins[k] += hit as u64;
    }
    fn slice(&mut self, ms: f64) {
        let end = deadline(ms);
        for s in std::mem::take(&mut self.foreign) {
            self.base.evals += 1;
            let Some(sc) = evaluate(&self.base.p, &s, EvalOpts::stored()).score else { continue };
            let line = self.seeds % LINES; self.seeds += 1;
            self.offer(&s, sc, line, "seed from another runner");
        }
        if self.archive.is_empty() {
            if self.own_seeds { self.width.iterate(ms * 0.6); self.planner.iterate(ms * 0.4); self.sync(); }
            return;
        }
        // fed from outside before its own seed engines found anything (`foundry`): they keep half the time for the
        // first minute, since on mid-size puzzles Width needs 5 to 20 s and its machines are far better seeds
        let boost = self.seed_boost && self.width.base().best.is_none() && self.planner.base().best.is_none() && self.base.elapsed < 60_000.0;
        let (w, pl) = if boost { (0.35, 0.15) } else { (0.15, 0.1) };
        if self.own_seeds { self.width.iterate(ms * w); self.planner.iterate(ms * pl); self.sync(); }
        while std::time::Instant::now() < end { self.step(); }
    }
}
impl Solver for Evo3 {
    fn iterate(&mut self, ms: f64) {
        let t0 = std::time::Instant::now();
        if self.base.an.supported { self.slice(ms); }
        account(&mut self.base, t0, ms);
    }
    fn base(&self) -> &Base { &self.base }
    fn base_mut(&mut self) -> &mut Base { &mut self.base }
    fn seed(&mut self, sol: &Solution) { if self.ops > 5 { self.foreign.push(sol.clone()); } }
    fn adopt(&mut self, saved: &Saved) -> Option<(Solution, Score)> {
        let r = self.base.adopt(saved)?;
        let cell = cell_of(&r.0, 0);
        if self.archive.get(&cell).map_or(true, |e| e.score.sum > r.1.sum) { self.archive.insert(cell, Elite { sol: r.0.clone(), score: r.1, line: 0 }); }
        Some(r)
    }
    fn progress(&self) -> serde_json::Value {
        serde_json::json!({ "evals": self.base.evals, "cells": self.archive.len(), "splitsTried": self.splits_tried, "splitsValid": self.splits_valid, "regripsValid": self.regrips_valid, "copiesTried": self.copies_tried, "copiesValid": self.copies_valid, "plays": self.total_plays, "wins": self.total_wins, "bestArms": self.best_arms, "plans": self.planner.progress()["plans"] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn solved(name: &str) -> (Puzzle, Solution, Score) {
        let list = crate::gen::generate_puzzles(7, 24);
        let p = list.iter().find(|p| p.title.as_deref() == Some(name)).unwrap().clone();
        let mut w = Planner::new(&p, 12345, Version::V3);
        for _ in 0..400 { w.iterate(50.0); if w.base.best.is_some() { break; } }
        let b = w.base.best.clone().expect("no seed");
        (p, b.sol, b.score)
    }
    #[test]
    fn a_turned_copy_feeds_the_same_output() {
        let (mut p, mut sol, _) = solved("Carry 2");
        assert!(output_symmetries(&p, &sol).is_empty(), "two atoms of different kinds have no turn");
        p.products[0].atoms.truncate(1);
        p.products[0].bonds.clear();
        sol.outputs.truncate(1);
        let (u, v) = (sol.outputs[0].u, sol.outputs[0].v);
        let at = (u + p.products[0].atoms[0].u, v + p.products[0].atoms[0].v);
        let sym = output_symmetries(&p, &sol);
        assert_eq!(sym.iter().filter(|x| x.0 == at).count(), 5);
        let two = copies(&sol, at, &[3], 8);
        assert_eq!((two.arms.len(), two.outputs.len()), (2 * sol.arms.len(), 1));
        assert_eq!(two.arms[sol.arms.len()].start, sol.arms[0].start + 4);
    }
    #[test]
    fn a_hand_off_in_place_goes() {
        let a = ArmPart { kind: ArmType::Arm1, u: 0, v: 0, rot: 0, len: 1, start: 0, tape: String::new(), track: None };
        let sol = Solution { arms: vec![a], ..Default::default() };
        // grab, turn, drop, grab again, turn, drop, walk home
        let m = Mach { tapes: vec![b"farfardd".to_vec()], starts: vec![0], period: 8 };
        assert_eq!(keep_hold(&sol, &m, 0, 0).unwrap().tapes[0], b"faOOardd".to_vec());
        // the second hold starts somewhere else
        let m = Mach { tapes: vec![b"faraOfrdd".to_vec()], starts: vec![0], period: 9 };
        assert!(keep_hold(&sol, &m, 0, 0).is_none());
    }
    #[test]
    fn regrip_drops_the_walk_back() {
        // grab, one turn, drop, one turn back: a hex arm has the next gripper in place after the drop
        let a = ArmPart { kind: ArmType::Arm1, u: 0, v: 0, rot: 0, len: 1, start: 0, tape: String::new(), track: None };
        let sol = Solution { arms: vec![a], ..Default::default() };
        let m = Mach { tapes: vec![b"fard".to_vec()], starts: vec![0], period: 4 };
        let (s, n) = regrip(&sol, &m, 0, ArmType::Arm6, false).unwrap();
        assert_eq!(s.arms[0].kind, ArmType::Arm6);
        assert_eq!(n.tapes[0], b"farO".to_vec());
        // a double arm is half a turn out: the walk stays
        assert!(regrip(&sol, &m, 0, ArmType::Arm2, false).is_none());
    }
    #[test]
    fn period_form_keeps_the_machine() {
        let (p, sol, sc) = solved("Bond 2");
        let m = Mach::of(&sol);
        assert_eq!(evaluate(&p, &m.apply(&sol), EvalOpts::default()).score.map(|s| s.sum), Some(sc.sum));
    }
    #[test]
    fn period_survives_when_every_arm_ends_on_a_blank() {
        let m = Mach { tapes: vec![b"frOO".to_vec(), b"OfrO".to_vec()], starts: vec![0, 0], period: 4 };
        let a = ArmPart { kind: ArmType::Arm1, u: 0, v: 0, rot: 0, len: 1, start: 0, tape: String::new(), track: None };
        let sol = Solution { arms: vec![a.clone(), a], ..Default::default() };
        let s = m.apply(&sol);
        assert_eq!(s.arms[0].tape, "frOr");
        // leading blanks become the arm's start, which is the same machine
        let back = Mach::of(&s);
        assert_eq!((back.period, back.tapes[0].clone(), back.tapes[1].clone(), back.starts[1]), (4, b"frOO".to_vec(), b"frOO".to_vec(), 1));
    }
    #[test]
    fn a_split_copy_stays_on_its_rotated_hexes() {
        let a = ArmPart { kind: ArmType::Arm1, u: 2, v: 0, rot: 3, len: 1, start: 0, tape: String::new(), track: None };
        let c = Pose::of(&a).grip(&a);
        assert_eq!(c, (1, 0));
        let (u, v) = turned((a.u, a.v), c, 3);
        let b = ArmPart { u, v, rot: mod6(a.rot + 3), ..a.clone() };
        assert_eq!(Pose::of(&b).grip(&b), c);
    }
    #[test]
    fn the_best_machine_is_valid() {
        let list = crate::gen::generate_puzzles(7, 24);
        let p = list.iter().find(|p| p.title.as_deref() == Some("Bond 2")).unwrap();
        let mut e = Evo3::new(p, 12345, 3);
        for _ in 0..60 { e.iterate(50.0); }
        let b = e.base.best.as_ref().expect("no solution in 3 s");
        assert_eq!(evaluate(p, &b.sol, EvalOpts::default()).score.map(|s| s.sum), Some(b.score.sum));
    }
}
