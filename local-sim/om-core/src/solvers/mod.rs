//! Solvers (port of `src/solvers.js`): Planner v1-v3, Evolution v1-v2, Hybrid, Monte Carlo (NRPA),
//! plus the Rust-only Width solver and Evolution v3 (not in the browser version).
//! Every solver is a resumable state machine: `iterate(ms)` does a slice of work, so a scheduler can
//! time-share any number of (solver, puzzle) jobs over a pool of threads.

pub mod layout;
pub mod planner;
pub mod evo;
pub mod evo3;
pub mod nrpa;
pub mod hybrid;
pub mod width;
pub mod pipeline;
pub mod foundry;
pub mod repair;
pub mod orbit;
pub mod orbit5;
pub mod orbit6;
mod orbit7;
mod orbit8;
pub mod orbit9;
pub mod orbit10;
pub mod orbit11;
pub mod orbit12;
pub mod techniques;
pub mod guide;
pub mod assembly;

use crate::chem::*;
use crate::sim::*;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Best { pub sol: Solution, pub score: Score, pub at: f64, pub how: String }
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct HistPoint { pub t: f64, pub sum: u32 }

/// A saved result handed back to a solver (from disk or from another worker).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Saved { pub best: Best, #[serde(default)] pub history: Vec<HistPoint>, #[serde(default)] pub elapsed: f64 }

pub trait Solver: Send {
    /// Work for about `ms` milliseconds.
    fn iterate(&mut self, ms: f64);
    fn base(&self) -> &Base;
    fn base_mut(&mut self) -> &mut Base;
    fn progress(&self) -> serde_json::Value;
    /// Continue from a saved result (re-checked against this simulator).
    fn adopt(&mut self, saved: &Saved) -> Option<(Solution, Score)> { self.base_mut().adopt(saved) }
    /// A working machine from another solver to build on; solvers that cannot use one ignore it.
    fn seed(&mut self, _sol: &Solution) {}
}

/// Bookkeeping shared by every solver.
pub struct Base {
    pub p: Puzzle,
    pub an: Analysis,
    pub rng: crate::geom::Rng,
    pub best: Option<Best>,
    pub history: Vec<HistPoint>,
    pub elapsed: f64,
    pub evals: u64,
    pub target: u32,
}
impl Base {
    pub fn new(p: &Puzzle, seed: u32) -> Base {
        Base { an: crate::analyze_cached(p), p: p.clone(), rng: crate::geom::Rng::new(seed), best: None, history: vec![], elapsed: 0.0, evals: 0, target: 6 * p.output_scale.max(1) }
    }
    pub fn record(&mut self, sol: &Solution, score: Score, how: &str) -> bool {
        if self.best.as_ref().map_or(false, |b| b.score.sum <= score.sum) { return false; }
        self.best = Some(Best { sol: sol.clone(), score, at: self.elapsed, how: how.into() });
        self.history.push(HistPoint { t: self.elapsed, sum: score.sum });
        true
    }
    pub fn eval(&mut self, sol: &Solution) -> EvalResult { self.evals += 1; evaluate(&self.p, sol, EvalOpts::default()) }
    pub fn adopt(&mut self, saved: &Saved) -> Option<(Solution, Score)> {
        if saved.elapsed > self.elapsed { self.elapsed = saved.elapsed; }
        if self.history.is_empty() { self.history = saved.history.clone(); }
        self.evals += 1;
        let ev = evaluate(&self.p, &saved.best.sol, EvalOpts::stored());
        let score = ev.score?;
        if self.best.as_ref().map_or(true, |b| score.sum < b.score.sum) {
            self.best = Some(Best { sol: saved.best.sol.clone(), score, at: saved.best.at, how: format!("{} (restored)", saved.best.how) });
            if self.history.last().map_or(true, |h| h.sum != score.sum) { self.history.push(HistPoint { t: self.elapsed, sum: score.sum }); }
        }
        Some((saved.best.sol.clone(), score))
    }
}

/// End of a work slice of `ms` milliseconds.
pub fn deadline(ms: f64) -> Instant { Instant::now() + std::time::Duration::from_secs_f64(ms.max(0.0) / 1000.0) }
/// Add the time a slice took to the solver's search time (unsupported puzzles count the full slice).
pub fn account(base: &mut Base, t0: Instant, ms: f64) {
    base.elapsed += if base.an.supported { t0.elapsed().as_secs_f64() * 1000.0 } else { ms };
}
/// The standard slice loop: call `work` until the deadline passes (at least once).
#[macro_export]
macro_rules! slice_loop {
    ($self:ident, $ms:expr, $work:expr) => {{
        let t0 = std::time::Instant::now();
        let end = $crate::solvers::deadline($ms);
        if $self.base.an.supported { loop { $work; if std::time::Instant::now() >= end { break; } } }
        $crate::solvers::account(&mut $self.base, t0, $ms);
    }};
}

