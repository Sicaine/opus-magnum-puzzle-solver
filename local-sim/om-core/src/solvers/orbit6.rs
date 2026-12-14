//! Improve a verified Orbit incumbent by changing several arms together.
//! An individual shorter return cannot lower the machine period while another
//! tape is still long. Search a common period, then choose hardware per arm.
use super::{evo3::Mach, foundry::retime::permitted, orbit5::Orbit5, *};
use std::collections::VecDeque;

#[derive(Clone, Copy)]
enum Edit {
    Returns(usize, bool),
    Advance(i32, i32),
    Cut(i32, bool),
    RemoveArm(usize),
    RemoveGlyph(usize),
    Spare,
    Rail(super::orbit7::Cut),
    Fold(usize),
    Route(super::orbit8::Route),
    Prefix(usize),
}

fn options(arm: &ArmPart) -> Vec<(ArmType, String)> {
    let (tape, _) = expand_tape(arm);
    let mut choices = vec![];
    if !arm.kind.wheel() && tape.first() == Some(&b'f') {
        if let Some(end) = tape.iter().rposition(|&x| x == b'r') {
            let work = &tape[..=end];
            // Only replace an unloaded rotation back to the first pickup.
            // Track and piston resets, and any later pickup, must stay intact.
            if tape[end + 1..]
                .iter()
                .all(|c| matches!(c, b'a' | b'd' | b'O'))
                && !work
                    .iter()
                    .any(|c| matches!(c, b'w' | b's' | b'g' | b't' | b'B' | b'C'))
            {
                let angle: i32 = work
                    .iter()
                    .map(|c| match c {
                        b'a' => 1,
                        b'd' => -1,
                        _ => 0,
                    })
                    .sum();
                for kind in [
                    ArmType::Arm1,
                    ArmType::Arm2,
                    ArmType::Arm3,
                    ArmType::Arm6,
                    arm.kind,
                ] {
                    if choices.iter().any(|(k, _)| *k == kind) {
                        continue;
                    }
                    let mut program = String::from_utf8(work.to_vec()).unwrap();
                    program.push_str(&super::orbit::turn(-angle, 6 / kind.grips().len() as i32));
                    choices.push((kind, program));
                }
            }
        }
    }
    choices.push((arm.kind, String::from_utf8(tape).unwrap()));
    choices
}

#[derive(Default)]
pub struct Refinement {
    extended: bool,
    routes: bool,
    source: Option<u32>,
    edits: VecDeque<Edit>,
    returns: Vec<Vec<(ArmType, String)>>,
    pub tried: u64,
    pub gains: u64,
    route_trials: u64,
    route_gains: u64,
    last_edit: &'static str,
}
impl Refinement {
    pub fn extended() -> Self {
        Self {
            extended: true,
            ..Self::default()
        }
    }

    pub fn routed() -> Self {
        Self {
            routes: true,
            ..Self::extended()
        }
    }

