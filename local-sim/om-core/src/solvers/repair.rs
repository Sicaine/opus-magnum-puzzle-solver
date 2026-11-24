//! `repair@1`: adaptive large neighbourhood search over working machines.
//!
//! It never builds a machine. It starts from machines that already work (the leaderboard's on the seeded puzzles, other
//! runners' in the race, the embedded Evolution's otherwise) and repeats one step: *destroy* a piece of a machine with
//! one edit, and if the simulator then rejects it, *repair* it with further edits aimed at the cycle and the hex where
//! the simulator reported the failure. A broken machine fails early, so a repair attempt costs far less than a full
//! run. Only machines the simulator accepts from the empty board are kept.
//!
//! Each kind of edit is credited with the Sum it gained per millisecond it used, and a bandit picks the next kind by
//! that rate. Evolution v6 runs inside as one more operator with its own share, so its structural moves (split, regrip,
//! keep hold, copies) stay available, and every improvement crosses between the two.

use super::evo3::{Evo3, Mach};
use super::foundry::retime::{machine_hash, permitted};
use super::layout::{all_parts, part_pose, set_pose, PartRef};
use super::*;
use crate::geom::*;
use rustc_hash::FxHashSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    /// an instruction removed: later ones move one slot up and a blank closes the tape
    Del(usize, usize),
    /// an instruction inserted, paid for by the next blank after it
    Ins(usize, usize, u8),
    Set(usize, usize, u8),
    Swap(usize, usize),
    /// an arm starts earlier or later
    Phase(usize, i32),
    /// one slot less for every arm, from this cycle on
    Cut(i32),
    PartMove(PartRef, usize),
    PartTurn(PartRef, i32),
    ArmMove(usize, usize),
    ArmTurn(usize, i32),
    ArmLen(usize, i32),
    ArmKind(usize, ArmType),
    ArmDrop(usize),
    GlyphDrop(usize),
}
pub const CLASSES: [&str; 14] = ["delete", "insert", "replace", "swap", "phase", "cut", "move part", "turn part", "move arm", "turn arm", "arm length", "arm kind", "drop arm", "drop glyph"];
impl Edit {
    pub fn class(&self) -> usize {
        match self { Edit::Del(..) => 0, Edit::Ins(..) => 1, Edit::Set(..) => 2, Edit::Swap(..) => 3, Edit::Phase(..) => 4, Edit::Cut(..) => 5, Edit::PartMove(..) => 6, Edit::PartTurn(..) => 7, Edit::ArmMove(..) => 8, Edit::ArmTurn(..) => 9, Edit::ArmLen(..) => 10, Edit::ArmKind(..) => 11, Edit::ArmDrop(..) => 12, Edit::GlyphDrop(..) => 13 }
    }
    fn arm(&self) -> Option<usize> {
        match *self { Edit::Del(a, _) | Edit::Ins(a, _, _) | Edit::Set(a, _, _) | Edit::Swap(a, _) | Edit::Phase(a, _) | Edit::ArmMove(a, _) | Edit::ArmTurn(a, _) | Edit::ArmLen(a, _) | Edit::ArmKind(a, _) => Some(a), _ => None }
    }
}

/// Instructions an arm can run.
fn alphabet(a: &ArmPart) -> Vec<u8> {
    let mut v = b"adfrqe".to_vec();
    if a.kind.piston() { v.extend(b"ws"); }
    if a.track.is_some() { v.extend(b"gt"); }
    v
}