/// Solver registry: keys like the web page ("planner@3", "evolution@3", "hybrid@1", "nrpa@1", "width@1").
pub const RUNNERS: &[(&str, &str)] = &[
    ("orbit@1", "Orbit: pickup macros and symmetry-aware cycle closure"),
    ("orbit@2", "Orbit v2: shorter probes, replay pruning and gripper substitution"),
    ("orbit@3", "Orbit v3: place the final output at a completed molecule and replay"),
    ("orbit@4", "Orbit v4: parallel assembly with a carrier and feeder arms"),
    ("orbit@5", "Orbit v5: learned compact and factory planning with exact retiming"),
    ("orbit@6", "Orbit v6: joint gripper selection, return paths and handoff timing"),
    ("orbit@7", "Orbit v7: contract tracks, move stations and rewrite every crossing"),
    ("orbit@8", "Orbit v8: start at pickup, trim rails and shorten arm journeys"),
    ("orbit@9", "Orbit v9: phased feeders, shared stations and overlapping deliveries"),
    ("orbit@10", "Orbit v10: shared stations, preserved fragments and parallel lines"),
    ("orbit@11", "Orbit v11: invention, reverse delivery and architecture search"),
    ("orbit@12", "Orbit v12: radial assembly and evolving partial machines"),
    ("planner@1", "Planner v1: uniform random hub layouts + A* over cyclic programs"),
    ("planner@2", "Planner v2: learned hub layouts + A*"),
    ("planner@3", "Planner v3: v2 + tracks (up to three rings of stations), deeper search"),
    ("planner@4", "Planner v4: v3 + serialized width search in stages on spine layouts, for long programs"),
    ("evolution@1", "Evolution v1: genetic algorithm from scratch"),
    ("evolution@2", "Evolution v2: islands, route tapes, tracks, reaction-progress fitness, memetic polish"),
    ("evolution@3", "Evolution v3: quality-diversity archive of working machines, arm-splitting duplication, period tightening"),
    ("evolution@4", "Evolution v4: v3 + swaps a one-gripper arm for a multi-gripper arm to drop its empty walks"),
    ("evolution@5", "Evolution v5: v4 + machines from every runner as seeds, turned copies of a machine feeding one output"),
    ("evolution@6", "Evolution v6: v5 + removes hand-offs, neutral walks, stops splitting at the input rate limit"),
    ("evolution@7", "Evolution v7: partial assemblies, transport bonds and motion crossover"),
    ("hybrid@1", "Hybrid: planner seeds -> neighbourhood descent + GA polish"),
    ("nrpa@1", "Monte Carlo: nested rollout policy adaptation, planner warm start"),
    ("nrpa@2", "Monte Carlo v2: policy keyed on distance to the goal, 160 steps, tracks, Planner v4 warm start"),
    ("width@1", "Width: best-first width search over recipe landmarks, spine layouts, multi-arm pipelining"),
    ("width@2", "Width v2: v1 + mixed arm kinds with hex hubs, up to 5 arms, spare stations"),
    ("pipeline@1", "Pipeline: builds a machine by construction, one atom at a time, on one piston arm and a long track"),
    ("pipeline@2", "Pipeline v2: v1 + a piston per stretch of track, handing atoms along like a relay"),
    ("pipeline@3", "Pipeline v3: v2 + Evolution on every new best machine, which overlaps the arms; also polymers"),
    ("foundry@1", "Foundry: construction and Evolution v6 for machines, every machine retimed exactly to its shortest period"),
    ("repair@1", "Repair: starts from working machines, breaks one piece and mends it where the simulator reports the failure; Evolution v6 inside"),
];
pub fn make_solver(key: &str, p: &Puzzle, seed: u32) -> Option<Box<dyn Solver>> {
    Some(match key {
        "orbit@8" => Box::new(orbit6::Orbit6::routed(p, seed)),
        "orbit@9" => Box::new(orbit9::Orbit9::new(p, seed)),
        "orbit@10" => Box::new(orbit10::Orbit10::new(p, seed)),
        "orbit@11" => Box::new(orbit11::Orbit11::new(p, seed)),
        "orbit@12" => Box::new(orbit12::Search::new(p,seed,false)),
        "evolution@7" => Box::new(orbit12::Search::new(p,seed,true)),
        "orbit@7" => Box::new(orbit6::Orbit6::extended(p, seed)),
        "orbit@6" => Box::new(orbit6::Orbit6::new(p, seed)),
        "orbit@5" => Box::new(orbit5::Orbit5::new(p, seed)),
        "orbit@1" => Box::new(orbit::Orbit::new(p, seed)),
        "orbit@2" => Box::new(orbit::Orbit::optimized(p, seed)),
        "orbit@3" => Box::new(orbit::Orbit::adaptive(p, seed)),
        "orbit@4" => Box::new(orbit::Orbit::multi(p, seed)),
        "planner@1" => Box::new(planner::Planner::new(p, seed, planner::Version::V1)),
        "planner@2" => Box::new(planner::Planner::new(p, seed, planner::Version::V2)),
        "planner@3" | "planner" => Box::new(planner::Planner::new(p, seed, planner::Version::V3)),
        "planner@4" => Box::new(planner::Planner::new(p, seed, planner::Version::V4)),
        "evolution@1" => Box::new(evo::Evo::new(p, seed, evo::EvoOpts::v1())),
        "evolution@2" => Box::new(evo::Evo::new(p, seed, evo::EvoOpts::v2())),
        "evolution@3" | "evolution" => Box::new(evo3::Evo3::new(p, seed, 3)),
        "evolution@4" => Box::new(evo3::Evo3::new(p, seed, 4)),
        "evolution@5" => Box::new(evo3::Evo3::new(p, seed, 5)),
        "evolution@6" => Box::new(evo3::Evo3::new(p, seed, 6)),
        "hybrid@1" | "hybrid" => Box::new(hybrid::Hybrid::new(p, seed)),
        "nrpa@1" | "nrpa" => Box::new(nrpa::Nrpa::new(p, seed, false)),
        "nrpa@2" => Box::new(nrpa::Nrpa::new(p, seed, true)),
        "width@1" | "width" => Box::new(width::Width::new(p, seed, false)),
        "width@2" => Box::new(width::Width::new(p, seed, true)),
        "pipeline@1" | "pipeline" => Box::new(pipeline::Pipeline::new(p, seed, 0)),
        "pipeline@2" => Box::new(pipeline::Pipeline::new(p, seed, 12)),
        "pipeline@3" => Box::new(pipeline::Squeezed::new(p, seed, 12)),
        "foundry@1" | "foundry" => Box::new(foundry::Foundry::new(p, seed)),
        "repair@1" | "repair" => Box::new(repair::Repair::new(p, seed)),
        // construction alone with Foundry's layout options, to measure them (not in the lineup)
        "pipeline@near" => { let mut b = pipeline::Pipeline::new(p, seed, 12); b.near = true; b.tight = true; Box::new(b) }
        "pipeline@supply" => { let mut b = pipeline::Pipeline::new(p, seed, 12); b.near = true; b.tight = true; b.supply = true; b.retime = Some(foundry::retimed_full); Box::new(b) }
        "pipeline@low" => { let mut b = pipeline::Pipeline::new(p, seed, 12); b.near = true; b.tight = true; b.supply = true; b.force = 1; b.retime = Some(foundry::retimed_full); Box::new(b) }
        "pipeline@feeder" => { let mut b = pipeline::Pipeline::new(p, seed, 12); b.near = true; b.tight = true; b.supply = true; b.force = 2; b.retime = Some(foundry::retimed_full); Box::new(b) }
        "pipeline@both" => { let mut b = pipeline::Pipeline::new(p, seed, 12); b.near = true; b.tight = true; b.supply = true; b.force = 3; b.retime = Some(foundry::retimed_full); Box::new(b) }
        "pipeline@nearrt" => { let mut b = pipeline::Pipeline::new(p, seed, 12); b.near = true; b.tight = true; b.retime = Some(foundry::retimed_full); Box::new(b) }
        _ => return None,
    })
}

