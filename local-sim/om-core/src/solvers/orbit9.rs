//! Small production lines. Enumerate roles before scheduling them. Each price
//! gets a turn even when a cheaper machine already works.
use super::{foundry::retime::permitted, *};
use std::collections::VecDeque;
use ArmType::*;

const GRIPS: [ArmType; 4] = [Arm6, Arm2, Arm3, Arm1];
pub(super) fn arm(kind: ArmType, u: i32, v: i32, rot: i32, tape: String) -> ArmPart {
    ArmPart {
        kind,
        u,
        v,
        rot,
        len: 1,
        start: 0,
        tape,
        track: None,
    }
}
pub(super) fn io(idx: usize, u: i32, v: i32) -> IoPart {
    IoPart { idx, u, v, rot: 0 }
}
fn station(kind: GlyphType, u: i32, v: i32) -> GlyphPart {
    GlyphPart { kind, u, v, rot: 0 }
}

// A stroke keeps the molecule until all turns and pivots are complete.
pub(super) fn stroke(turn: i32, pivot: i32, return_home: bool) -> String {
    let mut s = format!(
        "f{}{}r",
        orbit::turn(turn, 6),
        if pivot < 0 { "e" } else { "q" }.repeat(pivot.unsigned_abs() as usize)
    );
    if return_home {
        s += &orbit::turn(-turn, 6)
    }
    s
}
#[derive(Default)]
pub struct Lines {
    bins: [VecDeque<Solution>; 5],
    cursor: usize,
    tried: [u64; 5],
    best: [Option<u32>; 5],
    rotations: Vec<Vec<Cell>>,
    incumbent: Option<u32>,
    edits: VecDeque<Solution>,
    joint: u64,
}
impl Lines {
    fn push(&mut self, s: Solution) {
        let cost = solution_cost(&s);
        if (50..=90).contains(&cost) {
            self.bins[((cost - 50) / 10) as usize].push_back(s)
        }
    }
    pub fn new(p: &Puzzle) -> Self {
        let mut q = Self::default();
        let [product] = p.products.as_slice() else {
            return q;
        };
        if p.output_scale > 8 {
            return q;
        }
        let inputs = |el| {
            p.reagents
                .iter()
                .enumerate()
                .filter_map(move |(i, m)| (m.atoms.len() == 1 && m.atoms[0].el == el).then_some(i))
        };
        if let [a] = product.atoms.as_slice() {
            if is_metal(a.el) {
                if let Some(qs) = inputs(QS).next() {
                    for el in a.el + 1..=12 {
                        if let Some(src) = inputs(el).next() {
                            q.project(src, qs, (el - a.el) as usize)
                        }
                    }
                }
            }
        } else if (2..=5).contains(&product.atoms.len()) {
            for el in AIR..=WATER {
                if !product.atoms.iter().all(|a| a.el == SALT || a.el == el) {
                    continue;
                }
                let ids: Vec<_> = inputs(el).take(3).collect();
                if ids.len() >= 2 {
                    q.rotations = (0..6).map(|k| place_molecule(product, 0, 0, k)).collect();
                    q.bond(
                        &ids,
                        product.atoms.len(),
                        product.atoms.iter().any(|a| a.el == SALT),
                        6 * p.output_scale.max(1) as usize,
                    );
                }
            }
        }
        q
    }
    fn project(&mut self, src: usize, qs: usize, n: usize) {
        // One arm can move a pair between three disjoint sectors of its
        // ring. One promotion per pass, no separate feeder required.
        if n == 1 {
            for turn in [-2, 2] {
                let port = |idx, dir: i32| {
                    let (u, v) = crate::geom::DIRS[dir.rem_euclid(6) as usize];
                    io(idx, u, v + 1)
                };
                self.push(Solution {
                    arms: vec![arm(Arm6, 0, 1, 0, stroke(turn, 0, false))],
                    inputs: vec![port(qs, 4 - turn), port(src, 5 - turn)],
                    glyphs: vec![station(GlyphType::Proj, 0, 0)],
                    outputs: vec![port(0, 5 + turn)],
                    ..Default::default()
                });
            }
        }
        // Opposite corners of the supply triangle alternate on the same input.
        for parallel in [true, false] {
            let beat = (n * if parallel { 2 } else { 4 }).max(4);
            let period = if beat % 4 == 0 { beat } else { beat * 2 };
            for shift in [0, -1, 1] {
                for phase in [2, 1, 3] {
                    if !parallel && phase != 2 {
                        continue;
                    }
                    for kind in GRIPS {
                        let period = if shift == 0 { period } else { period * 2 };
                        let mut arms =
                            vec![arm(Arm1, 1, -1, 3, stroke(-1, 0, true).repeat(period / 4))];
                        if parallel {
                            let mut b = arm(Arm1, -1, 0, 5, stroke(1, 0, true).repeat(period / 4));
                            b.start = phase;
                            arms.push(b);
                        }
                        let mut tape = String::new();
                        for t in (0..period).step_by(beat) {
                            let at = if t == 0 {
                                0
                            } else {
                                (t as i32 + shift) as usize
                            };
                            while tape.len() < at {
                                tape.push('O')
                            }
                            tape += &stroke(-1, 0, false);
                        }
                        arms.push(arm(kind, 2, 0, 4, tape));
                        self.push(Solution {
                            arms,
                            glyphs: vec![station(GlyphType::Proj, 0, 0)],
                            inputs: vec![io(qs, 0, -1), io(src, 2, -1)],
                            outputs: vec![io(0, 1, 1)],
                            ..Default::default()
                        });
                    }
                }
            }
        }
    }
    fn bond(&mut self, ids: &[usize], size: usize, salt: bool, count: usize) {
        // Swing one end onto the bonder, fold the partial product around
        // the held atom, then feed the next atom while the rotor regrips.
        let mut glyphs = vec![station(GlyphType::Bonder, 0, 0)];
        if salt {
            glyphs.push(station(GlyphType::Calc, 1, -2))
        }
        for fold in [2, 1, 0, -1, -2] {
            let feed = stroke(-1, fold, true) + &stroke(-1, 0, true);
            for pause in [1, 0, 2] {
                for grip in GRIPS {
                    for ports in 2..=ids.len() {
                        let mut inputs = vec![io(ids[0], 1, 1), io(ids[1], -1, 1)];
                        if ports == 3 {
                            inputs.push(io(ids[2], -2, 1))
                        }
                        let intake = stroke(-1, 0, false);
                        let discharge = |swing: i32, reverse: i32| {
                            let mut carry = stroke(-1, -fold, false);
                            carry.pop();
                            format!(
                                "{}{}{}{}r",
                                carry,
                                "O".repeat(pause),
                                orbit::turn(swing, 6),
                                if reverse > 0 { "q" } else { "" }
                            )
                        };
                        let mut emit = |a: String, b: String| {
                            for feeder in [Arm1, Arm2, Arm3, Arm6] {
                                self.push(Solution {
                                    arms: vec![
                                        arm(feeder, 0, 1, 0, a.clone()),
                                        arm(grip, -1, 0, 1, b.clone()),
                                    ],
                                    glyphs: glyphs.clone(),
                                    inputs: inputs.clone(),
                                    ..Default::default()
                                });
                            }
                        };
                        if size == 2 {
                            emit(stroke(-1, 0, true), intake.clone())
                        }
                        let regular = intake.clone() + &discharge(-1, 0);
                        emit(feed.clone(), regular.clone());
                        if regular.len() != feed.len() {
                            continue;
                        }
                        // At the finite horizon, a later release can save a whole pickup.
                        for finish in [-2, 0, 1] {
                            let tail = regular.repeat(count - 1) + &intake + &discharge(finish, 0);
                            emit(feed.repeat(count), tail);
                        }
                        if ports == 3 {
                            // An adjacent spare claw supplies later batches. Only prime once.
                            for reverse in [1, 0] {
                                let drop = discharge(-1, reverse);
                                let gap = "O".repeat(feed.len().saturating_sub(drop.len()));
                                let tape = intake.clone()
                                    + &(drop.clone() + &gap).repeat(count - 1)
                                    + &drop;
                                emit(feed.repeat(count), tape);
                            }
                        }
                    }
                }
            }
        }
    }
    /// Fixed candidate count for reproducible blank training boards.
    pub fn board(p: &Puzzle) -> Option<Solution> {
        let mut lines = Self::new(p);
        let mut best = None;
        let mut sum = u32::MAX;
        for _ in 0..96 {
            let Some(mut s) = lines.next() else { break };
            if let Some(score) = lines.check(p, &mut s) {
                if score.sum < sum {
                    sum = score.sum;
                    best = Some(s)
                }
            }
        }
        best
    }
    fn check(&self, p: &Puzzle, s: &mut Solution) -> Option<Score> {
        if !permitted(p, s) {
            return None;
        }
        if s.outputs.is_empty() {
            self.place(p, s)?
        }
        // Stop stalled production lines early. A success still needs all deliveries.
        if self.joint == 0 {
            return evaluate(
                p,
                s,
                EvalOpts {
                    max_cycles: 2048,
                    early_stop: 128,
                    ..Default::default()
                },
            )
            .score;
        }
        // An edit cannot win once hardware plus elapsed cycles reaches the incumbent.
        let limit = self.incumbent?.checked_sub(solution_cost(s) + 1)?;
        evaluate(
            p,
            s,
            EvalOpts {
                max_cycles: limit.min(3000),
                ..Default::default()
            },
        )
        .score
    }
    fn next(&mut self) -> Option<Solution> {
        for _ in 0..5 {
            let i = self.cursor;
            self.cursor = (i + 1) % 5;
            if let Some(s) = self.bins[i].pop_front() {
                self.tried[i] += 1;
                return Some(s);
            }
        }
        let s = self.edits.pop_front()?;
        self.joint += 1;
        Some(s)
    }
    fn place(&self, p: &Puzzle, s: &mut Solution) -> Option<()> {
        let rt = compile(
            p,
            s,
            CompileOpts {
                partial: true,
                allow_empty: false,
            },
        )
        .ok()?;
        let mut st = State::new(&rt, false, false);
        for _ in 0..rt.period + 12 {
            st.step(&rt, None);
            if st.err.is_some() {
                break;
            }
            if let Some(o) = orbit::find_output(&st, 0, &self.rotations, &rt.footprint) {
                s.outputs.push(o);
                return Some(());
            }
        }
        None
    }
    // Change two grippers or two pickup phases together. One change alone
    // can collide even when both together leave the handoff intact.
    fn mutate(&mut self, s: &Solution, sum: u32) {
        if self.incumbent == Some(sum) {
            return;
        }
        self.incumbent = Some(sum);
        self.edits.clear();
        if s.arms.len() > 8 || s.arms.iter().any(|a| a.tape.len() > 512) {
            return;
        }
        for (i, a) in s.arms.iter().enumerate() {
            for (j, b) in s.arms.iter().enumerate().skip(i + 1) {
                for (x, y) in [(-1, 1), (1, -1), (-1, -1), (1, 1)] {
                    if !(0..=i32::MAX - 1).contains(&a.start)
                        || !(0..=i32::MAX - 1).contains(&b.start)
                        || a.start + x < 0
                        || b.start + y < 0
                    {
                        continue;
                    }
                    let mut c = s.clone();
                    c.arms[i].start += x;
                    c.arms[j].start += y;
                    self.edits.push_back(c);
                }
                if GRIPS.contains(&a.kind) && GRIPS.contains(&b.kind) {
                    for x in GRIPS.into_iter().filter(|&x| x != a.kind) {
                        for y in GRIPS.into_iter().filter(|&y| y != b.kind) {
                            let mut c = s.clone();
                            c.arms[i].kind = x;
                            c.arms[j].kind = y;
                            self.edits.push_back(c);
                        }
                    }
                }
            }
        }
    }
    pub fn trials(&self) -> u64 {
        self.joint + self.tried.iter().sum::<u64>()
    }
    pub fn search(
        &mut self,
        p: &Puzzle,
        current: Option<(&Solution, u32)>,
        end: Instant,
    ) -> Option<(Solution, Score)> {
        if Instant::now() >= end {
            return None;
        }
        if let Some((s, sum)) = current {
            self.mutate(s, sum)
        }
        while Instant::now() < end {
            let mut s = self.next()?;
            if let Some(sc) = self.check(p, &mut s) {
                if self.joint == 0 && (50..=90).contains(&sc.cost) {
                    let slot = &mut self.best[((sc.cost - 50) / 10) as usize];
                    *slot = Some(slot.unwrap_or(u32::MAX).min(sc.sum));
                }
                if current.is_none_or(|(_, sum)| sc.sum < sum) {
                    return Some((s, sc));
                }
            }
        }
        None
    }
}
pub struct Orbit9 {
    inner: orbit6::Orbit6,
    lines: Lines,
}
impl Orbit9 {
    pub(super) fn station_win(&mut self, s: Solution, sc: Score) {
        self.inner.constructed(s, sc);
    }
    pub fn new(p: &Puzzle, seed: u32) -> Self {
        Self {
            inner: orbit6::Orbit6::routed(p, seed),
            lines: Lines::new(p),
        }
    }
}
impl Solver for Orbit9 {
    fn base(&self) -> &Base {
        self.inner.base()
    }
    fn base_mut(&mut self) -> &mut Base {
        self.inner.base_mut()
    }
    fn seed(&mut self, s: &Solution) {
        self.inner.seed(s)
    }
    fn adopt(&mut self, s: &Saved) -> Option<(Solution, Score)> {
        self.inner.adopt(s)
    }
    fn iterate(&mut self, ms: f64) {
        let building = self.lines.bins.iter().any(|q| !q.is_empty());
        // Long factory tapes are expensive to replay. Preserve the initial
        // factory search and only revisit large machines on longer runs.
        if !building
            && self.base().best.as_ref().is_none_or(|b| {
                b.sol.arms.len() < 2
                    || (b.score.cost > 90 && self.base().elapsed < 500.)
                    || (self.lines.incumbent == Some(b.score.sum) && self.lines.edits.is_empty())
            })
        {
            self.inner.iterate(ms);
            return;
        }
        let start = Instant::now();
        let end = deadline(if building {
            (ms.max(0.) * 0.25).min(10.)
        } else {
            (ms.max(0.) * 0.03).min(1.)
        });
        loop {
            let b = self.inner.base();
            let Some((s, sc)) =
                self.lines
                    .search(&b.p, b.best.as_ref().map(|w| (&w.sol, w.score.sum)), end)
            else {
                break;
            };
            self.inner.constructed(s, sc);
        }
        let spent = start.elapsed().as_secs_f64() * 1000.;
        self.base_mut().elapsed += spent;
        if spent < ms {
            self.inner.iterate(ms - spent)
        }
    }
    fn progress(&self) -> serde_json::Value {
        let mut v = self.inner.progress();
        v["production"] = serde_json::json!({"gold":[50,60,70,80,90],"tried":self.lines.tried,"best":self.lines.best,"paired":self.lines.joint});
        v["evals"] = (v["evals"].as_u64().unwrap_or_default() + self.lines.trials()).into();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metal(from: u8, to: u8) -> Puzzle {
        serde_json::from_value(serde_json::json!({
 "reagents":[{"atoms":[{"u":0,"v":0,"el":QS}],"bonds":[]},{"atoms":[{"u":0,"v":0,"el":from}],"bonds":[]}],
 "products":[{"atoms":[{"u":0,"v":0,"el":to}],"bonds":[]}]
 })).unwrap()
    }
    #[test]
    fn phased_supply_without_ids_or_reagent_order() {
        let mut p = metal(LEAD, GOLD);
        let s = Lines::board(&p).unwrap();
        let sc = evaluate(&p, &s, EvalOpts::stored()).score.unwrap();
        assert_eq!((sc.cost, sc.cycles, sc.area), (90, 62, 11));
        p.parts_available = Some(0.);
        assert!(Lines::board(&p).is_none());
    }
    #[test]
    fn every_price_gets_a_turn() {
        let p = metal(IRON, COPPER);
        let mut q = Lines::new(&p);
        let costs: Vec<_> = (0..5).map(|_| solution_cost(&q.next().unwrap())).collect();
        assert_eq!(costs, [50, 60, 70, 80, 90]);
        assert_eq!(solution_cost(&Lines::board(&p).unwrap()), 50);
    }
    #[test]
    fn shared_station_changes_with_ports() {
        let mut p:Puzzle=serde_json::from_value(serde_json::json!({
 "reagents":vec![serde_json::json!({"atoms":[{"u":0,"v":0,"el":AIR}],"bonds":[]});3],
 "products":[{"atoms":[{"el":AIR,"u":0,"v":0},{"el":AIR,"u":1,"v":0},{"el":SALT,"u":2,"v":-1},{"el":SALT,"u":-1,"v":1}],"bonds":[[0,1],[1,2],[0,3]]}]
 })).unwrap();
        for expected in [148, 149] {
            let s = Lines::board(&p).unwrap();
            assert_eq!(
                evaluate(&p, &s, EvalOpts::stored()).score.unwrap().sum,
                expected
            );
            p.reagents.pop();
        }
    }
}