/// The machine after one edit, or `None` where the edit does not apply.
pub fn apply(sol: &Solution, e: Edit) -> Option<Solution> {
    let tape_edit = |f: &dyn Fn(&mut Mach) -> Option<()>| { let mut m = Mach::of(sol); if m.period == 0 { return None; } f(&mut m)?; Some(m.apply(sol)) };
    match e {
        Edit::Del(a, k) => tape_edit(&|m| { let t = m.tapes.get_mut(a)?; if k >= t.len() { return None; } t.remove(k); t.push(b'O'); Some(()) }),
        Edit::Ins(a, k, c) => tape_edit(&|m| { let t = m.tapes.get_mut(a)?; let j = (k..t.len()).find(|&j| t[j] == b'O')?; t.remove(j); t.insert(k, c); Some(()) }),
        Edit::Set(a, k, c) => tape_edit(&|m| { let t = m.tapes.get_mut(a)?; if k >= t.len() || t[k] == c { return None; } t[k] = c; Some(()) }),
        Edit::Swap(a, k) => tape_edit(&|m| { let t = m.tapes.get_mut(a)?; if k + 1 >= t.len() || t[k] == t[k + 1] { return None; } t.swap(k, k + 1); Some(()) }),
        Edit::Phase(a, d) => tape_edit(&|m| { if a >= m.starts.len() || m.starts[a] + d < 0 { return None; } m.starts[a] += d; Some(()) }),
        Edit::Cut(tau) => tape_edit(&|m| m.cut(tau).then_some(())),
        Edit::PartMove(r, d) => { let mut c = sol.clone(); let (u, v, rot) = part_pose(sol, r); set_pose(&mut c, r, (u + DIRS[d].0, v + DIRS[d].1, rot)); Some(c) }
        Edit::PartTurn(r, dr) => { let mut c = sol.clone(); let (u, v, rot) = part_pose(sol, r); set_pose(&mut c, r, (u, v, mod6(rot + dr))); Some(c) }
        Edit::ArmMove(a, d) => {
            let mut c = sol.clone(); let x = c.arms.get_mut(a)?;
            x.u += DIRS[d].0; x.v += DIRS[d].1;
            if let Some(t) = &mut x.track { for h in &mut t.hexes { h.0 += DIRS[d].0; h.1 += DIRS[d].1; } }
            Some(c)
        }
        Edit::ArmTurn(a, dr) => { let mut c = sol.clone(); let x = c.arms.get_mut(a)?; x.rot = mod6(x.rot + dr); Some(c) }
        Edit::ArmLen(a, dl) => { let mut c = sol.clone(); let x = c.arms.get_mut(a)?; let l = x.len + dl; if !(1..=3).contains(&l) { return None; } x.len = l; Some(c) }
        Edit::ArmKind(a, k) => {
            let mut c = sol.clone(); let x = c.arms.get_mut(a)?;
            if x.kind == k || x.kind.wheel() { return None; }
            x.kind = k;
            if !k.piston() { x.tape = x.tape.replace(['w', 's'], "O"); }
            Some(c)
        }
        Edit::ArmDrop(a) => { if sol.arms.len() < 2 || a >= sol.arms.len() { return None; } let mut c = sol.clone(); c.arms.remove(a); Some(c) }
        Edit::GlyphDrop(g) => { if g >= sol.glyphs.len() { return None; } let mut c = sol.clone(); c.glyphs.remove(g); Some(c) }
    }
}

/// One run of a machine: its score if it finished, else how far it got and where it failed.
#[derive(Clone, Debug, Default)]
pub struct Run { pub score: Option<Score>, pub compile_error: bool, pub cycle: u32, pub outputs: u32, pub at: Option<(i32, i32)>, pub near: Vec<usize> }
impl Run {
    /// Broken machines compared: more products first, then later failure.
    fn progress(&self) -> (i64, i64) { if self.compile_error { (-1, -1) } else { (self.outputs as i64, self.cycle as i64) } }
}

/// Simulate for at most `limit` cycles. On a failure, `near` lists the arms with a base or gripper within two hexes of it.
pub fn run(p: &Puzzle, sol: &Solution, limit: u32) -> Run {
    let Ok(rt) = compile(p, sol, CompileOpts::default()) else { return Run { compile_error: true, ..Default::default() } };
    let mut st = State::new(&rt, true, false);
    while !st.done && st.err.is_none() && st.cycle < limit { st.step(&rt, None); }
    let outputs: u32 = st.out_count.iter().map(|&c| c.min(rt.target)).sum();
    let mut r = Run { cycle: st.cycle, outputs, at: st.err_at, ..Default::default() };
    if st.done && st.err.is_none() {
        let cost = solution_cost(sol);
        let area = st.area.as_ref().map_or(0, |a| a.len() as u32);
        r.score = Some(Score { cost, cycles: st.cycle, area, instr: instruction_count(sol), sum: cost + st.cycle + area });
    } else if let Some(h) = st.err_at {
        for (i, (a, s)) in rt.arms.iter().zip(&st.arms).enumerate() {
            let close = |x: (i32, i32)| hex_dist(x.0 - h.0, x.1 - h.1) <= 2;
            if close((s.u, s.v)) || a.grips.iter().any(|g| { let d = DIRS[mod6(s.rot + g) as usize]; close((s.u + d.0 * s.len, s.v + d.1 * s.len)) }) { r.near.push(i); }
        }
    }
    r
}

