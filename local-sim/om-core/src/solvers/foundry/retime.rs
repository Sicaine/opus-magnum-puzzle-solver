//! Exact retiming of a working machine (docs/FOUNDRY.md, X for a fixed topology and fixed instruction order).
//!
//! The machine runs once in the simulator with `State::trace` on, from the empty board to its last product. Every instruction is an operation; every hex it
//! touches, and every glyph, input or output whose cells it changes, is a resource. Consecutive uses of one resource
//! keep their order (one tick apart at least), and uses in the same cycle stay together. Each arm's instructions keep
//! their order and its loop wraps after one period. The shortest period P that admits such a schedule is a modulo
//! scheduling problem with only precedence constraints: P is feasible when the graph with weights
//! latency − distance · P has no positive cycle (Bellman-Ford), feasibility grows with P, so a binary search finds
//! the optimum, and the longest paths at that P are the earliest start of every instruction.
//!
//! Keeping every resource's order keeps the sequence of states each hex, glyph, input and output goes through, so
//! the machine does what it did, with the arms overlapped as tightly as the order allows. The simulator decides in
//! the end (start-up from the empty board is not part of the model).

use crate::chem::*;
use crate::sim::*;
use rustc_hash::FxHashMap;

/// Why a machine could not be retimed (counted in the runner's progress).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Skip { Compile, Halts, Unfinished, TooLarge, SeedNotReproduced, NoGain }
impl Skip {
    pub fn name(self) -> &'static str {
        match self { Skip::Compile => "compile", Skip::Halts => "halting arm", Skip::Unfinished => "does not finish", Skip::TooLarge => "too large", Skip::SeedNotReproduced => "seed order infeasible", Skip::NoGain => "no shorter period" }
    }
}

const MAX_RELAX: u64 = 60_000_000;
/// The stored evaluation's limit.
const MAX_CYCLES: u32 = 30_000;

pub struct Retimed { pub sols: Vec<(usize, Solution)>, pub ops: usize, pub edges: usize, pub period0: usize }

struct Graph { n: usize, edges: Vec<(u32, u32, i32, i32)> } // (from, to, latency, distance)

impl Graph {
    /// Longest-path start times at period `p`, or None when a positive cycle (or the work cap) says infeasible.
    fn times(&self, p: i64) -> Option<Vec<i64>> {
        let n = self.n;
        let mut out: Vec<Vec<(u32, i64)>> = vec![vec![]; n];
        for &(u, v, l, d) in &self.edges { out[u as usize].push((v, l as i64 - d as i64 * p)); }
        let mut t = vec![0i64; n];
        let mut inq = vec![true; n];
        let mut cnt = vec![0u32; n];
        let mut q: std::collections::VecDeque<u32> = (0..n as u32).collect();
        let mut work = 0u64;
        while let Some(u) = q.pop_front() {
            inq[u as usize] = false;
            let tu = t[u as usize];
            for &(v, w) in &out[u as usize] {
                work += 1;
                if tu + w > t[v as usize] {
                    t[v as usize] = tu + w;
                    if !inq[v as usize] {
                        cnt[v as usize] += 1;
                        if cnt[v as usize] as usize > n || work > MAX_RELAX { return None; }
                        inq[v as usize] = true;
                        q.push_back(v);
                    }
                }
            }
        }
        Some(t)
    }
}

