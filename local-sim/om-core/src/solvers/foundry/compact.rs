//! Compaction (OPTIMIZATIONS #18, docs/FOUNDRY.md G "slide a station"): cut empty stretches out of a straight track.
//!
//! Construction lays stations along one long straight track, and its arms spend most of their cycles riding across
//! stretches where nothing happens. A stretch of track can go when, in a full run, no part lies across it, no atom
//! ever rests in it, nothing is grabbed or dropped in it, and the arm on that track does nothing there but ride.
//! Then the stretch is cut out of the track and everything beyond it slides closer by its length. Every ride
//! through the cut becomes a wait at its near end, so the machine keeps its timing exactly (it waits where it used to
//! ride); area and track cost drop at once, and the retimer then removes the waits.

use crate::chem::*;
use crate::geom::*;
use crate::sim::*;
use rustc_hash::FxHashSet;

/// Twice the horizontal pixel position of a hex: rows are offset by half a hex.
fn x2(u: i32, v: i32) -> i32 { 2 * u + v }

/// The instruction arm `i` plays at cycle `c`.
fn inst(rt: &Runtime, i: usize, c: u32) -> u8 {
    let a = &rt.arms[i];
    if a.tape.is_empty() { return b'O'; }
    let idx = c as i64 - a.start as i64;
    if idx < 0 { return b'O'; }
    let idx = if a.halts { idx as usize } else { (idx % rt.period.max(1) as i64) as usize };
    a.tape.get(idx).copied().unwrap_or(b'O')
}

/// Cells of every part of a solution, one list per part, in a fixed order: arms (base, then its track), glyphs,
/// inputs, outputs, spare track.
fn part_cells(p: &Puzzle, sol: &Solution) -> Vec<Vec<(i32, i32)>> {
    let mut out = vec![];
    for a in &sol.arms { out.push(vec![(a.u, a.v)]); out.push(a.track.as_ref().map_or(vec![], |t| t.hexes.clone())); }
    for g in &sol.glyphs { out.push(g.kind.cells().iter().map(|&(cu, cv)| { let (ru, rv) = rot_hex(cu, cv, g.rot); (g.u + ru, g.v + rv) }).collect()); }
    for i in &sol.inputs { out.push(p.reagents.get(i.idx).map_or(vec![], |m| place_molecule(m, i.u, i.v, i.rot).iter().map(|c| (c.u, c.v)).collect())); }
    for o in &sol.outputs { out.push(p.products.get(o.idx).map_or(vec![], |m| place_molecule(m, o.u, o.v, o.rot).iter().filter(|c| c.el != REPEAT).map(|c| (c.u, c.v)).collect())); }
    out.push(sol.spare_track.clone());
    out
}

/// The machine with one empty stretch of one straight track cut out, for the largest stretches first. Each result
/// still needs the simulator's check.
pub fn compactions(p: &Puzzle, sol: &Solution) -> Vec<Solution> {
    let Ok(rt) = compile(p, sol, CompileOpts::default()) else { return vec![] };
    if rt.period == 0 { return vec![]; }
    // straight horizontal tracks, one arm each
    let tracks: Vec<usize> = (0..sol.arms.len()).filter(|&i| {
        let Some(t) = sol.arms[i].track.as_ref() else { return false };
        let h = &t.hexes;
        h.len() >= 4 && h.windows(2).all(|w| w[1].1 == w[0].1 && w[1].0 == w[0].0 + 1)
            && !sol.arms.iter().enumerate().any(|(j, b)| j != i && b.track.as_ref().map_or(false, |bt| bt.hexes == h.clone()))
    }).collect();
    if tracks.is_empty() { return vec![]; }
    // one full run: where atoms rest, where grippers grab or drop, where each track arm does more than ride
    let mut rest: FxHashSet<i32> = FxHashSet::default();
    let mut busy: Vec<FxHashSet<i32>> = vec![FxHashSet::default(); sol.arms.len()];
    let mut st = State::new(&rt, false, false);
    while !st.done && st.err.is_none() && st.cycle < 30_000 {
        for i in 0..rt.arms.len() {
            let c = inst(&rt, i, st.cycle);
            if c == b'O' { continue; }
            if matches!(c, b'f' | b'r') {
                for gi in 0..rt.arms[i].grips.len() { let (u, v) = State::grip_pos(&rt.arms[i], &st.arms[i], gi); rest.insert(x2(u, v)); }
            }
            if !matches!(c, b'g' | b't') { busy[i].insert(st.arms[i].track_idx); }
        }
        st.step(&rt, None);
        for (_, a) in st.alive_atoms() { if a.g == 0 { rest.insert(x2(a.u, a.v)); } }
    }
    if !st.done { return vec![]; }
    let cells = part_cells(p, sol);
    let mut out = vec![];
    for &ai in &tracks {
        let t = &sol.arms[ai].track.as_ref().unwrap().hexes;
        let (u0, v0) = t[0];
        // other parts' cells (not this arm's base or track)
        let mut taken: FxHashSet<i32> = FxHashSet::default();
        for (k, c) in cells.iter().enumerate() { if k == 2 * ai || k == 2 * ai + 1 { continue; } for &(u, v) in c { taken.insert(x2(u, v)); } }
        let free = |i: usize| {
            let x = x2(u0 + i as i32, v0);
            !busy[ai].contains(&(i as i32)) && (x - 1..=x + 1).all(|y| !rest.contains(&y) && !taken.contains(&y))
        };
        // maximal free runs (the simulator judges whether the parts on either side may come that close)
        let mut runs: Vec<(usize, usize)> = vec![];
        let mut i = 1;
        while i + 1 < t.len() {
            if !free(i) { i += 1; continue; }
            let s = i;
            while i + 1 < t.len() && free(i) { i += 1; }
            runs.push((s, i - s));
        }
        runs.sort_by_key(|r| std::cmp::Reverse(r.1));
        for (a, k) in runs.into_iter().take(6) {
            if k == 0 { continue; }
            if let Some(s) = cut(p, sol, &rt, &cells, ai, a, k) { out.push(s); }
        }
    }
    out
}

