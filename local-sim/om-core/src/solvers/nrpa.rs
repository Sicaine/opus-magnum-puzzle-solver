//! Monte Carlo: Nested Rollout Policy Adaptation (Rosin 2011). A playout builds a whole machine
//! decision by decision (arm, part placements, then one instruction per cycle, colliding moves
//! rejected) from a softmax policy; level L runs N level-(L-1) searches and adapts its policy toward
//! the best sequence so far. Iterative (explicit stack) so it can be time-sliced.

use super::layout::*;
use super::planner::{board_key, CycleCtx, Planner, Version};
use super::*;

#[derive(Clone)]
struct Res { score: f64, seq: Vec<Decision> }
struct Frame { pol: Policy, best: Res, i: usize }

pub struct Nrpa {
    pub base: Base,
    level: usize, n: usize, alpha: f64, max_depth: usize,
    /// v2: the policy keys on distance to the goal, not on time, so long programs share what they learn; tracks; v4 planner
    v2: bool,
    stack: Vec<Frame>,
    playouts: u64, solved_playouts: u64, runs: u64, warm_starts: u64,
    planner: Option<Planner>, planner_gave_up: bool, phase: &'static str,
}
fn neg() -> Res { Res { score: f64::NEG_INFINITY, seq: vec![] } }