/// Retime `sol`: machines at the shortest period found and the next two, for the caller to check.
/// `max_ops` and `max_cycles` cap the work: a machine with more instructions, or one that runs longer to its last
/// product, is skipped (recording and searching it would take seconds).
pub fn retime(p: &Puzzle, sol: &Solution, max_ops: usize, max_cycles: u32) -> Result<Retimed, Skip> {
    let rt = compile(p, sol, CompileOpts::default()).map_err(|_| Skip::Compile)?;
    if rt.arms.iter().any(|a| a.halts) { return Err(Skip::Halts); }
    let p0 = rt.period as usize;
    if p0 == 0 { return Err(Skip::Unfinished); }
    // operations: the non-blank instructions of every tape, in tape order
    let mut op_of: Vec<Vec<i32>> = vec![];
    let mut ops: Vec<(usize, usize)> = vec![]; // (arm, tape index)
    for (a, arm) in rt.arms.iter().enumerate() {
        let mut row = vec![-1i32; arm.tape.len()];
        for (i, &c) in arm.tape.iter().enumerate() { if c != b'O' { row[i] = ops.len() as i32; ops.push((a, i)); } }
        op_of.push(row);
    }
    if ops.is_empty() { return Err(Skip::Unfinished); }
    if ops.len() > max_ops { return Err(Skip::TooLarge); }
    // record the whole run, from the empty board to the last product: Sum needs nothing beyond it, and every order
    // that start-up, growing polymer chains or waste piles impose is then in the graph
    let mut st = State::new(&rt, false, false);
    st.trace = Some(Box::default());
    while !st.done && st.err.is_none() && st.cycle < max_cycles.min(MAX_CYCLES) { st.step(&rt, None); }
    if !st.done { return Err(if st.err.is_none() && st.cycle >= max_cycles { Skip::TooLarge } else { Skip::Unfinished }); }
    let touches = *st.trace.take().unwrap();
    // resources: every hex, plus one per glyph, input and output for the hexes it watches
    let mut watch: FxHashMap<u32, u32> = FxHashMap::default();
    let mut nres = 0u32;
    let mut group = |cells: &mut dyn Iterator<Item = u32>| { for c in cells { watch.insert(c, nres); } nres += 1; };
    for g in &rt.glyphs { group(&mut g.cells.iter().map(|&(u, v)| crate::geom::hex_key(u, v))); }
    for i in &rt.inputs { group(&mut i.iter().map(|c| crate::geom::hex_key(c.u, c.v))); }
    for o in &rt.outputs { group(&mut o.cells.iter().map(|c| crate::geom::hex_key(c.u, c.v))); }
    // (resource key, cycle, op, loop)
    let mut uses: Vec<(u64, u32, u32, i32)> = Vec::with_capacity(touches.len() + touches.len() / 4);
    for t in &touches {
        let a = t.arm as usize;
        let arm = &rt.arms[a];
        let rel = t.cycle as i64 - arm.start as i64;
        if rel < 0 { continue; }
        let (k, i) = ((rel / p0 as i64) as i32, (rel % p0 as i64) as usize);
        let Some(&op) = op_of[a].get(i) else { continue };
        if op < 0 { continue; }
        uses.push(((t.hex as u64) << 1, t.cycle, op as u32, k));
        if t.rest { if let Some(&r) = watch.get(&t.hex) { uses.push((((r as u64) << 1) | 1, t.cycle, op as u32, k)); } }
    }
    uses.sort_unstable();
    uses.dedup();
    let mut emap: FxHashMap<(u32, u32, i32), i32> = FxHashMap::default();
    let add = |u: u32, v: u32, l: i32, d: i32, emap: &mut FxHashMap<(u32, u32, i32), i32>| {
        if u == v && d == 0 { return; }
        let e = emap.entry((u, v, d)).or_insert(l);
        if l > *e { *e = l; }
    };
    let mut i = 0;
    let mut prev: Vec<(u32, i32)> = vec![];
    while i < uses.len() {
        let key = uses[i].0;
        prev.clear();
        while i < uses.len() && uses[i].0 == key {
            let cyc = uses[i].1;
            let mut cur: Vec<(u32, i32)> = vec![];
            while i < uses.len() && uses[i].0 == key && uses[i].1 == cyc { cur.push((uses[i].2, uses[i].3)); i += 1; }
            // same cycle: they stay together
            for w in cur.windows(2) { let ((u, ku), (v, kv)) = (w[0], w[1]); add(u, v, 0, kv - ku, &mut emap); add(v, u, 0, ku - kv, &mut emap); }
            // the previous use of this resource comes first, a tick earlier at least
            for &(u, ku) in &prev { for &(v, kv) in &cur { add(u, v, 1, kv - ku, &mut emap); } }
            prev = cur;
        }
    }
    // each arm keeps its order and closes its loop
    let mut per_arm = vec![0usize; rt.arms.len()];
    for a in 0..rt.arms.len() {
        let ids: Vec<u32> = op_of[a].iter().filter(|&&o| o >= 0).map(|&o| o as u32).collect();
        per_arm[a] = ids.len();
        for w in ids.windows(2) { add(w[0], w[1], 1, 0, &mut emap); }
        if let (Some(&f), Some(&l)) = (ids.first(), ids.last()) { add(l, f, 1, 1, &mut emap); }
    }
    let g = Graph { n: ops.len(), edges: emap.into_iter().map(|((u, v, d), l)| (u, v, l, d)).collect() };
    let lo = per_arm.iter().copied().max().unwrap_or(1).max(1);
    if g.times(p0 as i64).is_none() { return Err(Skip::SeedNotReproduced); }
    let (mut a, mut b) = (lo, p0); // b feasible
    while a < b {
        let m = (a + b) / 2;
        if g.times(m as i64).is_some() { b = m; } else { a = m + 1; }
    }
    if b >= p0 { return Err(Skip::NoGain); }
    let mut sols = vec![];
    for pp in b..(b + 3).min(p0) {
        let Some(t) = g.times(pp as i64) else { continue };
        if let Some(s) = build(sol, &rt, &ops, &op_of, &t, pp) { sols.push((pp, s)); }
    }
    Ok(Retimed { sols, ops: ops.len(), edges: g.edges.len(), period0: p0 })
}

