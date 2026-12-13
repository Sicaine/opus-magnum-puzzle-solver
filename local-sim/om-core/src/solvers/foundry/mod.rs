//! Foundry (docs/FOUNDRY.md): the final runner.
//!
//! - Construction (`pipeline@2`) builds machines for every chemistry, polymers included.
//! - Evolution v6 runs its own Planner and Width seeds alone for its first 4 s (or until it has a machine), since a
//!   construction machine in its archive cuts that search to a quarter of its time; then it gets every machine:
//!   construction, other runners', restored results and every retimed improvement. (Feeding construction only when it
//!   beat Evolution's own best, and two Evolutions with one unfed, both measured worse at 30 s on 20 puzzles.)
//! - Evolution retimes every structural candidate (split, regrip, keep hold, copy, seed) through a hook, so a machine
//!   whose new arms still take turns competes in its overlapped form. (Two Evolutions, one unfed, were tried: the
//!   split time made both worse at 30 s.)
//! - Every new best of any part is retimed once more, exactly, with a larger size cap (`retime`).
//!
//! Time goes to the parts by their recent gain per millisecond, with floors so that none starves.

pub mod retime;
pub mod topology;
pub mod compact;

use super::evo3::Evo3;
use super::pipeline::{self, Pipeline};
use super::*;
use rustc_hash::FxHashSet;
use std::collections::BTreeMap;

/// Machines waiting to be retimed: at most this many, the best kept.
const QUEUE: usize = 24;
/// Size caps: a queued machine is retimed once and may take a second or two; Evolution's hook runs often.
const QUEUE_OPS: usize = 20_000;
const QUEUE_CYCLES: u32 = 30_000;
const HOOK_OPS: usize = 3_000;
const HOOK_CYCLES: u32 = 2_000;

/// The parts that share the time.
const PARTS: [&str; 3] = ["construction", "evolution", "topology"];

pub struct Foundry {
    base: Base,
    build: Pipeline,
    evo: Evo3,
    /// (Sum, machine, where it came from), best first when taken
    queue: Vec<(u32, Solution, String)>,
    seen: FxHashSet<u64>,
    given: [u32; 2],
    /// discounted Sum gained and milliseconds spent, per part
    gain: [f64; 3],
    spent: [f64; 3],
    /// machines whose offloads were tried, and the counts (candidates, accepted, improved)
    topo_seen: FxHashSet<u64>,
    topo: (u32, u32, u32),
    /// compactions: (candidates, accepted, improved)
    compact: (u32, u32, u32),
    /// wall milliseconds per activity: construction, evolution, topology, retime queue (not discounted)
    total_ms: [f64; 4],
    /// time the parts had before the first machine (coverage phase, not counted against the shares)
    build_ms0: f64,
    evo_ms0: f64,
    retimed: u32,
    improved: u32,
    rejected: u32,
    forbidden: u32,
    skips: BTreeMap<&'static str, u32>,
    last: Option<(usize, usize, usize, usize)>, // (ops, edges, period before, after)
    held: Vec<Solution>,
}

/// Evolution's own seed search runs alone this long, unless it finds a machine sooner.
const OWN_SEEDS_MS: f64 = 4000.0;

impl Foundry {
    pub fn new(p: &Puzzle, seed: u32) -> Foundry {
        let mut base = Base::new(p, seed);
        // polymers are supported by construction; Evolution works on whatever construction builds
        // where no loop can balance the elements, the finite analysis: waste may pile on the board, and bonds may come
        // from reagents kept whole. Elsewhere the usual one, whose recipes close their loops
        let usual = pipeline::analysis(p);
        base.an = if usual.supported { usual } else { pipeline::analysis_finite(p) };
        let mut build = Pipeline::with_analysis(p, seed ^ 0x51ed_270b, 12, base.an.clone());
        // every other layout without free hexes between stations: shorter rides
        build.tight = true;
        // stations and buffers under the assembly area, lazy parking, waste kept on some attempts
        build.near = true;
        build.supply = true;
        build.retime = Some(retimed_full);
        let mut evo = Evo3::new(p, seed ^ 0x9e37_79b9, 6);
        evo.base_mut().an = base.an.clone();
        evo.retime = Some(retimed_best);
        evo.seed_boost = true;
        Foundry { base, build, evo, queue: vec![], seen: FxHashSet::default(), given: [u32::MAX; 2], gain: [1.0; 3], spent: [1.0; 3], topo_seen: FxHashSet::default(), topo: (0, 0, 0), compact: (0, 0, 0), total_ms: [0.0; 4], build_ms0: 0.0, evo_ms0: 0.0, retimed: 0, improved: 0, rejected: 0, forbidden: 0, skips: BTreeMap::new(), last: None, held: vec![] }
    }

