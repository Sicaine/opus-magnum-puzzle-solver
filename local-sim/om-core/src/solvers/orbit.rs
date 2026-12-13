//! Search from a grab to a completed delivery. The tape may close in a
//! different orientation if the grippers are interchangeable. Always replay.
use super::{layout::hub_layout, planner::CycleCtx, *};
use crate::geom::mod6;
use rustc_hash::FxHashMap;
use std::collections::BinaryHeap;

pub struct Orbit {
    base: Base,
    layouts: u64,
    expanded: u64,
    v2: bool,
    products: Vec<Vec<Vec<Cell>>>,
    relocated: u64,
    assembly: Option<assembly::Assembly>,
}

pub(super) fn turn(delta: i32, period: i32) -> String {
    let n = delta.rem_euclid(period);
    if n * 2 <= period {
        "a".repeat(n as usize)
    } else {
        "d".repeat((period - n) as usize)
    }
}

impl Orbit {
    pub fn new(p: &Puzzle, seed: u32) -> Self {
        Self {
            base: Base::new(p, seed),
            layouts: 0,
            expanded: 0,
            v2: false,
            products: vec![],
            relocated: 0,
            assembly: None,
        }
    }

    pub fn optimized(p: &Puzzle, seed: u32) -> Self {
        Self {
            v2: true,
            ..Self::new(p, seed)
        }
    }

    pub fn adaptive(p: &Puzzle, seed: u32) -> Self {
        let products = p
            .products
            .iter()
            .map(|m| (0..6).map(|r| place_molecule(m, 0, 0, r)).collect())
            .collect();
        Self {
            products,
            ..Self::optimized(p, seed)
        }
    }

    pub fn multi(p: &Puzzle, seed: u32) -> Self {
        let mut s = Self::adaptive(p, seed);
        s.assembly = assembly::Assembly::new(&s.base, seed);
        s
    }

    pub(super) fn extended(p: &Puzzle, seed: u32) -> Self {
        let mut s = Self::adaptive(p, seed);
        s.assembly = assembly::Assembly::extended(&s.base, seed);
        s
    }