/// Tapes from start times: each arm's instructions at their times, its first one at `start`; one arm's tape held open
/// to the full period by an instruction that changes nothing.
fn build(sol: &Solution, rt: &Runtime, ops: &[(usize, usize)], op_of: &[Vec<i32>], t: &[i64], p: usize) -> Option<Solution> {
    let tmin = t.iter().copied().min()?;
    let mut out = sol.clone();
    let mut longest = 0usize;
    let mut tapes: Vec<Option<(Vec<u8>, i64)>> = vec![None; rt.arms.len()];
    for (a, arm) in rt.arms.iter().enumerate() {
        let ids: Vec<usize> = op_of[a].iter().filter(|&&o| o >= 0).map(|&o| o as usize).collect();
        let Some(&first) = ids.first() else { continue };
        let base = t[first];
        let mut tape = vec![b'O'; p];
        for &o in &ids {
            let pos = (t[o] - base) as usize;
            if pos >= p || tape[pos] != b'O' { return None; }
            tape[pos] = arm.tape[ops[o].1];
        }
        let len = tape.iter().rposition(|&c| c != b'O').map_or(0, |x| x + 1);
        longest = longest.max(len);
        tapes[a] = Some((tape, base - tmin));
    }
    if longest < p {
        // hold the period open: a grab while holding, or a drop while not, at the last slot of some arm
        let mut done = false;
        for (a, slot) in tapes.iter_mut().enumerate() {
            let Some((tape, _)) = slot.as_mut() else { continue };
            if rt.arms[a].kind.wheel() || tape[p - 1] != b'O' { continue; }
            let mut held = false;
            for &c in tape.iter() { match c { b'f' => held = true, b'r' => held = false, _ => {} } }
            tape[p - 1] = if held { b'f' } else { b'r' };
            done = true;
            break;
        }
        if !done { return None; }
    }
    // the solution's arms are in the same order as the runtime's
    for (a, slot) in tapes.into_iter().enumerate() {
        let Some((mut tape, start)) = slot else { continue };
        while tape.last() == Some(&b'O') { tape.pop(); }
        out.arms[a].tape = String::from_utf8(tape).ok()?;
        out.arms[a].start = start as i32;
    }
    Some(out)
}

/// Every part and instruction is one the puzzle allows (omsim checks this; our simulator does not).
pub fn permitted(p: &Puzzle, sol: &Solution) -> bool {
    let Some(bits) = p.parts_available.map(|b| b as u64) else { return true };
    let ok = |bit: u32| (bits >> bit) & 1 == 1;
    for a in &sol.arms {
        if !ok(a.kind.bit()) { return false; }
        if a.track.is_some() && !ok(3) { return false; }
        for c in a.tape.bytes() {
            let need = match c { b'a' | b'd' | b'r' => 22, b'f' => 23, b'q' | b'e' => 26, b'w' | b's' => 2, b'g' | b't' => 3, b'X' => 24, b'C' => 25, _ => continue };
            if !ok(need) { return false; }
        }
    }
    sol.glyphs.iter().all(|g| ok(g.kind.bit())) && (sol.spare_track.is_empty() || ok(3))
}

/// A structural hash of a machine (not its JSON).
pub fn machine_hash(sol: &Solution) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    for a in &sol.arms { (a.kind.bit(), a.u, a.v, a.rot, a.len, a.start, &a.tape).hash(&mut h); if let Some(t) = &a.track { t.hexes.hash(&mut h); } }
    for g in &sol.glyphs { (g.kind.bit(), g.u, g.v, g.rot).hash(&mut h); }
    for i in sol.inputs.iter().chain(&sol.outputs) { (i.idx, i.u, i.v, i.rot).hash(&mut h); }
    h.finish()
}