/// Edits that may mend a machine that failed at `r.cycle` on hex `r.at`: instructions of the arms there in the slots
/// just before the failure, their starts, one cycle cut from every arm, and the parts next to the hex.
fn repairs(sol: &Solution, r: &Run, destroyed: Option<usize>) -> Vec<Edit> {
    let Some(h) = r.at else { return vec![] };
    let m = Mach::of(sol);
    if m.period == 0 { return vec![]; }
    let mut arms = r.near.clone();
    if let Some(a) = destroyed { if a < sol.arms.len() && !arms.contains(&a) { arms.push(a); } }
    let mut out = vec![];
    let c = r.cycle as i32;
    for &a in &arms {
        let Some(t) = m.tapes.get(a) else { continue };
        let abc = alphabet(&sol.arms[a]);
        for dc in -2..=0 {
            if c + dc < m.starts[a] { continue; }
            let k = (c + dc - m.starts[a]).rem_euclid(m.period as i32) as usize;
            out.push(Edit::Del(a, k));
            out.push(Edit::Swap(a, k));
            if t[k] != b'O' { out.push(Edit::Set(a, k, b'O')); }
            for &ch in &abc { out.push(Edit::Ins(a, k, ch)); if t[k] != ch { out.push(Edit::Set(a, k, ch)); } }
        }
        out.push(Edit::Phase(a, 1));
        out.push(Edit::Phase(a, -1));
    }
    out.push(Edit::Cut(c - 1));
    for part in all_parts(sol) {
        let (u, v, _) = part_pose(sol, part);
        if hex_dist(u - h.0, v - h.1) > 2 { continue; }
        for d in 0..6 { out.push(Edit::PartMove(part, d)); }
        out.push(Edit::PartTurn(part, 1));
        out.push(Edit::PartTurn(part, -1));
    }
    out
}

struct Line { sol: Solution, score: Score }

/// Repair rounds after a destroy, and the repair edits tried per round.
const DEPTH: usize = 2;
const ROUND: usize = 160;
const LINES: usize = 8;
const N: usize = CLASSES.len();
/// Sum gained per second by each class of destroy, measured over the 224 seeded leaderboard puzzles at 20 s
/// (`bench --solver repair@1 --set seed --stats`, 24 Nov 2026, after polymer chains began to block parts): cutting a
/// cycle 0.52, a cheaper arm kind 1.27 from three hits, a start shift 0.15, everything else no hit in about 10 s each.
/// The bandit starts from these as if it had already spent `PRIOR_MS` on each class, and its own measurements on the
/// puzzle take over from there. Classes without a hit keep a small rate so that they are still tried.
const PRIOR: [f64; N] = [0.02, 0.02, 0.02, 0.02, 0.15, 0.5, 0.02, 0.02, 0.02, 0.02, 0.02, 0.5, 0.02, 0.02];
const PRIOR_MS: f64 = 20_000.0;

pub struct Repair {
    pub base: Base,
    evo: Evo3,
    lines: Vec<Line>,
    pending: Vec<Solution>,
    seen: FxHashSet<u64>,
    /// discounted tries, Sum gained and milliseconds per class of destroy
    plays: [f64; N], gain: [f64; N], ms: [f64; N],
    /// totals per class: tries, improvements without repair, improvements after repair, Sum gained, milliseconds
    tot: [(u64, u64, u64, u64, f64); N],
    /// repair edits that completed an improvement, per class
    mended: [u64; N],
    neutral: u64,
    /// discounted Sum gained and milliseconds: this search, Evolution
    rate: [(f64, f64); 2],
    evo_given: u32,
    forbidden: u32,
    /// Sum each side has taken off since the start
    won: [u64; 2],
}

