//! G, Foundry's own topology move (docs/FOUNDRY.md): offload a carry of the busiest arm to a new arm.
//!
//! A carry is a grab at hex F and a drop at hex D by a one-gripper arm. A new arm1 on a seat S that reaches both F
//! and D at one length takes it over: grab, turn from F to D, pivot so the molecule arrives turned as before, drop,
//! turn back. The old arm walks empty between the same poses instead, so its later instructions still find it where
//! they expect. Seats are only hexes the machine never uses (no part, no atom, no swing passes there), so the new base
//! is in nobody's way. The new arm starts at the cycle the old arm grabbed; the simulator checks the candidate, and
//! the retimer then overlaps the arms as tightly as their order allows.

use crate::chem::*;
use crate::geom::*;
use crate::sim::*;
use rustc_hash::FxHashSet;

/// Carries tried per machine, at most.
const MAX_CANDIDATES: usize = 48;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Pose { rot: i32, len: i32, tr: i32 }

fn step(a: &RtArm, p: &mut Pose, c: u8) {
    let n = a.track.as_ref().map_or(0, |t| t.hexes.len() as i32);
    let looped = a.track.as_ref().map_or(false, |t| t.looped);
    match c {
        b'a' => p.rot += 1,
        b'd' => p.rot -= 1,
        b'w' if a.piston && p.len < 3 => p.len += 1,
        b's' if a.piston && p.len > 1 => p.len -= 1,
        b'g' if n > 0 => { if p.tr + 1 < n { p.tr += 1 } else if looped { p.tr = 0 } }
        b't' if n > 0 => { if p.tr > 0 { p.tr -= 1 } else if looped { p.tr = n - 1 } }
        _ => {}
    }
}
fn base(a: &RtArm, p: &Pose) -> Hex { a.track.as_ref().filter(|t| !t.hexes.is_empty()).map_or((a.u, a.v), |t| t.hexes[p.tr as usize]) }
fn grip(a: &RtArm, p: &Pose) -> Hex { let (b, d) = (base(a, p), DIRS[mod6(p.rot + a.grips[0]) as usize]); (b.0 + d.0 * p.len, b.1 + d.1 * p.len) }
type Hex = (i32, i32);

/// The shortest empty walk from one pose to another (track, then turn, then length).
fn path(a: &RtArm, from: &Pose, to: &Pose) -> Vec<u8> {
    let mut m = vec![];
    let n = a.track.as_ref().map_or(0, |t| t.hexes.len() as i32);
    let looped = a.track.as_ref().map_or(false, |t| t.looped);
    if n > 0 && from.tr != to.tr {
        let fwd = (to.tr - from.tr).rem_euclid(n);
        if looped && fwd > n / 2 { m.resize(m.len() + (n - fwd) as usize, b't'); }
        else if looped || to.tr > from.tr { m.resize(m.len() + if looped { fwd } else { to.tr - from.tr } as usize, b'g'); }
        else { m.resize(m.len() + (from.tr - to.tr) as usize, b't'); }
    }
    let k = mod6(to.rot - from.rot);
    if k <= 3 { m.resize(m.len() + k as usize, b'a'); } else { m.resize(m.len() + (6 - k) as usize, b'd'); }
    for _ in from.len..to.len { m.push(b'w'); }
    for _ in to.len..from.len { m.push(b's'); }
    m
}

/// The direction index of `v` if it is `len` hexes straight along one.
fn dir_of_len(v: Hex, len: i32) -> Option<usize> { (0..6).find(|&d| DIRS[d].0 * len == v.0 && DIRS[d].1 * len == v.1) }

