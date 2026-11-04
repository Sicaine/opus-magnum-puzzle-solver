//! Hybrid: planner seeds, then neighbourhood descent on the best and a GA (Evolution v1 machinery)
//! seeded from the planner's pool; the planner keeps producing new seeds.

use super::evo::{Evo, EvoOpts, Polisher};
use super::planner::{Planner, Version};
use super::*;
use std::time::{Duration, Instant};

pub struct Hybrid {
    pub base: Base,
    planner: Planner,
    evo: Option<Evo>,
    polisher: Polisher,
    polished: rustc_hash::FxHashSet<String>,
    injected: rustc_hash::FxHashSet<String>,
    phase: &'static str,
}
impl Hybrid {
    pub fn new(p: &Puzzle, seed: u32) -> Hybrid {
        Hybrid { base: Base::new(p, seed), planner: Planner::new(p, seed ^ 0x5bd1_e995, Version::V2), evo: None, polisher: Polisher::new(), polished: Default::default(), injected: Default::default(), phase: "planning" }
    }
    fn sync(&mut self) {
        let cands: Vec<Best> = [self.planner.base.best.clone(), self.evo.as_ref().and_then(|e| e.base.best.clone())].into_iter().flatten().collect();
        for b in cands { let how = if b.how == "planner" { "planner seed" } else { "evolved polish" }; self.base.record(&b.sol, b.score, how); }
    }
    fn slice(&mut self, ms: f64) {
        let t0 = Instant::now();
        let end = t0 + Duration::from_secs_f64(ms / 1000.0);
        if self.planner.base.best.is_none() || (self.planner.pool.len() < 3 && self.base.elapsed < 4000.0) {
            self.planner.iterate(ms); self.sync(); return;
        }
        if self.evo.is_none() {
            let seed = self.base.rng.int(1 << 30) as u32;
            let seeds: Vec<(Solution, Score)> = self.planner.pool.iter().take(8).cloned().collect();
            let mut e = Evo::new(&self.base.p, seed, EvoOpts { v2: false, pop_size: 40, seeds, tag: "polish" });
            e.reseed = self.planner.pool.iter().take(8).cloned().collect();
            self.evo = Some(e);
            self.phase = "polishing";
        }
        // 1) descent on the current best (or the next unpolished pool entry)
        if self.polisher.done {
            let cands: Vec<(Solution, Score)> = self.base.best.iter().map(|b| (b.sol.clone(), b.score)).chain(self.planner.pool.iter().cloned()).collect();
            for (s, sc) in cands {
                let k = format!("{}:{}", sc.sum, serde_json::to_string(&s).unwrap_or_default());
                if self.polished.insert(k) { self.polisher.reset(&self.base.p, &self.base.an, &s, sc); break; }
            }
        }
        if !self.polisher.done {
            let pe = Instant::now() + Duration::from_secs_f64(ms * 0.4 / 1000.0);
            if let Some((s, sc)) = self.polisher.run(&self.base.p, &self.base.an, pe) {
                self.base.record(&s, sc, "descent");
                if let Some(e) = self.evo.as_mut() { if e.inited { e.inject(&s); } }
            }
        }
        // 2) keep planning for new seeds, 3) GA recombination
        let left = end.saturating_duration_since(Instant::now()).as_secs_f64() * 1000.0;
        self.planner.iterate((left * 0.3).max(3.0));
        let pool: Vec<(Solution, Score)> = self.planner.pool.iter().take(4).cloned().collect();
        if let Some(e) = self.evo.as_mut() {
            e.reseed = self.planner.pool.iter().take(8).cloned().collect();
            for (s, sc) in pool {
                let k = format!("{}:{}", sc.sum, serde_json::to_string(&s).unwrap_or_default());
                if e.inited && self.injected.insert(k) { e.inject(&s); }
            }
            let left = end.saturating_duration_since(Instant::now()).as_secs_f64() * 1000.0;
            e.iterate(left.max(3.0));
        }
        self.sync();
    }
}
impl Solver for Hybrid {
    fn iterate(&mut self, ms: f64) {
        let t0 = Instant::now();
        if self.base.an.supported { self.slice(ms); }
        account(&mut self.base, t0, ms);
    }
    fn base(&self) -> &Base { &self.base }
    fn base_mut(&mut self) -> &mut Base { &mut self.base }
    fn adopt(&mut self, saved: &Saved) -> Option<(Solution, Score)> {
        let r = self.base.adopt(saved)?;
        let _ = self.planner.adopt(&Saved { best: Best { sol: r.0.clone(), score: r.1, at: 0.0, how: "restored".into() }, history: vec![], elapsed: 0.0 });
        Some(r)
    }
    fn progress(&self) -> serde_json::Value {
        let ev = self.evo.as_ref().map_or(0, |e| e.base.evals);
        serde_json::json!({ "phase": self.phase, "evals": self.planner.base.evals + ev + self.polisher.evals, "plans": self.planner.progress()["plans"], "layouts": self.planner.progress()["layouts"], "generations": ev / 40, "descents": self.polisher.improvements })
    }
}