impl Repair {
    pub fn new(p: &Puzzle, seed: u32) -> Repair {
        let mut base = Base::new(p, seed);
        let usual = pipeline::analysis(p);
        base.an = if usual.supported { usual } else { pipeline::analysis_finite(p) };
        let mut evo = Evo3::new(p, seed ^ 0x9e37_79b9, 6);
        evo.base_mut().an = base.an.clone();
        Repair { base, evo, lines: vec![], pending: vec![], seen: FxHashSet::default(), plays: [1.0; N], gain: PRIOR.map(|r| r * PRIOR_MS / 1e3), ms: [PRIOR_MS; N], tot: [(0, 0, 0, 0, 0.0); N], mended: [0; N], neutral: 0, rate: [(1.0, 1000.0); 2], evo_given: u32::MAX, forbidden: 0, won: [0; 2] }
    }

    /// A working machine joins the lines, the best first. Returns true if it is the best so far.
    fn admit(&mut self, sol: &Solution, score: Score, how: &str) -> bool {
        if !permitted(&self.base.p, sol) { self.forbidden += 1; return false; }
        let best = self.base.record(sol, score, how);
        if self.seen.insert(machine_hash(sol)) {
            self.lines.push(Line { sol: sol.clone(), score });
            self.lines.sort_by_key(|l| l.score.sum);
            self.lines.truncate(LINES);
        }
        best
    }

    fn sample(&mut self, k: usize, sol: &Solution) -> Option<Edit> {
        let rng = &mut self.base.rng;
        let na = sol.arms.len();
        if na == 0 { return None; }
        let a = rng.int(na);
        let period = Mach::of(sol).period;
        let parts = all_parts(sol);
        Some(match k {
            0..=3 => {
                if period == 0 { return None; }
                let s = rng.int(period);
                match k { 0 => Edit::Del(a, s), 1 => Edit::Ins(a, s, *rng.pick(&alphabet(&sol.arms[a]))), 2 => { let mut abc = alphabet(&sol.arms[a]); abc.push(b'O'); Edit::Set(a, s, *rng.pick(&abc)) } _ => Edit::Swap(a, s) }
            }
            4 => Edit::Phase(a, if rng.chance(0.5) { 1 } else { -1 }),
            5 => { if period == 0 { return None; } Edit::Cut(rng.int(period) as i32) }
            6 => { if parts.is_empty() { return None; } Edit::PartMove(*rng.pick(&parts), rng.int(6)) }
            7 => { if parts.is_empty() { return None; } Edit::PartTurn(*rng.pick(&parts), if rng.chance(0.5) { 1 } else { -1 }) }
            8 => Edit::ArmMove(a, rng.int(6)),
            9 => Edit::ArmTurn(a, if rng.chance(0.5) { 1 } else { -1 }),
            10 => Edit::ArmLen(a, if rng.chance(0.5) { 1 } else { -1 }),
            11 => { let types: Vec<ArmType> = self.base.an.arm_types.iter().copied().filter(|t| *t != sol.arms[a].kind).collect(); if types.is_empty() { return None; } Edit::ArmKind(a, *rng.pick(&types)) }
            12 => Edit::ArmDrop(a),
            _ => { if sol.glyphs.is_empty() { return None; } Edit::GlyphDrop(rng.int(sol.glyphs.len())) }
        })
    }

    /// Cycles a candidate may take and still not be worse than `sum`.
    fn limit(sol: &Solution, sum: u32) -> u32 { (sum + 1).saturating_sub(solution_cost(sol)) }

