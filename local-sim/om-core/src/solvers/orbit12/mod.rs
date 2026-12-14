use super::{foundry::retime::permitted, *};
pub mod explore;
pub mod radial;
use crate::geom::Rng;
use std::time::Duration;

/// Common search front end. Evolution retains its working archive and
/// bandit, while Orbit retains its own construction and repair portfolio.
pub struct Search {
    core: Box<dyn Solver>,
    generator: evo::Evo,
    explore: explore::Explore,
    lab: Option<orbit11::Lab>,
    rng: Rng,
    started: bool,
    initial: Option<Solution>,
    radial: bool,
    feed_ticks: u32,
    pipeline: Option<pipeline::Pipeline>,
    pipeline_evals: u64,
}
impl Search {
    pub fn new(p: &Puzzle, seed: u32, evolution: bool) -> Self {
        // Checking the two-ring programme is much cheaper than starting
        // all general planners. Keep a working archive for this case.
        let initial = if !evolution && p.products.len() == 1 && p.products[0].atoms.len() == 19 {
            radial::board(p)
        } else {
            None
        };
        let core: Box<dyn Solver> = if evolution || initial.is_some() {
            Box::new(evo3::Evo3::new(p, seed, 6))
        } else {
            Box::new(orbit11::Orbit11::new(p, seed))
        };
        Self {
            core,
            generator: evo::Evo::new(p, seed ^ 0xcfab, evo::EvoOpts::v2()),
            explore: explore::Explore::new(seed ^ 0x3681),
            lab: evolution.then(orbit11::Lab::default),
            rng: Rng::new(seed ^ 0x1471),
            started: false,
            initial,
            radial: false,
            feed_ticks: 0,
            pipeline: if evolution
                && p.products.iter().any(|m| m.atoms.len() >= 5)
                && pipeline::analysis(p).supported
            {
                Some(pipeline::Pipeline::new(p, seed, 12))
            } else {
                None
            },
            pipeline_evals: 0,
        }
    }
    fn accept(&mut self, s: Solution, sc: Score, tag: &str) {
        if self.core.base_mut().record(&s, sc, tag) {
            self.core.seed(&s);
        }
    }
    fn start(&mut self) {
        let p = &self.core.base().p;
        let mut candidate = self.initial.take().or_else(|| radial::board(p));
        self.radial = candidate.is_some();
        if let Some(s) = &candidate {
            // Conditional on this station's single four-tick supply arm.
            let product = &p.products[0];
            self.feed_ticks = 4 * if s.arms.iter().any(|a| a.kind.wheel()) {
                product.atoms.iter().filter(|a| is_metal(a.el)).count()
            } else {
                product.bonds.len()
            } as u32;
        }
        if self.lab.is_some() && candidate.is_none() {
            candidate = orbit10::Stations::board(p).or_else(|| orbit9::Lines::board(p));
        }
        if let Some(s) = candidate {
            if permitted(p, &s) {
                if let Some(sc) = evaluate(p, &s, EvalOpts::stored()).score {
                    self.accept(
                        s,
                        sc,
                        if self.radial {
                            "radial assembly"
                        } else {
                            "production seed"
                        },
                    );
                }
            }
        }
        self.started = true;
    }
}
impl Solver for Search {
    fn base(&self) -> &Base {
        self.core.base()
    }
    fn base_mut(&mut self) -> &mut Base {
        self.core.base_mut()
    }
    fn seed(&mut self, s: &Solution) {
        let p = &self.core.base().p;
        if !permitted(p, s) {
            return;
        }
        // The capacity shortcut can bypass the portfolio's foreign-seed
        // queue. Incorporate valid incoming scores before that decision.
        if self.initial.is_some() || self.radial || self.lab.is_some() {
            if let Some(sc) = evaluate(p, s, EvalOpts::stored()).score {
                self.core.base_mut().record(s, sc, "verified external seed");
            }
        }
        self.core.seed(s)
    }
    fn adopt(&mut self, s: &Saved) -> Option<(Solution, Score)> {
        if !permitted(&self.core.base().p, &s.best.sol) {
            return None;
        }
        self.core.adopt(s)
    }
    fn iterate(&mut self, ms: f64) {
        if ms <= 0. || !ms.is_finite() {
            return;
        }
        let start = Instant::now();
        let elapsed = self.base().elapsed;
        if !self.started {
            self.start()
        }
        let b = self.core.base();
        let long = b.best.as_ref().is_some_and(|b| b.score.cycles > 512);
        let saturated = self.lab.is_none()
            && self.feed_ticks > 0
            && b.best
                .as_ref()
                .is_some_and(|x| x.score.cycles <= b.target.saturating_mul(self.feed_ticks + 2));
        let fraction = if saturated {
            1.0
        } else if long {
            0.20
        } else if self.lab.is_some() {
            0.16
        } else if b.best.is_none() {
            0.06
        } else {
            0.035
        };
        let until = |f: f64| start + Duration::from_secs_f64(ms * f / 1000.);
        if let Some(lab) = self.lab.as_mut() {
            if let Some(best) = &b.best {
                lab.observe(&b.p, &best.sol, best.score);
                if let Some((s, sc)) =
                    lab.search(&b.p, &mut self.rng, best.score.sum, until(fraction * 0.45))
                {
                    self.accept(s, sc, "evolved repair")
                }
            }
        }
        let b = self.core.base();
        if !b.p.production && !b.p.products.is_empty() && (b.an.supported || b.best.is_some()) {
            if let Some((s, sc)) =
                self.explore
                    .search(&b.p, &mut self.generator, b.best.as_ref(), until(fraction))
            {
                self.accept(s, sc, "behaviour archive")
            }
        }
        if self.core.base().best.is_none() {
            if let Some(pipe) = self.pipeline.as_mut() {
                let before = pipe.base().evals;
                // A polymer build can contain hundreds of route searches.
                // Yield within that build instead of monopolising a race worker.
                // Large discrete products often need more than a slice
                // for a single valid parent. Bound even the first attempt.
                let allowance = if pipe.base().elapsed == 0. {
                    1000.
                } else {
                    (ms * 4.).clamp(100., 500.)
                };
                pipe.stop_at = Some(deadline(allowance));
                pipe.iterate(ms * 0.25);
                self.pipeline_evals += pipe.base().evals - before;
                if let Some(b) = pipe.base().best.clone() {
                    if permitted(&self.core.base().p, &b.sol) {
                        self.accept(b.sol, b.score, "pipeline seed");
                    }
                }
            }
        }
        let left = ms - start.elapsed().as_secs_f64() * 1000.;
        if left > 0. && !saturated {
            self.core.iterate(left)
        }
        self.base_mut().elapsed = elapsed + start.elapsed().as_secs_f64() * 1000.;
    }
    fn progress(&self) -> serde_json::Value {
        let mut p = self.core.progress();
        let x = &self.explore;
        let extra = self.pipeline_evals + x.trials + self.lab.as_ref().map_or(0, |l| l.tried);
        p["evals"] = (p["evals"].as_u64().unwrap_or_default() + extra).into();
        p["exploration"] = serde_json::json!({"radial":self.radial,"feedTicks":self.feed_ticks,"trials":x.trials,"cells":x.cells(),"bridges":x.bridges,"crosses":x.crosses,"cuts":x.cuts,"gains":x.gains});
        p
    }
}