    fn work(&mut self) {
        if let Some(a) = &mut self.assembly {
            if a.attempts < 12000 {
                for _ in 0..32 {
                    a.probe(&mut self.base);
                }
            }
        }
        self.layouts += 1;
        let b = &mut self.base;
        let k = self.layouts % 10;
        let kind = (k < 6 && b.an.arm_types.contains(&ArmType::Arm1)).then_some(ArmType::Arm1);
        let track = if k == 9 {
            b.rng.range(2, 4) as usize
        } else {
            0
        };
        let Some(mut sol) = hub_layout(
            &b.p,
            &b.an,
            &mut b.rng,
            kind,
            if k < 5 { 1 } else { 0 },
            track,
        ) else {
            return;
        };
        let Some(ctx) = CycleCtx::new(&b.p, &sol) else {
            return;
        };
        let arm = &ctx.rt.arms[0];
        let period = 6 / arm.grips.len() as i32;
        // A cheap first pass across many layouts, interleaved with deeper attempts.
        let budget = if self.layouts % 13 == 0 { 2048 } else { 100 };
        // Avoid spending most of the opening slice on a single track or piston.
        let budget = if self.v2 && self.layouts % 13 != 0 {
            52
        } else {
            budget
        };
        let mut queue = BinaryHeap::new();
        let mut states = vec![Some((ctx.s0.clone(), String::new(), 0))];
        queue.push((0i32, 0usize));
        let mut seen = FxHashMap::default();
        for _ in 0..budget {
            let Some((_, idx)) = queue.pop() else { break };
            let (st, path, start) = states[idx].take().unwrap();
            self.expanded += 1;
            if path.len() >= 60 {
                continue;
            }
            let mut moves = Vec::new();
            if st.arms[0].grabbing || arm.track.is_some() || arm.piston {
                for a in ctx.acts(&st) {
                    moves.push((String::from(a as char), start));
                }
            } else {
                // Jump directly to a reachable pickup. Free choice of starting angle.
                for j in 0..period {
                    let mut pose = st.arms[0].clone();
                    pose.rot = j;
                    if !(0..arm.grips.len()).any(|i| {
                        let (u, v) = State::grip_pos(arm, &pose, i);
                        st.at(u, v).is_some()
                    }) {
                        continue;
                    }
                    if path.is_empty() {
                        moves.push(("f".into(), j));
                    } else {
                        moves.push((turn(j - st.arms[0].rot, period) + "f", start));
                    }
                }
            }
            for (seq, initial) in moves {
                let mut next = st.search_clone();
                if path.is_empty() {
                    next.arms[0].rot = initial;
                }
                for a in seq.bytes() {
                    next.step(&ctx.rt, Some(&[a]));
                    if next.err.is_some() {
                        break;
                    }
                }
                if next.err.is_some() {
                    continue;
                }
                let tape = path.clone() + &seq;
                let mask = ctx.mask(&next);
                let a = &next.arms[0];
                // For v2 the shortest prefix to a state gets the first replay attempt.
                let key = (planner::board_key(&next), mask, initial);
                let dominated = seen.get(&key).is_some_and(|&n| n <= tape.len());
                if self.v2 && dominated {
                    continue;
                }
                // Instead of insisting on the randomly placed last output,
                // look for an exact, unheld copy after a release. Intermediate
                // states still use the original layout. Full replay below is
                // essential because the new output may fire on an earlier cycle.
                let missing = ctx.full & !mask;
                let alternate =
                    if !self.products.is_empty() && seq == "r" && missing.count_ones() == 1 {
                        let i = missing.trailing_zeros() as usize;
                        let idx = ctx.rt.outputs[i].idx;
                        find_output(&next, idx, &self.products[idx], &ctx.rt.footprint)
                            .map(|o| (i, o))
                    } else {
                        None
                    };
                if (mask == ctx.full || alternate.is_some()) && !a.grabbing {
                    let mut reset = turn(initial - a.rot, period);
                    for (n, pos, neg) in [
                        (arm.len - a.len, "w", "s"),
                        (arm.track_idx - a.track_idx, "g", "t"),
                    ] {
                        reset.push_str(
                            &if n > 0 { pos } else { neg }.repeat(n.unsigned_abs() as usize),
                        );
                    }
                    sol.arms[0].rot = mod6(initial);
                    sol.arms[0].tape = tape.clone() + &reset;
                    let original =
                        alternate.map(|(i, o)| (i, std::mem::replace(&mut sol.outputs[i], o)));
                    if let Some(score) = b.eval(&sol).score {
                        if original.is_some() {
                            self.relocated += 1;
                        }
                        if self.v2 {
                            if b.record(
                                &sol,
                                score,
                                if self.products.is_empty() {
                                    "orbit v2"
                                } else {
                                    "orbit v3"
                                },
                            ) {
                                polish(b, sol);
                            }
                        } else {
                            b.record(&sol, score, "orbit");
                        }
                        return;
                    }
                    if let Some((i, o)) = original {
                        sol.outputs[i] = o;
                    }
                }
                if dominated {
                    continue;
                }
                seen.insert(key, tape.len());
                let priority = tape.len() as i32 * 4 + (ctx.heur(&next, mask) * 10.) as i32;
                queue.push((-priority, states.len()));
                states.push(Some((next, tape, initial)));
            }
        }
    }
}

// Match all atom labels and oriented bonds, including triplex colours.
// The footprint excludes occupied stations from consideration. Existing
// outputs are conservatively reserved too, even the one being replaced.
pub(super) fn find_output(
    st: &State,
    idx: usize,
    rotations: &[Vec<Cell>],
    footprint: &[u32],
) -> Option<IoPart> {
    for (rot, cells) in rotations.iter().enumerate() {
        let first = cells.first()?;
        for (_, a) in st.alive_atoms() {
            if a.g != 0 || (a.el, a.b, a.t) != (first.el, first.b, first.t) {
                continue;
            }
            let (u, v) = (a.u - first.u, a.v - first.v);
            if cells.iter().all(|c| {
                let (x, y) = (u + c.u, v + c.v);
                st.at(x, y).is_some_and(|id| {
                    let atom = st.atoms[id as usize];
                    atom.g == 0
                        && (atom.el, atom.b, atom.t) == (c.el, c.b, c.t)
                        && !footprint.contains(&crate::geom::hex_key(x, y))
                })
            }) {
                return Some(IoPart {
                    idx,
                    u,
                    v,
                    rot: rot as i32,
                });
            }
        }
    }
    None
}

