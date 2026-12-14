//! Search across architectures. Only fully replayed winners reach the race.
//! Damaged lineages get a separate bounded pool and can survive many slices.
use super::{
    foundry::retime::{machine_hash, permitted},
    repair::{self, Edit},
    *,
};
use crate::geom::Rng;
use rustc_hash::FxHashSet;
use std::collections::VecDeque;
mod finish;
pub mod invent;

const OPS: usize = 6;
const LABELS: [&str; OPS] = [
    "remove", "compress", "finite", "retime", "reroute", "regrip",
];
type Context = [f32; 9];

/// Online logistic reward model per operator. A trainer may carry these
/// weights across training puzzles. Standalone races start from zero.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Guide {
    weights: [Context; OPS],
    pub samples: u64,
}
impl Guide {
    fn predict(&self, k: usize, x: &Context) -> f32 {
        let z: f32 = self.weights[k].iter().zip(x).map(|(w, v)| w * v).sum();
        1. / (1. + (-z).exp())
    }
    fn learn(&mut self, k: usize, x: &Context, reward: f32) {
        let error = reward - self.predict(k, x);
        for (w, v) in self.weights[k].iter_mut().zip(x) {
            *w = (*w * 0.99995 + 0.08 * error * v).clamp(-8., 8.)
        }
        self.samples += 1;
    }
}
#[derive(Clone)]
struct Elite {
    sol: Solution,
    sc: Score,
}
#[derive(Clone)]
struct Damage {
    sol: Solution,
    fitness: f64,
    age: u32,
    cycle: usize,
    original: u32,
}

// Arm mix, track access, and station count describe distinct mechanisms.
// A lower Sum displaces only a machine in its own cell.
fn cell(s: &Solution) -> [usize; 5] {
    [
        s.arms.len(),
        s.arms.iter().filter(|a| a.kind.grips().len() > 1).count(),
        s.arms.iter().filter(|a| a.kind.piston()).count(),
        s.arms.iter().filter(|a| a.track.is_some()).count(),
        s.glyphs.len(),
    ]
}
fn context(s: &Solution, sc: Score, broken: bool) -> Context {
    let den = sc.sum.max(1) as f32;
    let n = s.arms.len().max(1) as f32;
    [
        1.,
        sc.cost as f32 / den,
        sc.cycles as f32 / den,
        sc.area as f32 / den,
        (n / 5.).min(1.),
        (s.glyphs.len() as f32 / 6.).min(1.),
        s.arms.iter().filter(|a| a.track.is_some()).count() as f32 / n,
        s.arms.iter().filter(|a| a.kind.grips().len() > 1).count() as f32 / n,
        broken as u8 as f32,
    ]
}

fn remove(s: &Solution, rng: &mut Rng) -> Option<Solution> {
    let mut edits = vec![];
    if s.arms.len() > 1 {
        edits.extend((0..s.arms.len()).map(Edit::ArmDrop))
    }
    edits.extend((0..s.glyphs.len()).map(Edit::GlyphDrop));
    let mut variants = vec![];
    for (i, a) in s.arms.iter().enumerate() {
        if !a.kind.wheel() && a.kind != ArmType::Arm1 {
            edits.push(Edit::ArmKind(i, ArmType::Arm1))
        }
        if let Some(t) = &a.track {
            for h in [t.hexes.first()?, t.hexes.last()?] {
                if h != &(a.u, a.v) {
                    variants.push((i, *h))
                }
            }
        }
    }
    let idx = rng.int(edits.len() + variants.len());
    if idx < edits.len() {
        return repair::apply(s, edits[idx]);
    }
    let (i, h) = *variants.get(idx - edits.len())?;
    let mut c = s.clone();
    let a = &mut c.arms[i];
    let tr = a.track.as_mut()?;
    tr.hexes.retain(|&x| x != h);
    if tr.hexes.len() < 2 {
        a.track = None
    }
    Some(c)
}
fn mutate(
    p: &Puzzle,
    s: &Solution,
    sc: Score,
    k: usize,
    fault: usize,
    rng: &mut Rng,
) -> Option<Solution> {
    if s.arms.is_empty() {
        return None;
    }
    let i = rng.int(s.arms.len());
    let a = &s.arms[i];
    let d = *rng.pick(&[-1, 1]);
    let edit = match k {
        0 => return remove(s, rng),
        1 | 2 => return finish::cut(p, s, sc, rng, k == 2),
        3 => {
            if rng.chance(0.35) {
                Edit::Phase(i, d)
            } else {
                let n = expand_tape(a).0.len();
                if n == 0 {
                    return None;
                }
                let pos = if fault > 0 && rng.chance(0.7) {
                    fault.saturating_sub(a.start.max(0) as usize + rng.int(4)) % n
                } else {
                    rng.int(n)
                };
                if rng.chance(0.5) {
                    Edit::Swap(i, pos)
                } else {
                    Edit::Set(i, pos, layout::rand_instr(rng, a))
                }
            }
        }
        4 => {
            let parts = layout::all_parts(s);
            if parts.is_empty() {
                return None;
            }
            let part = *rng.pick(&parts);
            if rng.chance(0.5) {
                Edit::PartTurn(part, d)
            } else {
                Edit::PartMove(part, rng.int(6))
            }
        }
        _ => match rng.int(4) {
            0 => Edit::ArmTurn(i, d),
            1 => Edit::ArmLen(i, d),
            2 => Edit::ArmMove(i, rng.int(6)),
            _ => Edit::ArmKind(i, *rng.pick(&ALL_ARMS)),
        },
    };
    repair::apply(s, edit)
}