    pub(super) fn guide_orbit(&mut self) {
        self.build.guide = true;
    }

    /// Compact solutions are local simulator winners. Feed them immediately,
    /// even while external construction seeds would still be held.
    pub(super) fn compact_seed(&mut self, best: &Best) {
        self.orbit_seed(&best.sol, best.score, &format!("Orbit v5 compact: {}", best.how));
    }

    pub(super) fn orbit_seed(&mut self, sol: &Solution, score: Score, how: &str) {
        if !retime::permitted(&self.base.p, sol) { return; }
        self.base.record(sol, score, how);
        self.evo.seed(sol);
        self.enqueue(sol.clone(), score.sum, "compact");
    }

    /// Keep a machine if the puzzle allows its parts and instructions and it beats the best.
    fn offer(&mut self, sol: &Solution, score: Score, how: &str) -> bool {
        if !retime::permitted(&self.base.p, sol) { self.forbidden += 1; return false; }
        self.base.record(sol, score, how)
    }

    /// Hand a machine to Evolution, or hold it while Evolution's own seed search still has its time.
    fn feed(&mut self, sol: &Solution) {
        if self.evo.base().best.is_some() || self.base.elapsed >= OWN_SEEDS_MS { self.evo.seed(sol); } else { self.held.push(sol.clone()); }
    }
    fn release(&mut self) {
        if self.held.is_empty() || !(self.evo.base().best.is_some() || self.base.elapsed >= OWN_SEEDS_MS) { return; }
        for s in std::mem::take(&mut self.held) { self.evo.seed(&s); }
    }

    fn enqueue(&mut self, sol: Solution, sum: u32, from: &str) {
        if !self.seen.insert(retime::machine_hash(&sol)) { return; }
        self.queue.push((sum, sol, from.to_string()));
        self.queue.sort_by_key(|q| q.0);
        self.queue.truncate(QUEUE);
    }

    fn part(&mut self, i: usize) -> &mut dyn Solver {
        if i == 0 { &mut self.build } else { &mut self.evo }
    }

    /// New bests of the parts: recorded, queued for retiming, construction's handed to Evolution. Returns the Sum gained.
    fn collect(&mut self) -> f64 {
        let before = self.base.best.as_ref().map(|b| b.score.sum);
        for i in 0..2 {
            let Some(b) = self.part(i).base().best.clone().filter(|b| b.score.sum < self.given[i]) else { continue };
            self.given[i] = b.score.sum;
            self.offer(&b.sol, b.score, &format!("{}: {}", PARTS[i], b.how));
            if i == 0 { self.feed(&b.sol); }
            self.enqueue(b.sol, b.score.sum, PARTS[i]);
        }
        let after = self.base.best.as_ref().map(|b| b.score.sum);
        match (before, after) { (Some(x), Some(y)) if y < x => (x - y) as f64, (None, Some(_)) => 1.0, _ => 0.0 }
    }

    /// Retime the best queued machine. Returns the Sum gained.
    fn retime_one(&mut self) -> f64 {
        if self.queue.is_empty() { return 0.0; }
        let (sum0, sol, from) = self.queue.remove(0);
        let before = self.base.best.as_ref().map_or(u32::MAX, |b| b.score.sum);
        self.retimed += 1;
        let r = match retime::retime(&self.base.p, &sol, QUEUE_OPS, QUEUE_CYCLES) {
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
            self.feed(&s);
            self.seen.insert(retime::machine_hash(&s));
        }
        let after = self.base.best.as_ref().map_or(u32::MAX, |b| b.score.sum);
        if after < before { (before - after) as f64 } else { 0.0 }
    }