    /// Destroy line `li` with `e` and repair it. Returns the Sum gained.
    fn attempt(&mut self, li: usize, e: Edit) -> u32 {
        let (sol0, sum0) = (self.lines[li].sol.clone(), self.lines[li].score.sum);
        let k = e.class();
        let Some(c) = apply(&sol0, e) else { return 0 };
        self.base.evals += 1;
        let r = run(&self.base.p, &c, Self::limit(&c, sum0));
        if let Some(sc) = r.score { return self.settle(li, &c, sc, sum0, k, None); }
        let mut cur = (c, r);
        for _ in 0..DEPTH {
            let mut cands = repairs(&cur.0, &cur.1, e.arm());
            if cands.len() > ROUND { for i in 0..ROUND { let j = i + self.base.rng.int(cands.len() - i); cands.swap(i, j); } cands.truncate(ROUND); }
            let mut best: Option<(Solution, Run)> = None;
            for f in cands {
                let Some(c2) = apply(&cur.0, f) else { continue };
                self.base.evals += 1;
                let r2 = run(&self.base.p, &c2, Self::limit(&c2, sum0));
                if let Some(sc) = r2.score {
                    let g = self.settle(li, &c2, sc, sum0, k, Some(f.class()));
                    if g > 0 { return g; }
                    continue;
                }
                if r2.at.is_some() && r2.progress() > best.as_ref().map_or(cur.1.progress(), |b| b.1.progress()) { best = Some((c2, r2)); }
            }
            match best { Some(b) => cur = b, None => break }
        }
        0
    }

    /// A candidate that works: an improvement replaces its line, an equal one sometimes does (a sideways step).
    fn settle(&mut self, li: usize, c: &Solution, sc: Score, sum0: u32, k: usize, mend: Option<usize>) -> u32 {
        if sc.sum > sum0 || !permitted(&self.base.p, c) { return 0; }
        if sc.sum == sum0 {
            if mend.is_none() && self.base.rng.chance(0.3) && self.seen.insert(machine_hash(c)) { self.lines[li] = Line { sol: c.clone(), score: sc }; self.neutral += 1; }
            return 0;
        }
        self.seen.insert(machine_hash(c));
        self.lines[li] = Line { sol: c.clone(), score: sc };
        let how = match mend { Some(m) => format!("repair: {} + {}", CLASSES[k], CLASSES[m]), None => format!("repair: {}", CLASSES[k]) };
        if self.base.record(c, sc, &how) { self.evo.seed(c); }
        self.lines.sort_by_key(|l| l.score.sum);
        if let Some(m) = mend { self.tot[k].2 += 1; self.mended[m] += 1; } else { self.tot[k].1 += 1; }
        sum0 - sc.sum
    }

    fn step(&mut self) {
        // the best line most of the time, any line sometimes
        let li = if self.base.rng.chance(0.7) { 0 } else { self.base.rng.int(self.lines.len()) };
        // gain per millisecond, against the best class, plus an exploration term on discounted tries
        let n: f64 = self.plays.iter().sum();
        let top = (0..N).map(|k| self.gain[k] / self.ms[k]).fold(1e-9, f64::max);
        let score = |k: usize| self.gain[k] / self.ms[k] / top + (2.0 * n.ln() / self.plays[k]).sqrt() * 0.2;
        let k = (0..N).max_by(|&a, &b| score(a).total_cmp(&score(b))).unwrap();
        let t0 = std::time::Instant::now();
        let sol = self.lines[li].sol.clone();
        let g = match self.sample(k, &sol) { Some(e) => self.attempt(li, e), None => 0 };
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        for x in 0..N { self.plays[x] *= 0.9995; self.gain[x] *= 0.9995; self.ms[x] *= 0.9995; }
        self.plays[k] += 1.0; self.gain[k] += g as f64; self.ms[k] += ms;
        self.tot[k].0 += 1; self.tot[k].3 += g as u64; self.tot[k].4 += ms;
        self.rate[0].0 += g as f64;
        self.won[0] += g as u64;
    }
}