#[derive(Default)]
pub struct Lab {
    elites: Vec<Elite>,
    damage: Vec<Damage>,
    shortcuts: VecDeque<Solution>,
    windows: VecDeque<Solution>,
    seen: FxHashSet<(u64, Vec<u8>)>,
    pub guide: Guide,
    pub tried: u64,
    pub gains: u64,
    counts: [u64; OPS],
    repaired: u64,
    reverse: u64,
    invented: u64,
    last: Option<u32>,
}
impl Lab {
    pub fn with_guide(guide: Guide) -> Self {
        Self {
            guide,
            ..Self::default()
        }
    }
    pub fn observe(&mut self, p: &Puzzle, s: &Solution, sc: Score) {
        if self.last == Some(sc.sum) {
            return;
        }
        self.last = Some(sc.sum);
        if !eligible(s, sc) {
            return;
        }
        self.store(s.clone(), sc);
        self.shortcuts = finish::shortcuts(p, s, sc);
        self.windows = finish::windows(s);
    }
    fn store(&mut self, sol: Solution, sc: Score) {
        let key = cell(&sol);
        if let Some(old) = self.elites.iter_mut().find(|e| cell(&e.sol) == key) {
            if sc.sum < old.sc.sum {
                *old = Elite { sol, sc }
            }
        } else if self.elites.len() < 48 {
            self.elites.push(Elite { sol, sc })
        }
    }
    fn choose(&self, x: &Context, rng: &mut Rng, broken: bool) -> usize {
        let ops: &[usize] = if broken {
            &[3, 4, 5]
        } else {
            &[0, 1, 2, 3, 4, 5]
        };
        if rng.chance(0.3) {
            return *rng.pick(ops);
        }
        let priority =
            |k: usize| self.guide.predict(k, x) + 0.4 / (1. + self.counts[k] as f32).sqrt();
        *ops.iter()
            .max_by(|&&a, &&b| priority(a).total_cmp(&priority(b)))
            .unwrap()
    }
    pub fn search(
        &mut self,
        p: &Puzzle,
        rng: &mut Rng,
        best: u32,
        end: Instant,
    ) -> Option<(Solution, Score)> {
        let can_invent = p.products.len() == 1
            && p.products[0].atoms.len() == 2
            && p.reagents.iter().any(|m| m.atoms.len() == 1);
        while Instant::now() < end {
            let mut training = None;
            let mut parent = None;
            let mut reversed = false;
            let mut invented = false;
            let candidate = if let Some(c) = self.shortcuts.pop_front() {
                reversed = true;
                Some(c)
            } else if let Some(c) = self.windows.pop_front() {
                Some(c)
            } else if can_invent && (self.elites.is_empty() || rng.chance(0.12)) {
                invented = true;
                invent::discover(p, rng)
            } else if self.elites.is_empty() {
                break;
            } else {
                let elite = &self.elites[rng.int(self.elites.len())];
                let (s, sc, fault) = if !self.damage.is_empty() && rng.chance(0.55) {
                    let idx = rng.int(self.damage.len());
                    self.damage[idx].age += 1;
                    let damaged = &self.damage[idx];
                    parent = Some(idx);
                    (
                        &damaged.sol,
                        Score {
                            sum: damaged.original,
                            cost: solution_cost(&damaged.sol),
                            cycles: 0,
                            area: 0,
                            instr: 0,
                        },
                        damaged.cycle,
                    )
                } else {
                    (&elite.sol, elite.sc, 0)
                };
                let x = context(s, sc, parent.is_some());
                let k = self.choose(&x, rng, parent.is_some());
                self.counts[k] += 1;
                training = Some((k, x, sc.sum));
                mutate(p, s, sc, k, fault, rng)
            };
            let Some(c) = candidate else { continue };
            if c.arms.iter().any(|a| a.tape.len() > 512 || a.start > 4096) {
                continue;
            }
            if !permitted(p, &c) {
                continue;
            }
            if self.seen.len() >= 8192 {
                self.seen.clear()
            }
            if !self.seen.insert((
                machine_hash(&c),
                c.arms.iter().map(|a| a.kind as u8).collect(),
            )) {
                continue;
            }
            self.tried += 1;
            if reversed {
                self.reverse += 1
            }
            if invented {
                self.invented += 1
            }
            let original = training.map_or(best, |v| v.2);
            let limit = original.min(1024);
            let ev = evaluate(
                p,
                &c,
                EvalOpts {
                    max_cycles: limit,
                    early_stop: limit.min(160),
                    ..Default::default()
                },
            );
            let mut reward = 0.;
            if let Some(sc) = ev.score {
                if parent.is_some() {
                    self.repaired += 1
                }
                reward = if sc.sum < original { 1. } else { 0.12 };
                if eligible(&c, sc) {
                    self.store(c.clone(), sc)
                }
                if sc.sum < best {
                    if let Some((k, x, _)) = training {
                        self.guide.learn(k, &x, 1.)
                    }
                    self.gains += 1;
                    return Some((c, sc));
                }
            } else if !ev.compile_error && (parent.is_some() || training.is_some_and(|t| t.0 == 0))
            {
                // Keep near misses alive. Favor simultaneous useful operations and
                // actual deliveries, never raw survival on a stalled machine.
                let f = cooperation(p, &c, ev.cycles);
                if let Some(j) = parent {
                    let old = &mut self.damage[j];
                    if f > old.fitness || (f == old.fitness && rng.chance(0.2)) {
                        reward = if f > old.fitness { 0.4 } else { 0. };
                        old.sol = c;
                        old.cycle = ev.cycles as usize;
                        old.fitness = f;
                    }
                } else if self.damage.len() < 12 {
                    self.damage.push(Damage {
                        sol: c,
                        cycle: ev.cycles as usize,
                        fitness: f,
                        age: 0,
                        original,
                    })
                }
            }
            if let Some((k, x, _)) = training {
                self.guide.learn(k, &x, reward)
            }
            self.damage.retain(|d| d.age < 2048);
        }
        None
    }
}
fn eligible(s: &Solution, sc: Score) -> bool {
    sc.cycles <= 512
        && (1..=8).contains(&s.arms.len())
        && s.arms
            .iter()
            .all(|a| a.tape.len() <= 512 && a.tape.is_ascii() && !a.tape.contains('B'))
}
fn cooperation(p: &Puzzle, s: &Solution, cycles: u32) -> f64 {
    let Ok(rt) = compile(p, s, CompileOpts::default()) else {
        return -1.;
    };
    let mut st = State::new(&rt, false, true);
    let mut score = 0.;
    let mut previous = 0;
    for _ in 0..cycles.min(64) {
        st.step(&rt, None);
        if st.err.is_some() {
            break;
        }
        let now = st.ev.unwrap().iter().sum::<u32>() + st.out_count.iter().sum::<u32>();
        let events = now - previous;
        previous = now;
        let holding = st
            .arms
            .iter()
            .filter(|a| a.held.iter().any(|&h| h != NO_ATOM))
            .count();
        score += events as f64 * (1. + 0.25 * (events > 1) as u8 as f64 + 0.1 * holding as f64);
    }
    1000. * st.out_count.iter().sum::<u32>() as f64 + score
}