    /// G: offload carries of the best machine not tried yet to new arms; every accepted candidate is retimed. The
    /// best accepted one goes to Evolution even when it is not better yet (a stepping stone with one more arm).
    fn topology(&mut self, ms: f64) -> f64 {
        let end = deadline(ms);
        let Some(best) = self.base.best.clone() else { return 0.0 };
        let before = best.score.sum;
        let mut src = vec![best.sol];
        if let Some(e) = self.evo.base().best.as_ref() { src.push(e.sol.clone()); }
        for sol in src {
            if std::time::Instant::now() >= end { break; }
            if !self.topo_seen.insert(retime::machine_hash(&sol)) { continue; }
            // compaction first: empty stretches of track cut out, the timing kept, then retimed
            for c in compact::compactions(&self.base.p, &sol) {
                if std::time::Instant::now() >= end { break; }
                self.compact.0 += 1;
                self.base.evals += 1;
                let Some(sc) = evaluate(&self.base.p, &c, EvalOpts::stored()).score else { continue };
                self.compact.1 += 1;
                if self.offer(&c, sc, "compacted: an empty stretch of track cut out") { self.compact.2 += 1; }
                self.feed(&c);
                self.enqueue(c, sc.sum, "compacted");
            }
            let cands = topology::offloads(&self.base.p, &self.base.an, &sol);
            let mut stone: Option<(Solution, Score)> = None;
            for c in cands {
                if std::time::Instant::now() >= end { break; }
                self.topo.0 += 1;
                self.base.evals += 1;
                let Some(sc) = evaluate(&self.base.p, &c, EvalOpts::stored()).score else { continue };
                self.topo.1 += 1;
                let (s, sc) = match retimed_best(&self.base.p, &c) { Some((s, r)) if r.sum < sc.sum => (s, r), _ => (c, sc) };
                if self.offer(&s, sc, "topology: a carry offloaded to a new arm, retimed") { self.topo.2 += 1; }
                if stone.as_ref().map_or(true, |x| sc.sum < x.1.sum) { stone = Some((s, sc)); }
            }
            if let Some((s, _)) = stone { self.feed(&s); }
        }
        let after = self.base.best.as_ref().map_or(before, |b| b.score.sum);
        (before - after.min(before)) as f64
    }