// While empty, grippers can exchange places. Rewrite each uninterrupted
// empty turn using the symmetry of the proposed replacement arm.
fn compact(tape: &str, period: i32) -> String {
    let mut out = String::new();
    let mut held = false;
    let mut delta = 0;
    for c in tape.chars() {
        if !held && matches!(c, 'a' | 'd') {
            delta += if c == 'a' { 1 } else { -1 };
            continue;
        }
        out.push_str(&turn(delta, period));
        delta = 0;
        out.push(c);
        if c == 'f' {
            held = true;
        }
        if c == 'r' {
            held = false;
        }
    }
    out + &turn(delta, period)
}

// Bounded local improvement only on a new incumbent. A changed gripper can
// grab an extra molecule, so replay the *whole* machine for every candidate.
fn polish(b: &mut Base, mut sol: Solution) {
    for i in (0..sol.glyphs.len()).rev() {
        let mut alt = sol.clone();
        alt.glyphs.remove(i);
        if let Some(sc) = b.eval(&alt).score {
            if b.record(&alt, sc, "orbit v2: prune") {
                sol = alt;
            }
        }
    }
    if sol.arms[0].kind.piston() {
        return;
    }
    for kind in b.an.arm_types.clone() {
        if kind.piston() || kind == sol.arms[0].kind {
            continue;
        }
        let mut alt = sol.clone();
        alt.arms[0].kind = kind;
        alt.arms[0].tape = compact(&sol.arms[0].tape, 6 / kind.grips().len() as i32);
        if let Some(sc) = b.eval(&alt).score {
            b.record(&alt, sc, "orbit v2: grip");
        }
    }
}

impl Solver for Orbit {
    fn iterate(&mut self, ms: f64) {
        crate::slice_loop!(self, ms, self.work());
    }
    fn base(&self) -> &Base {
        &self.base
    }
    fn base_mut(&mut self) -> &mut Base {
        &mut self.base
    }
    fn progress(&self) -> serde_json::Value {
        serde_json::json!({"layouts":self.layouts,"expansions":self.expanded,"evals":self.base.evals,"relocated":self.relocated,"multiAttempts":self.assembly.as_ref().map_or(0,|a|a.attempts),"multiVerified":self.assembly.as_ref().map_or(0,|a|a.verified)})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interchangeable_grips() {
        assert_eq!(turn(5, 6), "d");
        assert_eq!(turn(3, 3), "");
        assert_eq!(turn(-4, 2), "");
        assert_eq!(turn(1, 1), "");
    }
    #[test]
    fn compact_only_empty_turns() {
        assert_eq!(compact("faaaraaa", 3), "faaar");
        assert_eq!(compact("fddraafard", 2), "fddrfara");
        assert_eq!(compact("fardd", 6), "fardd");
    }
    #[test]
    fn relocated_outputs_replay() {
        let p = crate::gen::generate_puzzles(7, 24).remove(0);
        let mut s = Orbit::adaptive(&p, 12345);
        for _ in 0..500 {
            s.work();
            if s.relocated > 0 {
                let b = s.base.best.as_ref().unwrap();
                assert_eq!(
                    evaluate(&p, &b.sol, EvalOpts::default()).score.unwrap().sum,
                    b.score.sum
                );
                return;
            }
        }
        panic!("no verified relocation");
    }
    #[test]
    fn replays_generated_solution() {
        let p = crate::gen::generate_puzzles(7, 24).remove(0);
        let mut s = Orbit::new(&p, 12345);
        for _ in 0..500 {
            s.work();
            if let Some(b) = &s.base.best {
                assert_eq!(
                    evaluate(&p, &b.sol, EvalOpts::default()).score.unwrap().sum,
                    b.score.sum
                );
                return;
            }
        }
        panic!("no solution");
    }
}
