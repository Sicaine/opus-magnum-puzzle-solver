//! Station templates inspired by community designs. A plan specifies relative
//! sockets and motions. The simulator solves phase and output placement.
use super::{
    foundry::retime::permitted,
    orbit9::{arm, io, stroke, Orbit9},
    *,
};
use crate::geom::{mod6, rot_hex};
use std::collections::VecDeque;
use ArmType::*;
use GlyphType::*;

fn glyph(kind: GlyphType, u: i32, v: i32, rot: i32) -> GlyphPart {
    GlyphPart { kind, u, v, rot }
}
fn swings(turns: &[i32]) -> String {
    turns.iter().map(|&d| stroke(d, 0, false)).collect()
}
fn single(p: &Puzzle, el: u8) -> Vec<usize> {
    p.reagents
        .iter()
        .enumerate()
        .filter_map(|(i, m)| (m.atoms.len() == 1 && m.atoms[0].el == el).then_some(i))
        .take(3)
        .collect()
}
struct Plan {
    board: Solution,
    delayed: u16,
    phase: i32,
    span: i32,
}
#[derive(Default)]
pub struct Stations {
    plans: VecDeque<Plan>,
    rotations: Vec<Vec<Vec<Cell>>>,
    pub tried: u64,
    pub matched: u64,
}
impl Stations {
    fn add(&mut self, board: Solution, delayed: usize, span: i32) {
        let delayed = (delayed..board.arms.len())
            .step_by(2)
            .fold(0u16, |m, i| m | (1 << i));
        self.plans.push_back(Plan {
            board,
            delayed,
            phase: 0,
            span,
        })
    }
    /// Repair generic externally supplied machines with no template match.
    /// Search each arm independently and groups of identical synchronized
    /// programs together. Bound the queue when the pool keeps sending seeds.
    pub fn repair(&mut self, p: &Puzzle, s: &Solution) {
        if !(2..=8).contains(&s.arms.len())
            || s.outputs.is_empty()
            || self.plans.len() > 64
            || s.arms.iter().any(|a| a.tape.len() > 128)
            || !permitted(p, s)
        {
            return;
        }
        let Ok(rt) = compile(p, s, CompileOpts::default()) else {
            return;
        };
        if !(2..=128).contains(&rt.period) {
            return;
        }
        let mut masks = Vec::new();
        for (i, a) in s.arms.iter().enumerate() {
            if a.tape.is_empty() {
                continue;
            }
            let group = s
                .arms
                .iter()
                .enumerate()
                .filter(|(_, b)| a.tape == b.tape && a.start == b.start)
                .fold(0u16, |mask, (j, _)| mask | (1 << j));
            for mask in [group, 1 << i] {
                if !masks.contains(&mask) && mask.count_ones() < s.arms.len() as u32 {
                    masks.push(mask);
                }
            }
        }
        for delayed in masks {
            self.plans.push_back(Plan {
                board: s.clone(),
                delayed,
                phase: 0,
                span: rt.period,
            });
        }
    }
    pub fn new(p: &Puzzle) -> Self {
        let mut q = Self::default();
        if p.production
            || p.output_scale > 8
            || p.products
                .iter()
                .any(|m| !m.open.is_empty() || m.atoms.iter().any(|a| a.el == REPEAT))
        {
            return q;
        }
        let count = 6 * p.output_scale.max(1) as usize;
        match p.products.as_slice() {
            [m] => {
                let size = m.atoms.len();
                if !(3..=8).contains(&size) {
                    return q;
                }
                q.fragments(p, m);
                let salts = m.atoms.iter().filter(|a| a.el == SALT).count();
                for el in AIR..=WATER {
                    let ids = single(p, el);
                    if ids.is_empty() {
                        continue;
                    }
                    if m.atoms.iter().all(|a| a.el == el) {
                        q.shared(ids[0], size)
                    }
                    if ids.len() >= 2 && salts > 0 && m.atoms.iter().any(|a| a.el == el) {
                        for other in AIR..=WATER {
                            if other == el || !m.atoms.iter().any(|a| a.el == other) {
                                continue;
                            }
                            if let Some(&j) = single(p, other).first() {
                                q.cluster([ids[0], ids[1], j], salts)
                            }
                        }
                    }
                    if salts > 0 && m.atoms.iter().any(|a| a.el == el) {
                        for a in &m.atoms {
                            if is_metal(a.el) && a.el < LEAD {
                                if let (Some(&metal), Some(&qs)) =
                                    (single(p, a.el + 1).first(), single(p, QS).first())
                                {
                                    q.project(ids[0], metal, qs, salts, count)
                                }
                            }
                        }
                    }
                }
            }
            [a, b] => {
                for el in AIR..=WATER {
                    let ids = single(p, el);
                    let side = |m: &Molecule, x| {
                        m.atoms.iter().any(|a| a.el == x)
                            && m.atoms.iter().all(|a| [el, x, SALT].contains(&a.el))
                    };
                    if ids.len() >= 2
                        && a.atoms.len() == b.atoms.len()
                        && (3..=6).contains(&a.atoms.len())
                        && ((side(a, VITAE) && side(b, MORS)) || (side(b, VITAE) && side(a, MORS)))
                    {
                        q.paired(ids[0], ids[1], count, a.atoms.len())
                    }
                }
            }
            _ => {}
        }
        if !q.plans.is_empty() {
            q.rotations = p
                .products
                .iter()
                .map(|m| (0..6).map(|r| place_molecule(m, 0, 0, r)).collect())
                .collect()
        }
        q
    }
    // Keep the entire input together. Try each grip point and orientation
    // around the pickup socket, folding the molecule between donations.
    fn fragments(&mut self, p: &Puzzle, m: &Molecule) {
        for (i, r) in p.reagents.iter().enumerate() {
            if r.atoms.len() < 2 || m.atoms.len() != r.atoms.len() + 2 {
                continue;
            }
            let mut left: Vec<_> = m.atoms.iter().map(|a| a.el).collect();
            if !r.atoms.iter().all(|a| {
                left.iter()
                    .position(|&e| e == a.el)
                    .map(|k| left.swap_remove(k))
                    .is_some()
            }) || left[0] != left[1]
            {
                continue;
            }
            let Some(&donor) = single(p, left[0]).first() else {
                continue;
            };
            for anchor in &r.atoms {
                for rot in 0..6 {
                    let (x, y) = rot_hex(anchor.u, anchor.v, rot);
                    let input = IoPart {
                        idx: i,
                        u: 2 - x,
                        v: -1 - y,
                        rot,
                    };
                    for pivot in [-2, 2, -1, 1] {
                        self.add(
                            Solution {
                                arms: vec![
                                    arm(Arm1, -1, -1, 2, stroke(-1, 0, true).repeat(2)),
                                    arm(Arm1, 1, 0, 4, stroke(-2, pivot, true)),
                                ],
                                inputs: vec![input.clone(), io(donor, -2, 0)],
                                glyphs: vec![glyph(Bonder, 0, 0, 3)],
                                ..Default::default()
                            },
                            1,
                            8,
                        )
                    }
                }
            }
        }
    }
    // Alternate grips on one source. The rotor can close with a different
    // claw at pickup, while the other arm varies its delivery distance.
    fn shared(&mut self, i: usize, size: usize) {
        for grip in [Arm3, Arm6, Arm2] {
            for step in [2, 1, -2] {
                for reach in [-2, -1] {
                    let rotor = stroke(step, 0, false).repeat(size.div_ceil(2));
                    let feeder = stroke(-1, 0, true) + &stroke(reach, 0, true);
                    let span = rotor.len().max(feeder.len()) as i32;
                    self.add(
                        Solution {
                            arms: vec![arm(grip, 0, 1, 5, rotor), arm(Arm1, -1, 0, 1, feeder)],
                            inputs: vec![io(i, -1, 1)],
                            glyphs: vec![glyph(Bonder, 0, 0, 0)],
                            ..Default::default()
                        },
                        1,
                        span,
                    )
                }
            }
        }
    }
    // Transfer a batch of three across the rotor. A mobile arm pivots the
    // centre across the calcifier, then presents it for the second batch.
    fn cluster(&mut self, ids: [usize; 3], salts: usize) {
        for third in 0..3 {
            let mut ports = ids;
            ports.swap(2, third);
            for gap in [1, 0, 2] {
                let sweep = stroke(3, 0, false);
                let wheel = sweep.clone() + &"O".repeat(gap) + &sweep;
                for fold in [salts.min(3), 2, 1] {
                    let mut carry = arm(Arm1, 1, -2, 1, format!("fgd{}aderat", "e".repeat(fold)));
                    carry.len = 2;
                    carry.track = Some(Track {
                        hexes: vec![(1, -2), (2, -2)],
                    });
                    let span = wheel.len().max(carry.tape.len()) as i32;
                    self.add(
                        Solution {
                            arms: vec![arm(Arm6, 0, 0, 0, wheel.clone()), carry],
                            inputs: vec![
                                io(ports[0], -1, 1),
                                io(ports[1], -1, 0),
                                io(ports[2], 0, -1),
                            ],
                            glyphs: vec![glyph(Multi, 1, 0, 4), glyph(Calc, 3, -1, 0)],
                            ..Default::default()
                        },
                        1,
                        span,
                    );
                }
            }
        }
    }
    // Prime the salt chain once. A second arm crosses the projection glyph
    // with quicksilver and then brings the promoted metal to the free end.
    fn project(&mut self, i: usize, metal: usize, qs: usize, salts: usize, count: usize) {
        for skip in [2, 1, 3] {
            let mut steps = vec![-1; salts];
            steps.insert(salts - 1, -skip);
            let load = swings(&steps);
            for gap in 0..=2 {
                let batch = load.clone() + &"O".repeat(gap);
                let wheel = stroke(-1, 0, false) + &batch.repeat(count - 1) + &load;
                for approach in [4, 3] {
                    let supply = format!(
                        "f{}r{}f{}ra",
                        "d".repeat(3),
                        "d".repeat(2),
                        "a".repeat(approach)
                    );
                    self.add(
                        Solution {
                            arms: vec![
                                arm(Arm6, 0, 0, 0, wheel.clone()),
                                arm(Arm1, 2, -3, 3, supply.repeat(count)),
                            ],
                            glyphs: vec![
                                glyph(Bonder, 1, -1, 5),
                                glyph(Bonder, 0, 1, 5),
                                glyph(Calc, 0, -1, 0),
                                glyph(Proj, 3, -3, 4),
                            ],
                            inputs: vec![io(i, -1, 1), io(qs, 1, -3), io(metal, 2, -4)],
                            ..Default::default()
                        },
                        1,
                        batch.len() as i32,
                    );
                }
            }
        }
    }
    // Rotate one half-line through 180 degrees about the midpoint of the
    // Animismus glyph. Keep both handoffs phase locked.
    fn paired(&mut self, i: usize, j: usize, count: usize, size: usize) {
        for skip in [2, 1, 3] {
            let mut turns = vec![1; size];
            turns[0] = skip;
            turns[size - 1] = skip;
            let cycle = swings(&turns) + "O";
            let prime = swings(&[3, 1, skip]) + "O";
            let wheels = prime + &cycle.repeat(count - 1) + &stroke(1, 0, false);
            for hold in [5, 4, 6] {
                let pass = |n| format!("fa{}eqrd", "O".repeat(n));
                let transfer = pass(hold);
                let batch =
                    transfer.clone() + &"O".repeat(cycle.len().saturating_sub(transfer.len()));
                for tail in [1, 0, hold] {
                    let hands = batch.repeat(count - 1) + &pass(tail);
                    let mut s = Solution {
                        glyphs: vec![glyph(Anim, 0, 0, 0)],
                        ..Default::default()
                    };
                    for (side, id) in [i, j].into_iter().enumerate() {
                        let pos = |x: i32, y: i32| if side == 0 { (x, y) } else { (1 - x, -y) };
                        let r = 3 * side as i32;
                        let (x, y) = pos(-1, 1);
                        s.arms.push(arm(Arm6, x, y, r, wheels.clone()));
                        let (x, y) = pos(0, -1);
                        s.arms.push(arm(Arm1, x, y, mod6(2 + r), hands.clone()));
                        let (x, y) = pos(-2, 1);
                        s.glyphs.push(glyph(Bonder, x, y, 1 + r));
                        let (x, y) = pos(-1, 0);
                        s.glyphs.push(glyph(Calc, x, y, r));
                        let (x, y) = pos(-1, 2);
                        s.inputs.push(io(id, x, y));
                    }
                    self.add(s, 1, cycle.len() as i32)
                }
            }
        }
    }
    // Test the complete relative phase domain of each coupled pair. Partial
    // replay prunes collisions before scoring and discovers all delivery poses.
    fn trial(&mut self, p: &Puzzle) -> Option<(Solution, Score)> {
        let plan = self.plans.front_mut()?;
        let mut s = plan.board.clone();
        for (i, a) in s.arms.iter_mut().enumerate() {
            if plan.delayed & (1 << i) != 0 {
                a.start = plan.phase
            }
        }
        let limit = plan.span * 2 + 4;
        plan.phase += 1;
        if plan.phase >= plan.span {
            self.plans.pop_front();
        }
        self.tried += 1;
        if !permitted(p, &s) {
            return None;
        }
        if !s.outputs.is_empty() {
            let score = evaluate(
                p,
                &s,
                EvalOpts {
                    early_stop: limit as u32,
                    max_cycles: 2048,
                    ..Default::default()
                },
            )
            .score?;
            self.matched += 1;
            return Some((s, score));
        }
        let rt = compile(
            p,
            &s,
            CompileOpts {
                partial: true,
                allow_empty: false,
            },
        )
        .ok()?;
        let mut st = State::new(&rt, false, false);
        for _ in 0..limit {
            st.step(&rt, None);
            if st.err.is_some() {
                return None;
            }
            for (idx, rotations) in self.rotations.iter().enumerate() {
                if !s.outputs.iter().any(|o| o.idx == idx) {
                    if let Some(o) = orbit::find_output(&st, idx, rotations, &rt.footprint) {
                        s.outputs.push(o)
                    }
                }
            }
            if s.outputs.len() == self.rotations.len() {
                self.matched += 1;
                let sc = evaluate(
                    p,
                    &s,
                    EvalOpts {
                        max_cycles: 2048,
                        ..Default::default()
                    },
                )
                .score?;
                return Some((s, sc));
            }
        }
        None
    }
    pub fn search(&mut self, p: &Puzzle, end: Instant) -> Option<(Solution, Score)> {
        while !self.plans.is_empty() && Instant::now() < end {
            if let Some(win) = self.trial(p) {
                return Some(win);
            }
        }
        None
    }
    pub fn board(p: &Puzzle) -> Option<Solution> {
        let mut q = Self::new(p);
        let mut best = None;
        let mut sum = u32::MAX;
        while !q.plans.is_empty() && q.tried < 512 {
            if let Some((s, sc)) = q.trial(p) {
                if sc.sum < sum {
                    sum = sc.sum;
                    best = Some(s)
                }
            }
        }
        best
    }
}
/// Preserve the normal recipe. Explore a competing compact layout using
/// one three-way station even where ordinary bonding is allowed.
pub fn alternate(p: &Puzzle, an: &Analysis) -> Option<Analysis> {
    if !an.supported
        || !an.need(Bonder)
        || !an.allowed(Multi)
        || !p.products.iter().any(|m| m.bonds.len() >= 2)
    {
        return None;
    }
    let mut other = an.clone();
    other.needs[Bonder.idx()] = false;
    other.needs[Multi.idx()] = true;
    Some(other)
}
pub struct Orbit10 {
    multi: Option<orbit::Orbit>,
    inner: Orbit9,
    stations: Stations,
}
impl Orbit10 {
    pub(super) fn discovered(&mut self, s: Solution, sc: Score) {
        self.inner.station_win(s,sc);
    }
    pub fn new(p: &Puzzle, seed: u32) -> Self {
        let inner = Orbit9::new(p, seed);
        let multi = alternate(p, &crate::analyze_cached(p)).map(|an| {
            let mut probe = orbit::Orbit::adaptive(p, seed ^ 0x5ca1);
            probe.base_mut().an = an;
            probe
        });
        Self {
            inner,
            multi,
            stations: Stations::new(p),
        }
    }
}
impl Solver for Orbit10 {
    fn base(&self) -> &Base {
        self.inner.base()
    }
    fn base_mut(&mut self) -> &mut Base {
        self.inner.base_mut()
    }
    fn seed(&mut self, s: &Solution) {
        self.stations.repair(&self.inner.base().p, s);
        self.inner.seed(s)
    }
    fn adopt(&mut self, s: &Saved) -> Option<(Solution, Score)> {
        self.inner.adopt(s)
    }
    fn iterate(&mut self, ms: f64) {
        if self.stations.plans.is_empty() && self.multi.is_none() {
            return self.inner.iterate(ms);
        }
        let start = Instant::now();
        let end = deadline((ms * 0.25).min(10.));
        while let Some((s, sc)) = self.stations.search(&self.inner.base().p, end) {
            if self
                .base()
                .best
                .as_ref()
                .is_none_or(|b| sc.sum < b.score.sum)
            {
                self.inner.station_win(s, sc)
            }
        }
        if let Some(probe) = &mut self.multi {
            if ms > 0. && start.elapsed().as_secs_f64() * 1000. < ms * 0.25 {
                probe.iterate((ms * 0.03).min(2.));
                if let Some(b) = &probe.base().best {
                    if self
                        .inner
                        .base()
                        .best
                        .as_ref()
                        .is_none_or(|old| b.score.sum < old.score.sum)
                        && permitted(&probe.base().p, &b.sol)
                    {
                        self.inner.station_win(b.sol.clone(), b.score);
                    }
                }
            }
        }
        let spent = start.elapsed().as_secs_f64() * 1000.;
        self.base_mut().elapsed += spent;
        if spent < ms {
            self.inner.iterate(ms - spent)
        }
    }
    fn progress(&self) -> serde_json::Value {
        let mut v = self.inner.progress();
        v["stations"] = serde_json::json!({"phases":self.stations.tried,"matched":self.stations.matched,"remaining":self.stations.plans.len()});
        let probes = self.multi.as_ref().map_or(0, |m| m.base().evals);
        v["stations"]["multiEvals"] = probes.into();
        v["evals"] =
            (v["evals"].as_u64().unwrap_or_default() + self.stations.tried + probes).into();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn chain() -> Puzzle {
        serde_json::from_value(serde_json::json!({
        "reagents":[{"atoms":[{"u":0,"v":0,"el":WATER}],"bonds":[]}],
        "products":[{"atoms":[{"el":WATER,"u":0,"v":0},{"el":WATER,"u":-1,"v":1},
        {"el":WATER,"u":1,"v":0},{"el":WATER,"u":1,"v":1}],"bonds":[[0,1],[0,2],[2,3]]}]
        }))
        .unwrap()
    }
    #[test]
    fn phase_repair_works_without_the_constructor() {
        let p = chain();
        let mut s = Stations::board(&p).unwrap();
        let expected = evaluate(&p, &s, EvalOpts::default()).score.unwrap();
        s.arms[1].start = 0;
        assert!(evaluate(&p, &s, EvalOpts::default()).score.is_none());
        let mut q = Stations::default();
        q.repair(&p, &s);
        let mut sums = vec![];
        while !q.plans.is_empty() {
            if let Some((_, score)) = q.trial(&p) {
                sums.push(score.sum)
            }
        }
        assert!(sums.contains(&expected.sum));
    }
    #[test]
    fn multi_is_an_alternative_not_a_requirement() {
        let p = chain();
        let mut normal = crate::analyze_cached(&p);
        let probe = alternate(&p, &normal).unwrap();
        assert!(normal.need(Bonder) && !normal.need(Multi));
        assert!(probe.need(Multi) && !probe.need(Bonder));
        normal.allowed_glyph[Multi.idx()] = false;
        assert!(alternate(&p, &normal).is_none());
    }
}
