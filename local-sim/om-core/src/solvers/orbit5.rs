//! Compact construction and factory planning share an incumbent, a retiming
//! queue and the same evolutionary archive. Learned scores allocate work,
//! never decide whether a machine is valid.
use super::{
    foundry::{retime::permitted, Foundry},
    orbit::Orbit,
    *,
};

pub struct Orbit5 {
    factory: Foundry,
    compact: Option<Orbit>,
    prior: f64,
    sent: u32,
    compact_ms: f64,
    total_ms: f64,
}
impl Orbit5 {
    pub(super) fn accept_refinement(&mut self, sol: Solution, score: Score) {
        self.factory.orbit_seed(&sol, score, "Orbit v6 joint refinement");
    }
    pub fn new(p: &Puzzle, seed: u32) -> Self {
        let mut factory = Foundry::new(p, seed);
        factory.guide_orbit();
        let an = &factory.base().an;
        let compact =
            (an.supported && crate::analyze_cached(p).supported).then(|| Orbit::extended(p, seed));
        let prior = if compact.is_some() {
            guide::compact(p, an) as f64
        } else {
            0.
        };
        Self {
            factory,
            compact,
            prior,
            sent: u32::MAX,
            compact_ms: 0.,
            total_ms: 0.,
        }
    }
}
impl Solver for Orbit5 {
    fn iterate(&mut self, ms: f64) {
        let start = Instant::now();
        let budget = ms.max(0.);
        let prev = self.factory.base().elapsed;
        if let Some(compact) = &mut self.compact {
            // Give each strategy an opening even with a poor prediction. Charge
            // overruns against future slices and ease off once compact has a winner.
            let share = if self.sent < u32::MAX {
                0.24 + 0.46 * self.prior
            } else {
                0.12 + 0.67 * self.prior
            };
            let target = ((self.total_ms + budget) * share - self.compact_ms).min(budget * 0.8);
            if target > 0.25 {
                compact.iterate(target);
                if let Some(best) = compact
                    .base()
                    .best
                    .as_ref()
                    .filter(|b| b.score.sum < self.sent)
                {
                    self.sent = best.score.sum;
                    self.factory.compact_seed(best);
                }
                self.compact_ms += start.elapsed().as_secs_f64() * 1000.;
            }
        }
        let left = budget - start.elapsed().as_secs_f64() * 1000.;
        if left > 0. || self.compact.is_none() {
            self.factory.iterate(left.max(0.));
        }
        let actual = start.elapsed().as_secs_f64() * 1000.;
        self.total_ms += actual;
        if self.factory.base().an.supported {
            self.factory.base_mut().elapsed = prev + actual;
        }
    }
    fn base(&self) -> &Base {
        self.factory.base()
    }
    fn base_mut(&mut self) -> &mut Base {
        self.factory.base_mut()
    }
    fn seed(&mut self, sol: &Solution) {
        if permitted(&self.base().p, sol) {
            self.factory.seed(sol)
        }
    }
    fn adopt(&mut self, s: &Saved) -> Option<(Solution, Score)> {
        if !permitted(&self.base().p, &s.best.sol) {
            return None;
        }
        self.factory.adopt(s)
    }
    fn progress(&self) -> serde_json::Value {
        let mut p = self.factory.progress();
        p["compactPrior"] = self.prior.into();
        p["compactMs"] = self.compact_ms.into();
        p["compact"] = self
            .compact
            .as_ref()
            .map(|s| s.progress())
            .unwrap_or_default();
        p["evals"] =
            (self.base().evals + self.compact.as_ref().map_or(0, |s| s.base().evals)).into();
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standalone_projection_has_a_compact_two_arm_loop() {
        let p = &crate::gen::generate_puzzles(7, 24)[2];
        let mut b = Base::new(p, 12345);
        let mut asm = assembly::Assembly::extended(&b, 12345).unwrap();
        for _ in 0..1024 {
            asm.probe(&mut b);
            if b.best.is_some() {
                break;
            }
        }
        let best = b.best.unwrap();
        assert_eq!(best.sol.arms.len(), 2);
        let mut runner = Orbit5::new(p, 1);
        runner.seed(&best.sol);
        runner.iterate(10.);
        let winner = runner.base().best.as_ref().unwrap();
        assert!(winner.score.sum <= best.score.sum);
        assert_eq!(
            evaluate(p, &winner.sol, EvalOpts::stored()).score,
            Some(winner.score)
        );
        assert!(runner.progress()["compactPrior"]
            .as_f64()
            .unwrap()
            .is_finite());
    }

    #[test]
    fn factory_handles_multiple_outputs() {
        let (p, _) =
            crate::files::leaderboard_puzzles(include_str!("../../../../src/leaderboard.json"))
                .into_iter()
                .find(|(p, _)| p.name == "Alcohol Separation")
                .unwrap();
        assert!(p.products.len() > 1);
        let mut runner = Orbit5::new(&p, 12345);
        for _ in 0..20 {
            runner.iterate(20.);
            if runner.base().best.is_some() {
                break;
            }
        }
        let best = runner.base().best.as_ref().unwrap();
        assert_eq!(best.sol.outputs.len(), p.products.len());
        assert!(permitted(&p, &best.sol));
        assert_eq!(
            evaluate(&p, &best.sol, EvalOpts::stored()).score,
            Some(best.score)
        );
    }
}