    /// Run part `i` for `ms`, then book its time and gain (discounted, so the shares follow recent progress).
    fn run(&mut self, i: usize, ms: f64) {
        if ms < 0.5 { return; }
        let t = std::time::Instant::now();
        let g0 = if i == 2 { self.topology(ms) } else { self.part(i).iterate(ms); 0.0 };
        let g = self.collect() + g0;
        self.total_ms[i] += t.elapsed().as_secs_f64() * 1e3;
        self.spent[i] = self.spent[i] * 0.97 + t.elapsed().as_secs_f64() * 1e3;
        self.gain[i] = self.gain[i] * 0.97 + g;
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
/// The same with the large caps, for machines construction has just built (one call per built machine).
pub fn retimed_full(p: &Puzzle, sol: &Solution) -> Option<(Solution, Score)> { retimed_caps(p, sol, QUEUE_OPS, QUEUE_CYCLES) }
fn retimed_best_inner(p: &Puzzle, sol: &Solution) -> Option<(Solution, Score)> { retimed_caps(p, sol, HOOK_OPS, HOOK_CYCLES) }
fn retimed_caps(p: &Puzzle, sol: &Solution, ops: usize, cycles: u32) -> Option<(Solution, Score)> {
    let r = retime::retime(p, sol, ops, cycles).ok()?;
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
        let end = deadline(ms);
        // retiming is exact and cheap next to search: queued machines first
        // retiming is exact and cheap next to search: queued machines first
        let tq = std::time::Instant::now();
        while !self.queue.is_empty() && std::time::Instant::now() < end { self.retime_one(); }
        self.total_ms[3] += tq.elapsed().as_secs_f64() * 1e3;
        let left = (end.saturating_duration_since(std::time::Instant::now())).as_secs_f64() * 1e3;
        if self.base.best.is_none() {
            // coverage first: construction and Evolution's seed engines until any machine exists
            self.run(0, left * 0.6);
            self.run(1, left * 0.4);
            self.build_ms0 = self.total_ms[0];
            self.evo_ms0 = self.total_ms[1];
        } else {
            // construction keeps 15 % (as in `pipeline@3`), 40 % while it gains clearly faster per ms; topology runs
            // when its best machines are new to it, 10 % to 30 % of the slice by its gain
            let rate = |i: usize, s: &Self| (s.gain[i] + 0.1) / s.spent[i];
            // where construction's best machine is far behind (small puzzles, which search solves better), it gets 5 %
            let behind = match (self.build.base().best.as_ref(), self.base.best.as_ref()) { (Some(b), Some(o)) => b.score.sum as f64 > 1.3 * o.score.sum as f64, _ => false };
            let fb = if behind { 0.05 } else { (rate(0, self) / (rate(0, self) + rate(1, self))).clamp(0.15, 0.6) };
            let fresh = |s: &Self, sol: Option<&Solution>| sol.map_or(false, |x| !s.topo_seen.contains(&retime::machine_hash(x)));
            let todo = fresh(self, self.base.best.as_ref().map(|b| &b.sol)) || fresh(self, self.evo.base().best.as_ref().map(|b| &b.sol));
            let ft = if !todo { 0.0 } else if rate(2, self) > rate(1, self) { 0.3 } else { 0.1 };
            self.run(2, left * ft);
            // one construction attempt can take seconds, far over its slice: it runs only while the time it has really
            // had is under its share, so the shares hold in wall time
            let had = self.total_ms[0] - self.build_ms0;
            let all = had + self.total_ms[1] - self.evo_ms0;
            if had <= fb * all { self.run(0, left * fb * (1.0 - ft)); }
            self.run(1, left * (1.0 - fb) * (1.0 - ft));
        }
        self.release();
        self.base.evals = self.base.evals.max(self.build.base().evals + self.evo.base().evals);
        account(&mut self.base, t0, ms);
    }
    fn base(&self) -> &Base { &self.base }
    fn base_mut(&mut self) -> &mut Base { &mut self.base }
    fn seed(&mut self, sol: &Solution) {
        if let Some(sc) = evaluate(&self.base.p, sol, EvalOpts::stored()).score {
            self.offer(sol, sc, "seed from another runner");
            self.feed(sol);
            self.enqueue(sol.clone(), sc.sum, "another runner's");
        }
    }
    fn adopt(&mut self, saved: &Saved) -> Option<(Solution, Score)> {
        let r = self.base.adopt(saved)?;
        self.feed(&r.0);
        self.enqueue(r.0.clone(), r.1.sum, "restored");
        Some(r)
    }
    fn progress(&self) -> serde_json::Value {
        let calls = HOOK_CALLS.load(std::sync::atomic::Ordering::Relaxed);
        let us = HOOK_US.load(std::sync::atomic::Ordering::Relaxed);
        serde_json::json!({
            "evals": self.base.evals,
            "retime": { "tried": self.retimed, "improved": self.improved, "rejectedBySimulator": self.rejected, "skipped": self.skips, "queued": self.queue.len(), "last": self.last.map(|l| serde_json::json!({"ops": l.0, "edges": l.1, "periodBefore": l.2, "periodAfter": l.3})) },
            "hook": { "calls": calls, "msPerCall": us as f64 / 1e3 / calls.max(1) as f64 },
            "forbiddenParts": self.forbidden,
            "msSpent": { "construction": self.total_ms[0] as u64, "evolution": self.total_ms[1] as u64, "topology": self.total_ms[2] as u64, "retimeQueue": self.total_ms[3] as u64 },
            "compaction": { "candidates": self.compact.0, "accepted": self.compact.1, "improved": self.compact.2 },
            "topology": { "candidates": self.topo.0, "accepted": self.topo.1, "improved": self.topo.2, "machinesTried": self.topo_seen.len() },
            "gainPerMs": PARTS.iter().enumerate().map(|(i, n)| (n.to_string(), serde_json::json!(self.gain[i] / self.spent[i]))).collect::<serde_json::Map<_, _>>(),
            "best": self.base.best.as_ref().map(|b| b.how.clone()),
            "construction": self.build.progress(),
            "evolution": self.evo.progress(),
        })
    }
}