    fn reset(&mut self, p: &Puzzle, sol: &Solution, sum: u32) {
        self.source = Some(sum);
        self.edits.clear();
        self.returns.clear();
        if !sol.spare_track.is_empty() {
            self.edits.push_back(Edit::Spare);
        }
        if sol.arms.len() > 64
            || sol
                .arms
                .iter()
                .any(|a| a.tape.len() > 2048 || a.start < 0 || a.start > 30000)
        {
            return;
        }
        if self.extended {
            // A repeated program can sometimes be issued at its primitive period.
            let period = sol.arms.iter().map(|a| a.tape.len()).max().unwrap_or(0);
            if period > 1
                && sol
                    .arms
                    .iter()
                    .all(|a| a.tape.len() == period && !a.tape.contains(['B', 'C', 'X']))
            {
                for n in 1..=period / 2 {
                    if period % n == 0
                        && sol.arms.iter().all(|a| {
                            a.tape.is_char_boundary(n)
                                && a.tape.as_bytes()[n..] == a.tape.as_bytes()[..period - n]
                        })
                    {
                        self.edits.push_back(Edit::Fold(n));
                        break;
                    }
                }
            }
            self.edits
                .extend(super::orbit7::cuts(sol).into_iter().map(Edit::Rail));
        }
        let mut starts: Vec<_> = sol.arms.iter().map(|a| a.start).collect();
        starts.sort_unstable();
        starts.dedup();
        // Pull a whole downstream group forward, preserving its internal phasing.
        let mut previous = 0;
        for start in starts {
            if start > 0 {
                let gap = start - previous;
                self.edits.push_back(Edit::Advance(start, gap));
                if gap > 1 {
                    self.edits.push_back(Edit::Advance(start, 1));
                }
            }
            previous = start;
        }
        if !sol.arms.iter().any(|a| a.tape.contains(['B', 'C'])) {
            self.returns = sol
                .arms
                .iter()
                .map(|arm| {
                    let mut opts = options(arm);
                    opts.retain(|(kind, _)| {
                        p.parts_available
                            .is_none_or(|bits| (bits as u64 >> kind.bit()) & 1 != 0)
                    });
                    opts
                })
                .collect();
            let period = self
                .returns
                .iter()
                .filter_map(|o| o.last())
                .map(|x| x.1.len())
                .max()
                .unwrap_or(0);
            let mut lengths: Vec<_> = self
                .returns
                .iter()
                .flatten()
                .map(|x| x.1.len())
                .filter(|&n| n > 0 && n <= period)
                .collect();
            lengths.sort_unstable();
            lengths.dedup();
            for len in lengths {
                if self
                    .returns
                    .iter()
                    .all(|o| o.iter().any(|x| x.1.len() <= len))
                {
                    for prefer_original in [false, true] {
                        self.edits.push_back(Edit::Returns(len, prefer_original));
                    }
                }
            }
            // Try cuts at both ends of a wait interval. Different arms can
            // borrow slack from opposite sides of a handoff.
            if (2..=128).contains(&period) {
                let m = Mach::of(sol);
                if m.tapes.iter().all(|t| t.contains(&b'O')) {
                    for i in 0..period as i32 {
                        for reverse in [false, true] {
                            self.edits.push_back(Edit::Cut(i, reverse));
                        }
                    }
                }
            }
        }
        if sol.arms.len() > 1 {
            for i in 0..sol.arms.len() {
                self.edits.push_back(Edit::RemoveArm(i));
            }
        }
        for i in 0..sol.glyphs.len().min(64) {
            self.edits.push_back(Edit::RemoveGlyph(i));
        }
        if self.routes {
            self.edits
                .extend(super::orbit8::boundaries(sol).into_iter().map(Edit::Prefix));
            self.edits
                .extend(super::orbit8::proposals(sol).into_iter().map(Edit::Route));
        }
    }

    fn edit(&self, sol: &Solution, edit: Edit) -> Option<Solution> {
        let mut alt = sol.clone();
        match edit {
            Edit::Prefix(end) => {
                for arm in &mut alt.arms {
                    arm.tape.truncate(end);
                }
            }
            Edit::Route(route) => route.apply(&mut alt)?,
            Edit::Rail(cut) => cut.apply(&mut alt)?,
            Edit::Fold(n) => {
                for arm in &mut alt.arms {
                    arm.tape.truncate(n);
                }
            }
            Edit::Spare => alt.spare_track.clear(),
            Edit::Advance(start, gap) => {
                for a in &mut alt.arms {
                    if a.start >= start {
                        a.start -= gap;
                    }
                }
            }
            Edit::RemoveArm(i) => {
                alt.arms.remove(i);
            }
            Edit::RemoveGlyph(i) => {
                alt.glyphs.remove(i);
            }
            Edit::Returns(len, prefer_original) => {
                for (a, opts) in alt.arms.iter_mut().zip(&self.returns) {
                    let (kind, tape) =
                        opts.iter()
                            .filter(|x| x.1.len() <= len)
                            .min_by_key(|(k, t)| {
                                (
                                    prefer_original && *k != a.kind,
                                    k.cost(),
                                    *k != a.kind,
                                    k.grips().len(),
                                    t.len(),
                                )
                            })?;
                    a.start += expand_tape(a).1;
                    a.kind = *kind;
                    a.tape = tape.clone();
                }
            }
            Edit::Cut(tau, reverse) => {
                let mut m = Mach::of(sol);
                let period = m.period as i32;
                for (t, &start) in m.tapes.iter_mut().zip(&m.starts) {
                    let pos = (tau - start).rem_euclid(period);
                    let dir = if (start > tau) ^ reverse { 1 } else { -1 };
                    let i = (0..period)
                        .map(|d| (pos + d * dir).rem_euclid(period) as usize)
                        .find(|&i| t[i] == b'O')?;
                    t.remove(i);
                }
                m.period -= 1;
                alt = m.apply(sol);
            }
        }
        (alt != *sol).then_some(alt)
    }

