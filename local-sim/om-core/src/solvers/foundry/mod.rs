//! Foundry (docs/FOUNDRY.md): the final runner. Construction (`pipeline@2`) and Evolution v6 (with its own Planner
//! and Width seeds) supply working machines; every new machine from them, from other runners and from restored
//! results is retimed exactly (`retime`), and every retimed improvement goes back to Evolution, whose splits and
//! regrips change the structure, to be retimed again. The best of all of it is this runner's result.

pub mod retime;

use super::evo3::Evo3;
use super::pipeline::{self, Pipeline};
use super::*;
use rustc_hash::FxHashSet;
use std::collections::BTreeMap;

/// Machines waiting to be retimed: at most this many, the best kept.
const QUEUE: usize = 24;
/// Size caps: a queued machine is retimed once and may take a second or two; Evolution's hook runs often.
const QUEUE_OPS: usize = 20_000;
const HOOK_OPS: usize = 3_000;

pub struct Foundry {
    base: Base,
    build: Pipeline,
    evo: Evo3,
    /// (Sum, machine, where it came from), best first when taken
    queue: Vec<(u32, Solution, &'static str)>,
    seen: FxHashSet<u64>,
    given_build: u32,
    given_evo: u32,
    /// discounted gain per millisecond of each stage: build, evolution, retime
    gain: [f64; 3],
    spent: [f64; 3],
    retimed: u32,
    improved: u32,
    rejected: u32,
    forbidden: u32,
    skips: BTreeMap<&'static str, u32>,
    last: Option<(usize, usize, usize, usize)>, // (ops, edges, period before, after)
    /// Machines for Evolution, held back while its own Planner and Width seeds still get all of its time
    held: Vec<Solution>,
}

/// Evolution searches its own seeds alone this long, unless it finds a machine sooner: a construction machine in its
/// archive would cut that search to a quarter of its time, and on small puzzles those seeds are the better start.
const OWN_SEEDS_MS: f64 = 4000.0;

impl Foundry {
    pub fn new(p: &Puzzle, seed: u32) -> Foundry {
        let mut base = Base::new(p, seed);
        // polymers are supported by construction; Evolution works on whatever construction builds
        base.an = pipeline::analysis(p);
        let build = Pipeline::new(p, seed ^ 0x51ed_270b, 12);
        let mut evo = Evo3::new(p, seed ^ 0x9e37_79b9, 6);
        evo.base_mut().an = base.an.clone();
        evo.retime = Some(retimed_best);
        Foundry { base, build, evo, queue: vec![], seen: FxHashSet::default(), given_build: u32::MAX, given_evo: u32::MAX, gain: [1.0; 3], spent: [1.0; 3], retimed: 0, improved: 0, rejected: 0, forbidden: 0, skips: BTreeMap::new(), last: None, held: vec![] }
    }

    /// Keep a machine if the puzzle allows its parts and instructions and it beats the best.
    fn offer(&mut self, sol: &Solution, score: Score, how: &str) -> bool {
        if !retime::permitted(&self.base.p, sol) { self.forbidden += 1; return false; }
        self.base.record(sol, score, how)
    }

    /// Hand a machine to Evolution, or hold it until Evolution's own seed search has had its time.
    fn give(&mut self, sol: Solution) {
        if self.evo.base().best.is_some() || self.base.elapsed >= OWN_SEEDS_MS { self.evo.seed(&sol); } else { self.held.push(sol); }
    }
    fn release(&mut self) {
        if self.held.is_empty() || !(self.evo.base().best.is_some() || self.base.elapsed >= OWN_SEEDS_MS) { return; }
        for s in std::mem::take(&mut self.held) { self.evo.seed(&s); }
    }

    fn enqueue(&mut self, sol: Solution, sum: u32, from: &'static str) {
        if !self.seen.insert(retime::machine_hash(&sol)) { return; }
        self.queue.push((sum, sol, from));
        self.queue.sort_by_key(|q| q.0);
        self.queue.truncate(QUEUE);
    }

    /// New bests of the embedded engines: recorded, handed across, queued for retiming.
    fn collect(&mut self) -> f64 {
        let before = self.base.best.as_ref().map_or(f64::INFINITY, |b| b.score.sum as f64);
        if let Some(b) = self.build.base().best.clone().filter(|b| b.score.sum < self.given_build) {
            self.given_build = b.score.sum;
            self.offer(&b.sol, b.score, &format!("construction: {}", b.how));
            self.give(b.sol.clone());
            self.enqueue(b.sol, b.score.sum, "construction");
        }
        if let Some(b) = self.evo.base().best.clone().filter(|b| b.score.sum < self.given_evo) {
            self.given_evo = b.score.sum;
            self.offer(&b.sol, b.score, &format!("evolution: {}", b.how));
            self.enqueue(b.sol, b.score.sum, "evolution");
        }
        let after = self.base.best.as_ref().map_or(f64::INFINITY, |b| b.score.sum as f64);
        if before.is_finite() && after < before { before - after } else if !before.is_finite() && after.is_finite() { 1.0 } else { 0.0 }
    }

