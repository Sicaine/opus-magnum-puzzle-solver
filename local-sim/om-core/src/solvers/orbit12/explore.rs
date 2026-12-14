//! Evolve behaviour before the first valid delivery. Each cell represents
//! an observed reaction/assembly state, not just a count of physical parts.
use super::*;
use crate::geom::{hex_key, Rng, DIRS};
use crate::solvers::{
    foundry::retime::machine_hash,
    repair::{apply, Edit},
};
use rustc_hash::FxHashSet;

struct Partial {
    key: (u8, u8, u8, u8),
    quality: f64,
    sol: Solution,
}

pub struct Explore {
    rng: Rng,
    pool: Vec<Partial>,
    seen: FxHashSet<u64>,
    pub trials: u64,
    pub bridges: u64,
    pub crosses: u64,
    pub gains: u64,
    pub cuts: u64,
}
pub fn travel(s: &Solution) -> usize {
    s.arms
        .iter()
        .map(|a| {
            a.tape
                .bytes()
                .filter(|b| matches!(b, b'g' | b't' | b'w' | b's'))
                .count()
        })
        .sum()
}

// Use a moving contact as a prospective handle. Add both endpoints of
// the temporary transport in one mutation. The subsequent replay decides
// whether the passenger can actually be carried and released.
fn bridge(p: &Puzzle, s: &Solution, rng: &mut Rng) -> Option<Solution> {
    let rt = compile(p, s, CompileOpts::default()).ok()?;
    let free = |u, v| !rt.footprint.contains(&hex_key(u, v));
    let mut st = State::new(&rt, false, false);
    let mut joins = vec![];

    for _ in 0..rt.period.clamp(1, 96) {
        st.step(&rt, None);
        if st.err.is_some() || st.done {
            break;
        }
        for (_, a) in st
            .alive_atoms()
            .filter(|(_, a)| !a.wheel && a.g > 0 && free(a.u, a.v))
        {
            for (i, &(x, y)) in DIRS.iter().enumerate() {
                if !free(a.u + x, a.v + y) {
                    continue;
                }
                if let Some(id) = st.at(a.u + x, a.v + y) {
                    let b = &st.atoms[id as usize];
                    if b.g == 0 && !b.wheel && a.b & (1 << i) == 0 && joins.len() < 64 {
                        joins.push((a.id, b.id, a.u, a.v, i));
                    }
                }
            }
        }
    }
    if joins.is_empty() {
        return None;
    }
    let j = rng.int(joins.len());
    let (id, passenger, u, v, d) = joins[j];
    let mut c = s.clone();
    c.glyphs.push(GlyphPart {
        kind: GlyphType::Bonder,
        u,
        v,
        rot: d as i32,
    });
    // The added bond changes the trajectory. Replay it and use the actual
    // two atom identities to locate reachable cuts, including after pivots.
    let joined = compile(p, &c, CompileOpts::default()).ok()?;
    let mut ride = State::new(&joined, false, false);
    let mut exits = vec![];
    for _ in 0..joined.period.clamp(1, 128) {
        ride.step(&joined, None);
        if ride.err.is_some() || ride.done {
            break;
        }
        let Some((_, a)) = ride.alive_atoms().find(|(_, a)| a.id == id) else {
            continue;
        };
        if !free(a.u, a.v) || (a.u, a.v) == (u, v) {
            continue;
        }
        for (dir, &(x, y)) in DIRS.iter().enumerate() {
            if a.b & (1 << dir) == 0 || !free(a.u + x, a.v + y) {
                continue;
            }
            if ride
                .at(a.u + x, a.v + y)
                .is_some_and(|i| ride.atoms[i as usize].id == passenger)
                && [(a.u, a.v), (a.u + x, a.v + y)]
                    .iter()
                    .all(|&h| h != (u, v) && h != (u + DIRS[d].0, v + DIRS[d].1))
            {
                exits.push((a.u, a.v, dir));
            }
        }
    }
    if exits.is_empty() {
        return None;
    }
    let (u, v, d) = *rng.pick(&exits);
    c.glyphs.push(GlyphPart {
        kind: GlyphType::Unbonder,
        u,
        v,
        rot: d as i32,
    });
    Some(c)
}