    /// Retain the edit cursor across time slices. Each accepted change starts a
    /// new neighbourhood. A strict Sum decrease prevents cycling.
    pub fn run(
        &mut self,
        p: &Puzzle,
        sol: &Solution,
        score: Score,
        end: Instant,
    ) -> Option<(Solution, Score)> {
        if self.source != Some(score.sum) {
            self.reset(p, sol, score.sum);
        }
        while Instant::now() < end {
            let edit = self.edits.pop_front()?;
            let Some(candidate) = self.edit(sol, edit) else {
                continue;
            };
            if !permitted(p, &candidate) {
                continue;
            }
            let limit = score
                .sum
                .saturating_sub(solution_cost(&candidate) + 1)
                .min(EvalOpts::stored().max_cycles);
            if limit == 0 {
                continue;
            }
            self.tried += 1;
            let routed = matches!(edit, Edit::Route(_) | Edit::Prefix(_));
            if routed {
                self.route_trials += 1;
            }
            if let Some(sc) = evaluate(
                p,
                &candidate,
                EvalOpts {
                    max_cycles: limit,
                    ..EvalOpts::stored()
                },
            )
            .score
            {
                if sc.sum < score.sum {
                    self.gains += 1;
                    if routed {
                        self.route_gains += 1;
                    }
                    self.last_edit = match edit {
                        Edit::Route(_) => "Orbit v8 arm routing",
                        Edit::Prefix(_) => "Orbit v8 shorter loop",
                        Edit::Rail(_) => "Orbit v7 track compression",
                        Edit::Fold(_) => "Orbit v7 period folding",
                        _ => "Orbit v6 joint refinement",
                    };
                    return Some((candidate, sc));
                }
            }
        }
        None
    }
}

pub struct Orbit6 {
    inner: Orbit5,
    refine: Refinement,
}
impl Orbit6 {
    pub fn new(p: &Puzzle, seed: u32) -> Self {
        Self {
            inner: Orbit5::new(p, seed),
            refine: Refinement::default(),
        }
    }
    pub fn extended(p: &Puzzle, seed: u32) -> Self {
        Self {
            inner: Orbit5::new(p, seed),
            refine: Refinement::extended(),
        }
    }
    pub fn routed(p: &Puzzle, seed: u32) -> Self {
        Self {
            inner: Orbit5::new(p, seed),
            refine: Refinement::routed(),
        }
    }
    pub(super) fn constructed(&mut self, sol: Solution, score: Score) {
        self.inner.accept_refinement(sol, score, "Orbit phased construction");
    }
    fn improve(&mut self, end: Instant) {
        while Instant::now() < end {
            let b = self.inner.base();
            let Some(best) = b.best.as_ref() else { break };
            let Some((sol, score)) = self.refine.run(&b.p, &best.sol, best.score, end) else {
                break;
            };
            self.inner
                .accept_refinement(sol, score, self.refine.last_edit);
        }
    }
}
impl Solver for Orbit6 {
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
        let start = Instant::now();
        let elapsed = self.base().elapsed;
        let budget = ms.max(0.);
        let reserve = (budget * 0.1).min(5.);
        let end = deadline(budget);
        let before = self.base().best.as_ref().map(|b| b.score.sum);
        self.improve(deadline(reserve));
        let left = budget - start.elapsed().as_secs_f64() * 1000.;
        if left > 0. {
            // Reserve a first pass on newly built machines within the slice.
            self.inner.iterate(if before.is_none() {
                (left - reserve).max(0.)
            } else {
                left
            });
            if Instant::now() < end {
                self.improve(end);
            }
        }
        self.base_mut().elapsed = elapsed
            + if self.base().an.supported {
                start.elapsed().as_secs_f64() * 1000.
            } else {
                budget
            };
    }
    fn progress(&self) -> serde_json::Value {
        let mut v = self.inner.progress();
        v["joint"] = serde_json::json!({"tried":self.refine.tried,"improved":self.refine.gains,"pending":self.refine.edits.len()});
        if self.refine.routes {
            v["routing"] = serde_json::json!({"tried":self.refine.route_trials,"improved":self.refine.route_gains});
        }
        v["evals"] = (v["evals"].as_u64().unwrap_or_default() + self.refine.tried).into();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_returns_must_fit_the_shorter_period() {
        let mut p = crate::gen::generate_puzzles(7, 24).remove(2);
        p.parts_available = None;
        let arm = |u, tape: &str| ArmPart {
            kind: ArmType::Arm1,
            u,
            v: 0,
            rot: 0,
            len: 1,
            start: 0,
            tape: tape.into(),
            track: None,
        };
        let sol = Solution {
            arms: vec![arm(0, "faaarddd"), arm(6, "fdddraaa")],
            ..Default::default()
        };
        let mut pass = Refinement::default();
        pass.reset(&p, &sol, 100);
        let short = pass.edit(&sol, Edit::Returns(5, false)).unwrap();
        assert!(short
            .arms
            .iter()
            .all(|a| a.tape.len() == 5 && a.kind == ArmType::Arm2));
        p.parts_available = Some((1u64 << ArmType::Arm1.bit()) as f64);
        pass.reset(&p, &sol, 100);
        assert!(pass.edit(&sol, Edit::Returns(5, false)).is_none());
    }
}