impl Nrpa {
    pub fn new(p: &Puzzle, seed: u32, v2: bool) -> Nrpa {
        Nrpa { base: Base::new(p, seed), level: 3, n: 24, alpha: 1.0, max_depth: if v2 { 160 } else { 36 }, v2, stack: vec![], playouts: 0, solved_playouts: 0, runs: 0, warm_starts: 0, planner: None, planner_gave_up: false, phase: "searching" }
    }
    /// Where a step sits for the policy.
    fn slot(&self, ctx: &CycleCtx, st: &State, mask: u32, t: usize) -> usize { if self.v2 { ctx.heur(st, mask).round() as usize } else { t } }
    fn playout(&mut self, pol: &Policy) -> Res {
        self.playouts += 1;
        let mut seq = vec![];
        let Some(mut sol) = sample_hub_layout(&self.base.p, &self.base.an, &mut self.base.rng, Some(pol), Some(&mut seq), None, self.v2) else { return Res { score: -1e9, seq } };
        let Some(ctx) = CycleCtx::new(&self.base.p, &sol) else { return Res { score: -1e9, seq } };
        let mut st = ctx.s0.clone();
        let mut path = String::new();
        let mut min_h = ctx.heur(&st, 0);
        let mut seen_mask = 0u32;
        let mut mask = 0u32;
        for t in 0..self.max_depth {
            let g = st.arms[0].grabbing as u8;
            let at = self.slot(&ctx, &st, mask, t);
            let mut cands: Vec<(String, u8)> = ctx.acts(&st).into_iter().map(|a| (format!("S:{at}:{g}:{}", a as char), a)).collect();
            let mut next = None;
            while !cands.is_empty() {
                let (code, a) = choose(&cands, Some(pol), &mut self.base.rng, None, None);
                let n = ctx.apply(&st, a);
                if n.err.is_none() { seq.push(Decision { code, legal: cands.iter().map(|c| c.0.clone()).collect() }); path.push(a as char); next = Some(n); break; }
                cands.retain(|c| c.0 != code); // illegal (collision): reject and resample
            }
            let Some(n) = next else { break };
            st = n;
            mask = ctx.mask(&st);
            if mask == ctx.full && board_key(&st) == ctx.key0 {
                sol.arms[0].tape = path;
                let ev = self.base.eval(&sol);
                if let Some(sc) = ev.score { self.solved_playouts += 1; self.base.record(&sol, sc, "nrpa playout"); return Res { score: -(sc.sum as f64), seq }; }
                break;
            }
            seen_mask |= mask;
            let h = ctx.heur(&st, mask); if h < min_h { min_h = h; }
        }
        Res { score: -5000.0 + 400.0 * seen_mask.count_ones() as f64 - 40.0 * min_h, seq }
    }
    /// The decision sequence a playout would have made to build `sol` (for policy warm starts).
    fn seq_for(&mut self, sol: &Solution) -> Option<Vec<Decision>> {
        let tape_ok: &[u8] = if self.v2 { b"adqewsfrgt" } else { b"adqewsfr" };
        if sol.arms.len() != 1 || sol.arms[0].tape.bytes().any(|c| !tape_ok.contains(&c)) { return None; }
        let mut seq = vec![];
        let lay = sample_hub_layout(&self.base.p, &self.base.an, &mut self.base.rng, None, Some(&mut seq), Some(sol), self.v2)?;
        let ctx = CycleCtx::new(&self.base.p, &lay)?;
        let mut st = ctx.s0.clone();
        let mut mask = 0u32;
        for (t, c) in sol.arms[0].tape.bytes().enumerate() {
            let g = st.arms[0].grabbing as u8;
            let at = self.slot(&ctx, &st, mask, t);
            let legal = ctx.acts(&st);
            if !legal.contains(&c) { return None; }
            seq.push(Decision { code: format!("S:{at}:{g}:{}", c as char), legal: legal.iter().map(|&a| format!("S:{at}:{g}:{}", a as char)).collect() });
            st = ctx.apply(&st, c);
            mask = ctx.mask(&st);
            if st.err.is_some() { return None; }
        }
        Some(seq)
    }
    fn start_run(&mut self) {
        let mut pol = Policy::default();
        let mut seed = neg();
        if let Some(best) = self.base.best.clone() {
            if let Some(seq) = self.seq_for(&best.sol) {
                pol = adapt(&adapt(&pol, &seq, 1.0), &seq, 1.0);
                seed = Res { score: -(best.score.sum as f64), seq };
            }
        }
        self.phase = if seed.score.is_finite() { "searching around best" } else { "searching" };
        self.stack = vec![Frame { pol: pol.clone(), best: seed, i: 0 }];
        for _ in 1..self.level { self.stack.push(Frame { pol: pol.clone(), best: neg(), i: 0 }); }
        self.runs += 1;
    }
    fn work(&mut self) {
        if self.stack.is_empty() {
            // after a fruitless run, borrow a seed from an embedded planner (up to ~6 s, or 60 s in v2)
            if self.base.best.is_none() && self.runs >= 1 && !self.planner_gave_up {
                let seed = self.base.rng.int(1 << 30) as u32;
                let p = self.base.p.clone();
                let v = if self.v2 { Version::V4 } else { Version::V2 };
                let limit = if self.v2 { 60000.0 } else { 6000.0 };
                let pl = self.planner.get_or_insert_with(|| Planner::new(&p, seed, v));
                self.phase = "seeding";
                pl.iterate(20.0);
                if pl.base.best.is_none() && pl.base.elapsed < limit { return; }
                match pl.base.best.clone() { None => self.planner_gave_up = true, Some(b) => { self.base.record(&b.sol, b.score, "planner warm start"); self.warm_starts += 1; } }
            }
            self.start_run();
        }
        // one playout at the deepest level, then unwind finished frames
        let pol = self.stack.last().unwrap().pol.clone();
        let r = self.playout(&pol);
        let mut res = Some(r);
        while let Some(r) = res.take() {
            let n = self.n; let alpha = self.alpha;
            let Some(top) = self.stack.last_mut() else { break };
            if r.score >= top.best.score { top.best = r; }
            top.pol = adapt(&top.pol, &top.best.seq, alpha);
            top.i += 1;
            if top.i >= n {
                let done = self.stack.pop().unwrap();
                if self.stack.is_empty() { return; }
                res = Some(done.best);
            }
        }
        // refill child frames down to level 1 from the (adapted) parent policy
        while self.stack.len() < self.level {
            let pol = self.stack.last().unwrap().pol.clone();
            self.stack.push(Frame { pol, best: neg(), i: 0 });
        }
    }
}
impl Solver for Nrpa {
    fn iterate(&mut self, ms: f64) { crate::slice_loop!(self, ms, self.work()); }
    fn base(&self) -> &Base { &self.base }
    fn base_mut(&mut self) -> &mut Base { &mut self.base }
    fn progress(&self) -> serde_json::Value {
        serde_json::json!({ "evals": self.base.evals, "playouts": self.playouts, "solvedPlayouts": self.solved_playouts, "runs": self.runs, "level": self.level, "warmStarts": self.warm_starts, "phase": self.phase })
    }
}