impl Solver for Repair {
    fn iterate(&mut self, ms: f64) {
        let t0 = std::time::Instant::now();
        if !self.base.an.supported { account(&mut self.base, t0, ms); return; }
        let end = deadline(ms);
        for s in std::mem::take(&mut self.pending) {
            self.base.evals += 1;
            if let Some(sc) = evaluate(&self.base.p, &s, EvalOpts::stored()).score { if self.admit(&s, sc, "seed") { self.evo.seed(&s); } }
        }
        // Evolution builds machines only where there is none to start from; otherwise it gets a share by what it gains
        self.evo.own_seeds = self.lines.is_empty();
        let rate = |r: (f64, f64)| (r.0 + 0.05) / r.1;
        let share = if self.lines.is_empty() { 1.0 } else { (rate(self.rate[1]) / (rate(self.rate[0]) + rate(self.rate[1]))).clamp(0.15, 0.6) };
        let te = std::time::Instant::now();
        let before = self.base.best.as_ref().map(|b| b.score.sum);
        self.evo.iterate(ms * share);
        if let Some(b) = self.evo.base().best.clone().filter(|b| b.score.sum < self.evo_given) {
            self.evo_given = b.score.sum;
            self.admit(&b.sol, b.score, &format!("evolution: {}", b.how));
        }
        let g = match (before, self.base.best.as_ref().map(|b| b.score.sum)) { (Some(x), Some(y)) if y < x => (x - y) as f64, _ => 0.0 };
        self.won[1] += g as u64;
        for r in &mut self.rate { r.0 *= 0.99; r.1 *= 0.99; }
        self.rate[1].0 += g; self.rate[1].1 += te.elapsed().as_secs_f64() * 1e3;
        let ta = std::time::Instant::now();
        while !self.lines.is_empty() && std::time::Instant::now() < end { self.step(); }
        self.rate[0].1 += ta.elapsed().as_secs_f64() * 1e3;
        self.base.evals = self.base.evals.max(self.evo.base().evals);
        account(&mut self.base, t0, ms);
    }
    fn base(&self) -> &Base { &self.base }
    fn base_mut(&mut self) -> &mut Base { &mut self.base }
    fn seed(&mut self, sol: &Solution) { self.pending.push(sol.clone()); }
    fn adopt(&mut self, saved: &Saved) -> Option<(Solution, Score)> {
        let r = self.base.adopt(saved)?;
        self.pending.push(r.0.clone());
        Some(r)
    }
    fn progress(&self) -> serde_json::Value {
        let classes: serde_json::Map<String, serde_json::Value> = (0..N).filter(|&k| self.tot[k].0 > 0).map(|k| {
            let t = self.tot[k];
            (CLASSES[k].to_string(), serde_json::json!({ "tried": t.0, "improved": t.1, "improvedAfterRepair": t.2, "sumGained": t.3, "ms": t.4.round(), "mendedOthers": self.mended[k] }))
        }).collect();
        serde_json::json!({ "evals": self.base.evals, "lines": self.lines.len(), "sidewaysSteps": self.neutral, "forbidden": self.forbidden, "sumGainedBySearch": self.won[0], "sumGainedByEvolution": self.won[1], "classes": classes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solved() -> (Puzzle, Solution, Score) {
        let p = crate::gen::generate_puzzles(7, 24).into_iter().next().unwrap();
        let mut s = planner::Planner::new(&p, 1, planner::Version::V3);
        for _ in 0..200 { s.iterate(50.0); if s.base().best.is_some() { break; } }
        let b = s.base().best.clone().expect("planner solves the first generated puzzle");
        (p, b.sol, b.score)
    }

    #[test]
    fn run_agrees_with_evaluate() {
        let (p, sol, sc) = solved();
        assert_eq!(run(&p, &sol, 3000).score, Some(sc));
    }

    #[test]
    fn a_broken_machine_reports_where() {
        let (p, sol, _) = solved();
        // some single edit must break the machine with a place, and that place must give repair edits
        let m = Mach::of(&sol);
        let found = (0..m.period).any(|k| {
            let Some(c) = apply(&sol, Edit::Del(0, k)) else { return false };
            let r = run(&p, &c, 3000);
            r.score.is_none() && r.at.is_some() && !repairs(&c, &r, Some(0)).is_empty()
        });
        assert!(found);
    }

    #[test]
    fn never_reports_a_worse_or_broken_machine() {
        let (p, sol, sc) = solved();
        let mut r = Repair::new(&p, 3);
        r.seed(&sol);
        for _ in 0..40 { r.iterate(50.0); }
        let b = r.base().best.clone().unwrap();
        assert!(b.score.sum <= sc.sum);
        assert_eq!(evaluate(&p, &b.sol, EvalOpts::stored()).score, Some(b.score));
    }
}