/// Cut track hexes `a..a + k` of arm `ai` and slide everything beyond them by `k`.
fn cut(_p: &Puzzle, sol: &Solution, rt: &Runtime, cells: &[Vec<(i32, i32)>], ai: usize, a: usize, k: usize) -> Option<Solution> {
    let t = &sol.arms[ai].track.as_ref()?.hexes;
    let (u0, v0) = t[0];
    let lo = x2(u0 + a as i32, v0);
    let hi = x2(u0 + (a + k - 1) as i32, v0);
    let side = |c: &[(i32, i32)]| -> Option<bool> {
        if c.is_empty() { return Some(false); }
        if c.iter().all(|&(u, v)| x2(u, v) <= lo - 2) { Some(false) } else if c.iter().all(|&(u, v)| x2(u, v) >= hi + 2) { Some(true) } else { None }
    };
    let mut out = sol.clone();
    let k32 = k as i32;
    // every part but the cut arm's base and track: keep or slide
    for (n, a2) in sol.arms.iter().enumerate() {
        if n == ai { continue; }
        let base = side(&cells[2 * n])?;
        let track = side(&cells[2 * n + 1])?;
        if a2.track.is_some() && base != track { return None; }
        if base { out.arms[n].u -= k32; if let Some(tr) = out.arms[n].track.as_mut() { for h in &mut tr.hexes { h.0 -= k32; } } }
    }
    let mut idx = 2 * sol.arms.len();
    for g in out.glyphs.iter_mut() { if side(&cells[idx])? { g.u -= k32; } idx += 1; }
    for i in out.inputs.iter_mut() { if side(&cells[idx])? { i.u -= k32; } idx += 1; }
    for o in out.outputs.iter_mut() { if side(&cells[idx])? { o.u -= k32; } idx += 1; }
    if !sol.spare_track.is_empty() { side(&cells[idx])?; out.spare_track.retain(|h| x2(h.0, h.1) <= lo - 2 || x2(h.0, h.1) >= hi + 2); for h in &mut out.spare_track { if x2(h.0, h.1) >= hi + 2 { h.0 -= k32; } } }
    // the cut arm: its track without the stretch, its base mapped, rides through the stretch become waits
    let m = |i: i32| -> i32 { if i < a as i32 { i } else if i < (a + k) as i32 { a as i32 - 1 } else { i - k32 } };
    let arm = &rt.arms[ai];
    let n = t.len() as i32;
    let mut tape = arm.tape.clone();
    let mut idx_now = arm.track_idx;
    for c in tape.iter_mut() {
        let next = match *c { b'g' => (idx_now + 1).min(n - 1), b't' => (idx_now - 1).max(0), _ => idx_now };
        if matches!(*c, b'g' | b't') && m(next) == m(idx_now) { *c = b'O'; }
        idx_now = next;
    }
    if idx_now != arm.track_idx { return None; }
    let new_hexes: Vec<(i32, i32)> = (0..n).filter(|&i| i < a as i32 || i >= (a + k) as i32).map(|i| (u0 + m(i), v0)).collect();
    let b = m(arm.track_idx);
    let oa = &mut out.arms[ai];
    oa.u = u0 + b; oa.v = v0;
    oa.track = Some(Track { hexes: new_hexes });
    // the arm whose tape sets the period keeps it: a last slot that became a wait gets an instruction that changes nothing
    if tape.len() == rt.period as usize && tape.last() == Some(&b'O') {
        let held = tape.iter().fold(false, |h, &c| match c { b'f' => true, b'r' => false, _ => h });
        *tape.last_mut().unwrap() = if held { b'f' } else { b'r' };
    }
    while tape.last() == Some(&b'O') { tape.pop(); }
    let lead = tape.iter().take_while(|&&c| c == b'O').count();
    oa.tape = String::from_utf8(tape[lead..].to_vec()).ok()?;
    oa.start = arm.start + lead as i32;
    // the other arms as compiled (expanded tapes, compiled starts), so every start is on one footing
    for (j, ra) in rt.arms.iter().enumerate() {
        if j == ai { continue; }
        out.arms[j].tape = String::from_utf8(ra.tape.clone()).ok()?;
        out.arms[j].start = ra.start;
    }
    Some(out)
}