// Swap one whole pickup-to-release motion, preserving the recipient's
// hardware, and retime the same action across repeated strokes.
fn exchange(s: &Solution, b: &Solution, rng: &mut Rng) -> Option<Solution> {
    let mut c = s.clone();
    let i = rng.int(c.arms.len());
    let a = &mut c.arms[i];
    let donor = &b.arms[rng.int(b.arms.len())];
    if donor.kind != a.kind {
        return None;
    }
    let motion = |t: &str| {
        let spans: Vec<_> = t
            .match_indices('f')
            .filter_map(|(j, _)| {
                let end = j + t[j..].find('r')? + 1;
                (end - j <= 24).then_some(j..end)
            })
            .collect();
        spans
    };
    let (left, right) = (motion(&a.tape), motion(&donor.tape));
    if left.is_empty() || right.is_empty() {
        return None;
    }
    let x = &a.tape[rng.pick(&left).clone()];
    let y = &donor.tape[rng.pick(&right).clone()];
    if x == y {
        return None;
    }
    a.tape = a.tape.replace(x, y);
    Some(c)
}

impl Explore {
    pub fn new(seed: u32) -> Self {
        Self {
            rng: Rng::new(seed),
            pool: vec![],
            seen: FxHashSet::default(),
            trials: 0,
            bridges: 0,
            crosses: 0,
            gains: 0,
            cuts: 0,
        }
    }
    pub fn cells(&self) -> usize {
        self.pool.len()
    }
    pub fn search(
        &mut self,
        p: &Puzzle,
        gen: &mut evo::Evo,
        best: Option<&Best>,
        end: Instant,
    ) -> Option<(Solution, Score)> {
        let rng = &mut self.rng;
        let recent = best.map(|b| b.sol.clone());
        while Instant::now() < end {
            let fresh = recent.is_none() && self.pool.is_empty()
                || rng.chance(if best.is_some() { 0.08 } else { 0.35 });
            let mut s = if fresh {
                if rng.chance(0.5) {
                    let Some(c) = orbit11::invent::machine(p, rng) else {
                        continue;
                    };
                    c
                } else {
                    // Sample using the same geometry and chemistry as the older GA.
                    let Some(c) = gen.random_solution() else {
                        continue;
                    };
                    c
                }
            } else {
                let base = if self.pool.is_empty() || recent.is_some() && rng.chance(0.55) {
                    recent.as_ref()?
                } else {
                    &rng.pick(&self.pool).sol
                };
                if base.arms.is_empty() {
                    continue;
                }
                let i = rng.int(base.arms.len());
                let a = &base.arms[i];
                let k = rng.int(a.tape.len().max(1));
                let op = rng.int(10);
                let child = match op {
                    0 if base.glyphs.len() < 32 => {
                        let c = bridge(p, base, rng);
                        self.bridges += c.is_some() as u64;
                        c
                    }
                    1 if !self.pool.is_empty() => {
                        let c = exchange(base, &rng.pick(&self.pool).sol, rng);
                        self.crosses += c.is_some() as u64;
                        c
                    }
                    2 => apply(base, Edit::Phase(i, *rng.pick(&[-2, -1, 1, 2]))),
                    3 => apply(base, Edit::Set(i, k, layout::rand_instr(rng, a))),
                    4 => apply(base, Edit::Swap(i, k)),
                    5 if base.arms.len() > 1 => apply(base, Edit::ArmDrop(i)),
                    6 if !base.glyphs.is_empty() => {
                        apply(base, Edit::GlyphDrop(rng.int(base.glyphs.len())))
                    }
                    _ => {
                        let mut c = base.clone();
                        for _ in 0..=rng.int(6) {
                            let Some(next) = apply(&c, Edit::Cut(k as i32)) else {
                                break;
                            };
                            c = next;
                        }
                        self.cuts += 1;
                        Some(c)
                    }
                };
                let Some(c) = child else { continue };
                c
            };
            if s.arms.is_empty()
                || s.arms
                    .iter()
                    .any(|a| a.tape.len() > 2048 || a.start > 2048 || !a.tape.is_ascii())
                || !permitted(p, &s)
            {
                continue;
            }
            if self.seen.len() >= 4096 {
                self.seen.clear()
            }
            if !self.seen.insert(machine_hash(&s)) {
                continue;
            }
            if s.outputs.is_empty()
                || s.outputs.first().is_some_and(|o| o.u == 8 && o.v == 0)
                || (fresh && rng.chance(0.5))
            {
                let [m] = p.products.as_slice() else { continue };
                s.outputs.clear();
                let Ok(rt) = compile(
                    p,
                    &s,
                    CompileOpts {
                        partial: true,
                        ..Default::default()
                    },
                ) else {
                    continue;
                };
                let mut st = State::new(&rt, false, false);
                let rots: Vec<_> = (0..6).map(|d| place_molecule(m, 0, 0, d)).collect();
                for _ in 0..(2 * rt.period).min(96) {
                    st.step(&rt, None);
                    if st.err.is_some() {
                        break;
                    }
                    if let Some(o) = orbit::find_output(&st, 0, &rots, &rt.footprint) {
                        s.outputs.push(o);
                        break;
                    }
                }
                if s.outputs.is_empty() {
                    // A provisional port lets partial chemistry compete before
                    // a released product is seen.
                    s.outputs.push(orbit9::io(0, 8, 0));
                }
            }
            self.trials += 1;
            let ceiling = best.map_or(1200, |b| b.score.sum.clamp(256, 12000));
            let ev = evaluate(
                p,
                &s,
                EvalOpts {
                    progress: s.arms.iter().all(|a| a.tape.len() <= 128),
                    max_cycles: ceiling,
                    early_stop: ceiling.min(1600),
                    area: true,
                },
            );
            if ev.compile_error {
                continue;
            }
            if let Some(sc) = ev.score {
                if best.is_none_or(|b| sc.sum < b.score.sum) {
                    self.gains += 1;
                    return Some((s, sc));
                }
            }
            let events = ev.events.unwrap_or_default();
            let bonds = events[GlyphType::Bonder.idx()];
            let cuts = events[GlyphType::Unbonder.idx()];
            let key = (
                (ev.best_asm * 6.) as u8,
                ev.outputs.min(6) as u8,
                bonds.min(4) as u8,
                (cuts > 0) as u8 + 2 * (s.arms.len().min(5) as u8),
            );
            // No incentive to loop forever or manufacture irrelevant bonds.
            let quality = ev.out_frac * 10000.
                + ev.best_asm * 500.
                + ev.best_out * 200.
                + ev.cycles.min(80) as f64 * 0.05
                - travel(&s) as f64 * 0.04
                - solution_cost(&s) as f64 * 0.01;
            let next = Partial {
                key,
                quality,
                sol: s,
            };
            if let Some(old) = self.pool.iter_mut().find(|x| x.key == key) {
                if quality > old.quality || (quality == old.quality && rng.chance(0.1)) {
                    *old = next
                }
            } else if self.pool.len() < 96 {
                self.pool.push(next)
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solvers::orbit9::{arm, io};
    #[test]
    fn temporary_passenger_moves_then_detaches() {
        let m = serde_json::json!({"atoms":[{"el":2,"u":0,"v":0}],"bonds":[]});
        let p: Puzzle =
            serde_json::from_value(serde_json::json!({"reagents":[m,m],"products":[m]})).unwrap();
        let s = Solution {
            arms: vec![
                arm(ArmType::Arm1, 0, 0, 0, "faOardd".into()),
                arm(ArmType::Arm1, 0, 3, 5, "fdra".into()),
            ],
            inputs: vec![io(0, 1, 0), io(1, 1, 2)],
            outputs: vec![io(0, 5, 0)],
            ..Default::default()
        };
        let child = bridge(&p, &s, &mut Rng::new(1)).unwrap();
        let rt = compile(&p, &child, CompileOpts::default()).unwrap();
        let mut st = State::new(&rt, false, true);
        for _ in 0..4 {
            st.step(&rt, None);
        }
        assert!(st.err.is_none());
        assert_eq!(st.ev.unwrap()[GlyphType::Bonder.idx()], 1);
        assert_eq!(st.ev.unwrap()[GlyphType::Unbonder.idx()], 1);
        assert!(st.at(-2, 2).is_some());
    }
}