/// Machines with one carry of a busy arm handed to a new arm1. Each still needs the simulator's check.
pub fn offloads(p: &Puzzle, an: &Analysis, sol: &Solution) -> Vec<Solution> {
    let Ok(rt) = compile(p, sol, CompileOpts::default()) else { return vec![] };
    if rt.arms.iter().any(|a| a.halts) || rt.period == 0 || !an.allowed_arm[0] { return vec![]; }
    let pivot_ok = p.parts_available.map_or(true, |b| ((b as u64) >> 26) & 1 == 1);
    let per = rt.period as usize;
    // every hex the run uses: parts, atoms, swings
    let mut st = State::new(&rt, true, false);
    while !st.done && st.err.is_none() && st.cycle < 30_000 { st.step(&rt, None); }
    if !st.done { return vec![]; }
    let used: FxHashSet<u32> = st.area.take().unwrap_or_default();
    // the solution written from the runtime: expanded tapes, starts as compiled
    let mut flat = sol.clone();
    for (i, a) in rt.arms.iter().enumerate() { flat.arms[i].tape = String::from_utf8(a.tape.clone()).unwrap_or_default(); flat.arms[i].start = a.start; }
    let mut order: Vec<usize> = (0..rt.arms.len()).filter(|&i| rt.arms[i].grips.len() == 1 && !rt.arms[i].kind.wheel()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(rt.arms[i].tape.iter().filter(|&&c| c != b'O').count()));
    let mut out = vec![];
    for &ai in order.iter().take(2) {
        let a = &rt.arms[ai];
        let mut tape = a.tape.clone();
        tape.resize(per, b'O');
        // poses before every slot, and the carries
        let mut pose = Pose { rot: a.rot, len: a.len, tr: a.track_idx.max(0) };
        let first = pose;
        let mut poses = Vec::with_capacity(per + 1);
        let mut carries: Vec<(usize, usize)> = vec![];
        let mut open: Option<usize> = None;
        let mut ok = true;
        for (i, &c) in tape.iter().enumerate() {
            poses.push(pose);
            match c {
                b'f' => { if open.is_some() { ok = false; break; } open = Some(i); }
                b'r' => { match open.take() { Some(t0) => carries.push((t0, i)), None => {} } }
                _ => step(a, &mut pose, c),
            }
        }
        poses.push(pose);
        if !ok || open.is_some() || mod6(pose.rot - first.rot) != 0 || pose.len != first.len || pose.tr != first.tr { continue; }
        // longest carries first: they free the most slots
        carries.sort_by_key(|&(t0, t1)| std::cmp::Reverse(t1 - t0));
        for &(t0, t1) in &carries {
            if t1 <= t0 + 1 { continue; }
            let (f, d) = (grip(a, &poses[t0]), grip(a, &poses[t1]));
            if f == d { continue; }
            // how the molecule turned on the way
            let turn: i32 = tape[t0 + 1..t1].iter().map(|&c| match c { b'a' | b'q' => 1, b'd' | b'e' => -1, _ => 0 }).sum();
            // the molecule's size at the grab, from the run's second loop (the first may still be filling up)
            let single = molecule_size(&rt, a.start as u32 + (t0 + per) as u32, f) <= 1;
            for len in 1..=3 {
                for du in -len..=len { for dv in -len..=len {
                    let s = (f.0 + du, f.1 + dv);
                    if hex_dist(f.0 - s.0, f.1 - s.1) != len || hex_dist(d.0 - s.0, d.1 - s.1) != len { continue; }
                    if used.contains(&hex_key(s.0, s.1)) { continue; }
                    let (Some(df), Some(dd)) = (dir_of_len((f.0 - s.0, f.1 - s.1), len), dir_of_len((d.0 - s.0, d.1 - s.1), len)) else { continue };
                    let k = mod6(dd as i32 - df as i32);
                    // both ways round: the short way first, the long one may pass clear of something
                    for way in [if k <= 3 { k } else { k - 6 }, if k <= 3 { k - 6 } else { k }] {
                    if k == 0 && way != 0 { continue; }
                    let (word, back): (Vec<u8>, Vec<u8>) = if way >= 0 { (vec![b'a'; way as usize], vec![b'd'; way as usize]) } else { (vec![b'd'; (-way) as usize], vec![b'a'; (-way) as usize]) };
                    let signed = way;
                    let pv = if single { 0 } else { mod6(turn - signed) };
                    if pv != 0 && !pivot_ok { continue; }
                    let piv: Vec<u8> = if pv <= 3 { vec![b'q'; pv as usize] } else { vec![b'e'; (6 - pv) as usize] };
                    let mut bt = vec![b'f'];
                    bt.extend(&word); bt.extend(&piv); bt.push(b'r'); bt.extend(&back);
                    if bt.len() > per { continue; }
                    // the old arm walks empty between the same poses, its timing otherwise unchanged
                    let walk = path(a, &poses[t0], &poses[t1]);
                    if walk.len() > t1 - t0 + 1 { continue; }
                    let mut na = tape.clone();
                    for x in t0..=t1 { na[x] = b'O'; }
                    for (j, &c) in walk.iter().enumerate() { na[t0 + j] = c; }
                    while na.last() == Some(&b'O') { na.pop(); }
                    let lead = na.iter().take_while(|&&c| c == b'O').count();
                    let mut cand = flat.clone();
                    cand.arms[ai].tape = String::from_utf8(na[lead..].to_vec()).unwrap_or_default();
                    cand.arms[ai].start = a.start + lead as i32;
                    cand.arms.push(ArmPart { kind: ArmType::Arm1, u: s.0, v: s.1, rot: df as i32, len, start: a.start + t0 as i32, tape: String::from_utf8(bt).unwrap_or_default(), track: None });
                    out.push(cand);
                    if out.len() >= MAX_CANDIDATES { return out; }
                    }
                }}
            }
        }
    }
    out
}

/// Atoms in the molecule under hex `h` right after the grab at cycle `at` (1 if unknown).
fn molecule_size(rt: &Runtime, at: u32, h: Hex) -> usize {
    let mut st = State::new(rt, false, false);
    while st.cycle <= at && st.err.is_none() { st.step(rt, None); }
    st.at(h.0, h.1).map_or(1, |x| st.component(x).len())
}