    /// Retime the best queued machine; true if there was one.
    fn retime_one(&mut self) -> f64 {
        if self.queue.is_empty() { return 0.0; }
        let (sum0, sol, from) = self.queue.remove(0);
        let before = self.base.best.as_ref().map_or(u32::MAX, |b| b.score.sum);
        self.retimed += 1;
        let r = match retime::retime(&self.base.p, &sol, QUEUE_OPS) {
            Ok(r) => r,
            Err(e) => { *self.skips.entry(e.name()).or_default() += 1; return 0.0; }
        };
        let mut best: Option<(Solution, Score, usize)> = None;
        for (pp, s) in r.sols {
            self.base.evals += 1;
            match evaluate(&self.base.p, &s, EvalOpts::stored()).score {
                Some(sc) if best.as_ref().map_or(true, |b| sc.sum < b.1.sum) => best = Some((s, sc, pp)),
                Some(_) => {}
                None => self.rejected += 1,
            }
        }
        let Some((s, sc, pp)) = best else { return 0.0 };
        self.last = Some((r.ops, r.edges, r.period0, pp));
        if sc.sum < sum0 {
            self.improved += 1;
            self.offer(&s, sc, &format!("retimed {from} machine: period {} -> {pp}", r.period0));
            // structure changes on the tighter machine, then retimed again
            self.give(s.clone());
            self.seen.insert(retime::machine_hash(&s));
        }
        let after = self.base.best.as_ref().map_or(u32::MAX, |b| b.score.sum);
        if after < before { (before - after) as f64 } else { 0.0 }
    }
}

/// Calls and microseconds of Evolution's retime hook, over all puzzles (progress only).
static HOOK_CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static HOOK_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The best retimed version of a machine that the simulator accepts and the puzzle permits (Evolution's hook).
fn retimed_best(p: &Puzzle, sol: &Solution) -> Option<(Solution, Score)> {
    let t = std::time::Instant::now();
    let out = retimed_best_inner(p, sol);
    HOOK_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    HOOK_US.fetch_add(t.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    out
}
fn retimed_best_inner(p: &Puzzle, sol: &Solution) -> Option<(Solution, Score)> {
    let r = retime::retime(p, sol, HOOK_OPS).ok()?;
    let mut best: Option<(Solution, Score)> = None;
    for (_, s) in r.sols {
        if !retime::permitted(p, &s) { continue; }
        if let Some(sc) = evaluate(p, &s, EvalOpts::stored()).score { if best.as_ref().map_or(true, |b| sc.sum < b.1.sum) { best = Some((s, sc)); } }
    }
    best
}

impl Solver for Foundry {
    fn iterate(&mut self, ms: f64) {
        let t0 = std::time::Instant::now();
        if !self.base.an.supported { account(&mut self.base, t0, ms); return; }
        if self.base.best.is_none() {
            // coverage first: construction and Evolution's own seed engines until any machine exists
            let t = std::time::Instant::now();
            self.build.iterate(ms * 0.6);
            self.evo.iterate(ms * 0.4);
            let g = self.collect();
            self.spent[0] += t.elapsed().as_secs_f64() * 1e3;
            self.gain[0] += g;
        } else {
            // retiming is cheap and exact: every queued machine first, then the stages by recent gain per ms
            let end = deadline(ms);
            while !self.queue.is_empty() && std::time::Instant::now() < end {
                let t = std::time::Instant::now();
                let g = self.retime_one();
                self.spent[2] += t.elapsed().as_secs_f64() * 1e3;
                self.gain[2] = self.gain[2] * 0.9 + g;
            }
            let left = (end - std::time::Instant::now().min(end)).as_secs_f64() * 1e3;
            if left > 1.0 {
                // construction keeps 15 % (as in `pipeline@3`), more while it is still the one that gains
                let rate = |i: usize, s: &Self| (s.gain[i] + 0.1) / s.spent[i];
                let fb = if rate(0, self) > 2.0 * rate(1, self) { 0.4 } else { 0.15 };
                let t = std::time::Instant::now();
                self.build.iterate(left * fb);
                let g = self.collect();
                self.spent[0] = self.spent[0] * 0.95 + t.elapsed().as_secs_f64() * 1e3;
                self.gain[0] = self.gain[0] * 0.95 + g;
                let t = std::time::Instant::now();
                self.evo.iterate(left * (1.0 - fb));
                let g = self.collect();
                self.spent[1] = self.spent[1] * 0.95 + t.elapsed().as_secs_f64() * 1e3;
                self.gain[1] = self.gain[1] * 0.95 + g;
            }
        }
        self.release();
        self.base.evals = self.base.evals.max(self.build.base().evals + self.evo.base().evals);
        account(&mut self.base, t0, ms);
    }
    fn base(&self) -> &Base { &self.base }
    fn base_mut(&mut self) -> &mut Base { &mut self.base }
    fn seed(&mut self, sol: &Solution) {
        self.give(sol.clone());
        if let Some(sc) = evaluate(&self.base.p, sol, EvalOpts::stored()).score {
            self.offer(sol, sc, "seed from another runner");
            self.enqueue(sol.clone(), sc.sum, "another runner's");
        }
    }
    fn adopt(&mut self, saved: &Saved) -> Option<(Solution, Score)> {
        let r = self.base.adopt(saved)?;
        self.give(r.0.clone());
        self.enqueue(r.0.clone(), r.1.sum, "restored");
        Some(r)
    }
    fn progress(&self) -> serde_json::Value {
        serde_json::json!({
            "evals": self.base.evals,
            "retime": { "tried": self.retimed, "improved": self.improved, "rejectedBySimulator": self.rejected, "skipped": self.skips, "queued": self.queue.len(), "last": self.last.map(|l| serde_json::json!({"ops": l.0, "edges": l.1, "periodBefore": l.2, "periodAfter": l.3})) },
            "forbiddenParts": self.forbidden,
            "hook": { "calls": HOOK_CALLS.load(std::sync::atomic::Ordering::Relaxed), "msPerCall": HOOK_US.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e3 / HOOK_CALLS.load(std::sync::atomic::Ordering::Relaxed).max(1) as f64 },
            "stageGainPerMs": { "construction": self.gain[0] / self.spent[0], "evolution": self.gain[1] / self.spent[1], "retime": self.gain[2] / self.spent[2] },
            "construction": self.build.progress(),
            "evolution": self.evo.progress(),
        })
    }
}