// ---------------------------------------------------------------- learned policies (NRPA-style softmax over decision codes)
pub type Policy = rustc_hash::FxHashMap<String, f64>;
#[derive(Clone, Debug)]
pub struct Decision { pub code: String, pub legal: Vec<String> }
pub fn choose<T: Clone>(cands: &[(String, T)], pol: Option<&Policy>, rng: &mut crate::geom::Rng, seq: Option<&mut Vec<Decision>>, want: Option<&str>) -> (String, T) {
    let mut k = None;
    if let Some(w) = want { k = cands.iter().position(|c| c.0 == w); }
    let k = k.unwrap_or_else(|| {
        let w: Vec<f64> = cands.iter().map(|c| pol.and_then(|p| p.get(&c.0)).copied().unwrap_or(0.0).exp()).collect();
        let z: f64 = w.iter().sum();
        let mut r = rng.next_f64() * z;
        let mut k = 0;
        while k < cands.len() - 1 { r -= w[k]; if r < 0.0 { break; } k += 1; }
        k
    });
    if let Some(seq) = seq { seq.push(Decision { code: cands[k].0.clone(), legal: cands.iter().map(|c| c.0.clone()).collect() }); }
    cands[k].clone()
}
pub fn adapt(pol: &Policy, seq: &[Decision], alpha: f64) -> Policy {
    let mut next = pol.clone();
    for d in seq {
        let z: f64 = d.legal.iter().map(|c| pol.get(c).copied().unwrap_or(0.0).exp()).sum();
        *next.entry(d.code.clone()).or_insert(0.0) += alpha;
        for c in &d.legal { let p = pol.get(c).copied().unwrap_or(0.0).exp() / z; *next.entry(c.clone()).or_insert(0.0) -= alpha * p; }
    }
    next
}