pub struct Orbit11 {
    inner: orbit10::Orbit10,
    lab: Lab,
    rng: Rng,
}
impl Orbit11 {
    pub fn new(p: &Puzzle, seed: u32) -> Self {
        Self {
            inner: orbit10::Orbit10::new(p, seed),
            lab: Lab::default(),
            rng: Rng::new(seed ^ 0x75b1),
        }
    }
}
impl Solver for Orbit11 {
    fn base(&self) -> &Base {
        self.inner.base()
    }
    fn base_mut(&mut self) -> &mut Base {
        self.inner.base_mut()
    }
    fn seed(&mut self, s: &Solution) {
        let p = &self.inner.base().p;
        if permitted(p, s) {
            if let Some(sc) = evaluate(p, s, EvalOpts::default()).score {
                if eligible(s, sc) {
                    self.lab.store(s.clone(), sc)
                }
            }
        }
        self.inner.seed(s)
    }
    fn adopt(&mut self, s: &Saved) -> Option<(Solution, Score)> {
        self.inner.adopt(s)
    }
    fn iterate(&mut self, ms: f64) {
        if ms <= 0. {
            return;
        }
        let t = Instant::now();
        let elapsed = self.base().elapsed;
        let budget = if self.base().best.is_none()
            && self.base().p.products.len() == 1
            && self.base().p.products[0].atoms.len() == 2
            && self.base().p.reagents.iter().any(|m| m.atoms.len() == 1)
        {
            0.1
        } else if self
            .base()
            .best
            .as_ref()
            .is_some_and(|b| eligible(&b.sol, b.score))
        {
            0.12
        } else {
            0.
        };

        let end = t + std::time::Duration::from_secs_f64(ms * budget / 1000.);
        while Instant::now() < end {
            let base = self.inner.base();
            let best = if let Some(b) = &base.best {
                self.lab.observe(&base.p, &b.sol, b.score);
                b.score.sum
            } else {
                u32::MAX
            };
            let Some((s, sc)) = self.lab.search(&base.p, &mut self.rng, best, end) else {
                break;
            };
            self.inner.discovered(s, sc);
        }
        self.inner
            .iterate((ms - t.elapsed().as_secs_f64() * 1000.).max(0.));
        self.base_mut().elapsed = elapsed + t.elapsed().as_secs_f64() * 1000.;
    }
    fn progress(&self) -> serde_json::Value {
        let mut v = self.inner.progress();
        let l = &self.lab;
        v["discovery"] = serde_json::json!({"tried":l.tried,"improved":l.gains,"cells":l.elites.len(),"broken":l.damage.len(),"repaired":l.repaired,"reverse":l.reverse,"invented":l.invented,"operators":LABELS,"counts":l.counts,"labels":l.guide.samples});
        v["evals"] = (v["evals"].as_u64().unwrap_or_default() + l.tried).into();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solvers::orbit9::{arm, io};

    fn puzzle() -> Puzzle {
        let m = serde_json::json!({"atoms":[{"el":2,"u":0,"v":0}],"bonds":[]});
        serde_json::from_value(serde_json::json!({"reagents":[m],"products":[m]})).unwrap()
    }
    fn score(p: &Puzzle, s: &Solution) -> Option<Score> {
        evaluate(p, s, EvalOpts::stored()).score
    }
    #[test]
    fn shorter_end_and_shorter_loop_replay() {
        let p = puzzle();
        let s = Solution {
            arms: vec![arm(ArmType::Arm1, 0, 0, 0, "fOOard".into())],
            inputs: vec![io(0, 1, 0)],
            outputs: vec![io(0, 0, 1)],
            ..Default::default()
        };
        let sc = score(&p, &s).unwrap();
        let better = |c: &Solution| score(&p, c).is_some_and(|x| x.sum < sc.sum);
        assert!(finish::shortcuts(&p, &s, sc).iter().any(better));
        assert!(finish::windows(&s).iter().any(better));
        let mut lab = Lab::default();
        lab.observe(&p, &s, sc);
        let (c, x) = lab
            .search(
                &p,
                &mut Rng::new(1),
                sc.sum,
                Instant::now() + std::time::Duration::from_secs(1),
            )
            .unwrap();
        assert!(better(&c));
        assert_eq!(score(&p, &c).unwrap().sum, x.sum);
        assert!(lab.reverse > 0);
    }
    #[test]
    fn discovers_bond_from_one_or_two_sources() {
        for n in [1, 2] {
            let mut p = puzzle();
            if n == 2 {
                p.reagents.push(p.reagents[0].clone());
                p.reagents[1].atoms[0].el = 3;
            }
            p.products[0]=serde_json::from_value(serde_json::json!({"atoms":[{"el":2,"u":0,"v":0},{"el":n+1,"u":1,"v":0}],"bonds":[[0,1]]})).unwrap();
            let mut rng = Rng::new(99);
            assert!(
                (0..4000).any(|_| invent::discover(&p, &mut rng)
                    .is_some_and(|s| s.inputs.len() == n && score(&p, &s).is_some())),
                "{n} inputs"
            );
        }
    }
    #[test]
    fn guide_roundtrip() {
        let mut g = Guide::default();
        let x = [1.; 9];
        g.learn(0, &x, 1.);
        g.learn(1, &x, 0.);
        let h: Guide = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(h.samples, 2);
        assert!(h.predict(0, &x) > h.predict(1, &x));
    }
}
