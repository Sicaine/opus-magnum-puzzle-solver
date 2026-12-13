//! Compile a product tree into concurrent single-gripper programs.
//! The carrier holds the root. Feeder arms deliver to fixed bonder sockets.
//! Scheduling predicts delivery times only. The simulator decides legality.
use super::*;
use crate::geom::{dir_of, mod6, rot_hex, Rng, DIRS};
type Hex = (i32, i32);
fn shift(p: Hex, d: i32, len: i32) -> Hex {
    let (u, v) = DIRS[mod6(d) as usize];
    (p.0 + u * len, p.1 + v * len)
}
fn turns(n: i32) -> String {
    (if n < 0 { "d" } else { "a" }).repeat(n.unsigned_abs() as usize)
}
fn shortest(n: i32) -> i32 {
    mod6(n + 2) - 2
}
fn wait(tape: &mut String, n: usize) {
    if n > tape.len() {
        tape.push_str(&"O".repeat(n - tape.len()));
    }
}

#[derive(Clone, Copy)]
struct Edge {
    parent: usize,
    child: usize,
    dir: i32,
}
struct Plan {
    root: usize,
    edges: Vec<Edge>,
}
pub struct Assembly {
    plans: Vec<Plan>,
    bends: Vec<Bend>,
    rng: Rng,
    pub attempts: u64,
    pub verified: u64,
}
impl Assembly {
    pub fn new(b: &Base, seed: u32) -> Option<Self> {
        Self::plans(b, seed, false)
    }

    pub fn extended(b: &Base, seed: u32) -> Option<Self> {
        Self::plans(b, seed, true)
    }

    fn plans(b: &Base, seed: u32, extended: bool) -> Option<Self> {
        let p = &b.p;
        if p.products.len() != 1 || !b.an.arm_types.contains(&ArmType::Arm1) {
            return None;
        }
        let m = &p.products[0];
        let n = m.atoms.len();
        let bends = bends(p, &b.an);
        if !bends.is_empty() {
            return Some(Self {
                plans: vec![],
                bends,
                rng: Rng::new(seed),
                attempts: 0,
                verified: 0,
            });
        }
        if extended
            && n == 1
            && is_metal(m.atoms[0].el)
            && b.an.allowed(GlyphType::Proj)
            && p.reagents
                .iter()
                .any(|m| m.atoms.len() == 1 && m.atoms[0].el == QS)
        {
            return Some(Self {
                plans: vec![Plan {
                    root: 0,
                    edges: vec![],
                }],
                bends,
                rng: Rng::new(seed),
                attempts: 0,
                verified: 0,
            });
        }
        if !(2..=13).contains(&n)
            || !(m.bonds.len() == n - 1 || (extended && m.bonds.len() == n))
            || m.bonds.iter().any(|e| e.triplex)
            || !b.an.allowed(GlyphType::Bonder)
        {
            return None;
        }
        if m.atoms.iter().any(|a| {
            !p.reagents.iter().any(|r| {
                r.atoms.len() == 1
                    && (r.atoms[0].el == a.el
                        || (a.el == SALT
                            && is_cardinal(r.atoms[0].el)
                            && b.an.allowed(GlyphType::Calc))
                        || (is_metal(a.el)
                            && is_metal(r.atoms[0].el)
                            && r.atoms[0].el > a.el
                            && b.an.allowed(GlyphType::Proj)))
            })
        }) {
            return None;
        }
        let mut plans = vec![];
        for root in 0..n {
            let mut depth = vec![usize::MAX; n];
            depth[root] = 0;
            let mut edges = vec![];
            for level in 0..2 {
                for e in &m.bonds {
                    for (i, j) in [(e.i, e.j), (e.j, e.i)] {
                        if depth[i] != level || depth[j] != usize::MAX {
                            continue;
                        }
                        let (a, c) = (&m.atoms[i], &m.atoms[j]);
                        let dir = dir_of(c.u - a.u, c.v - a.v)? as i32;
                        depth[j] = level + 1;
                        edges.push(Edge {
                            parent: i,
                            child: j,
                            dir,
                        });
                    }
                }
            }
            if edges.len() == n - 1 {
                plans.push(Plan { root, edges });
            }
        }
        if plans.is_empty() {
            return None;
        }
        Some(Self {
            plans,
            bends,
            rng: Rng::new(seed ^ 0xfabc0031),
            attempts: 0,
            verified: 0,
        })
    }

    pub fn candidate(&mut self, b: &Base) -> Option<Solution> {
        self.attempts += 1;
        if self.bends.is_empty() {
            let plan = self.rng.pick(&self.plans);
            construct(&b.p, &b.an, plan, &mut self.rng)
        } else {
            let plan = self.rng.pick(&self.bends);
            bend(&b.p, plan, &mut self.rng)
        }
    }

    pub fn probe(&mut self, b: &mut Base) {
        let Some(sol) = self.candidate(b) else {
            return;
        };
        if let Some(score) = b.eval(&sol).score {
            self.verified += 1;
            b.record(&sol, score, "orbit v4: assembly");
        }
    }
}

// One reusable feeder per (socket, element). Signed rotation from input
// to socket is also the time needed to return after dropping.
struct Route {
    el: u8,
    dest: Hex,
    arm: usize,
    swing: i32,
    shared: bool,
    projection: Option<(usize, i32, u8)>,
}
fn route(
    p: &Puzzle,
    an: &Analysis,
    sol: &mut Solution,
    rng: &mut Rng,
    el: u8,
    dest: Hex,
    carrier: bool,
) -> Option<Route> {
    let mut inputs = vec![];
    let mut used = vec![];
    for (i, m) in p.reagents.iter().enumerate() {
        if m.atoms.len() != 1 {
            continue;
        }
        let source = m.atoms[0].el;
        if source == el || (el == SALT && is_cardinal(source) && an.allowed(GlyphType::Calc)) {
            if sol.inputs.iter().any(|part| part.idx == i) {
                used.push(i);
            } else {
                inputs.push(i);
            }
        } else if is_metal(el)
            && is_metal(source)
            && source > el
            && an.allowed(GlyphType::Proj)
            && !sol.inputs.iter().any(|part| part.idx == i)
        {
            inputs.push(i);
        }
    }
    if inputs.is_empty() {
        inputs = used;
    }
    if inputs.is_empty() {
        return None;
    }
    let idx = *rng.pick(&inputs);
    let convert = p.reagents[idx].atoms[0].el != el;
    let prior = sol.inputs.iter().find(|x| x.idx == idx);
    let shared = prior.is_some();
    let len = if rng.chance(0.5) { 1 } else { rng.range(2, 3) };
    let facing = if carrier {
        rng.range(-1, 1)
    } else {
        rng.range(2, 4)
    };
    let base = shift(dest, facing, -len);
    let swing = if convert {
        rng.range(2, 3)
    } else if rng.chance(0.7) {
        1
    } else {
        rng.range(2, 3)
    };
    let swing = if rng.chance(0.5) { swing } else { -swing };
    let atom = &p.reagents[idx].atoms[0];
    let (base, len, rot, swing) = if let Some(part) = prior {
        // Reuse a physical input instead of duplicating a reagent. Find a
        // circle containing both that input and this assembly socket.
        let input = (part.u + atom.u, part.v + atom.v);
        let mut choices = vec![];
        for radius in 1..=3 {
            for d in 0..6 {
                let b = shift(dest, d, -radius);
                for k in [-3i32, -2, -1, 1, 2, 3] {
                    if convert && k.abs() < 2 {
                        continue;
                    }
                    if shift(b, d - k, radius) == input {
                        choices.push((b, radius, mod6(d - k), k));
                    }
                }
            }
        }
        if choices.is_empty() {
            return None;
        }
        *rng.pick(&choices)
    } else {
        let rot = mod6(facing - swing);
        let (x, y) = shift(base, rot, len);
        sol.inputs.push(IoPart {
            idx,
            u: x - atom.u,
            v: y - atom.v,
            rot: 0,
        });
        (base, len, rot, swing)
    };
    let mut projection = None;
    if convert {
        let (u, v) = shift(base, rot + swing.signum(), len);
        if el == SALT {
            sol.glyphs.push(GlyphPart {
                kind: GlyphType::Calc,
                u,
                v,
                rot: 0,
            });
        } else {
            // The metal pauses after its first swing. A dedicated arm
            // deposits one quicksilver for each required promotion.
            let d = rng.range(0, 5);
            let q = shift((u, v), d, -1);
            sol.glyphs.push(GlyphPart {
                kind: GlyphType::Proj,
                u: q.0,
                v: q.1,
                rot: d,
            });
            let aux = route(p, an, sol, rng, QS, q, false)?;
            projection = Some((aux.arm, aux.swing, atom.el - el));
        }
    }
    let arm = sol.arms.len();
    sol.arms.push(ArmPart {
        kind: ArmType::Arm1,
        u: base.0,
        v: base.1,
        rot,
        len,
        start: 0,
        tape: String::new(),
        track: None,
    });
    Some(Route {
        el,
        dest,
        arm,
        swing,
        shared,
        projection,
    })
}

// Schedule a delivery as late as possible without stalling the carrier.
// Return motion on a feeder overlaps the next assembly step.
fn deliver(sol: &mut Solution, r: &Route, earliest: usize) -> usize {
    let travel = 1 + r.swing.unsigned_abs() as usize;
    let mut start = sol.arms[r.arm]
        .tape
        .len()
        .max(earliest.saturating_sub(travel));
    if r.shared {
        start += 1;
    }
    let mut delay = 0;
    if let Some((i, k, count)) = r.projection {
        let qs = &mut sol.arms[i].tape;
        let trip = 1 + k.unsigned_abs() as usize;
        let mut ready = start + 2;
        for _ in 0..count {
            wait(qs, ready.saturating_sub(trip));
            qs.push('f');
            qs.push_str(&turns(k));
            ready = qs.len();
            qs.push('r');
            qs.push_str(&turns(-k));
        }
        delay = ready - (start + 2);
    }
    let tape = &mut sol.arms[r.arm].tape;
    wait(tape, start);
    tape.push('f');
    tape.push_str(&turns(r.swing.signum()));
    wait(tape, start + 2 + delay);
    tape.push_str(&turns(r.swing - r.swing.signum()));
    tape.len()
}

fn construct(p: &Puzzle, an: &Analysis, plan: &Plan, rng: &mut Rng) -> Option<Solution> {
    let m = &p.products[0];
    let root = &m.atoms[plan.root];
    let mut sol = Solution::default();
    let carrier = route(p, an, &mut sol, rng, root.el, (0, 0), true)?;
    if plan.edges.is_empty() {
        deliver(&mut sol, &carrier, 0);
        let tape = &mut sol.arms[carrier.arm].tape;
        tape.push('r');
        tape.push_str(&turns(-carrier.swing));
        sol.outputs.push(IoPart {
            idx: 0,
            u: -root.u,
            v: -root.v,
            rot: 0,
        });
        return Some(sol);
    }
    sol.glyphs.push(GlyphPart {
        kind: GlyphType::Bonder,
        u: 0,
        v: 0,
        rot: 0,
    });
    deliver(&mut sol, &carrier, 0);
    let mut main = std::mem::take(&mut sol.arms[carrier.arm].tape);
    let mut feeders: Vec<Route> = vec![];
    let mut angle = None;
    let mut edges = plan.edges.clone();
    rng.shuffle(&mut edges);
    edges.sort_by_key(|e| e.parent != plan.root);
    let mut secondary = None;
    for e in edges {
        let (dest, orientation) = if e.parent == plan.root {
            ((1, 0), mod6(-e.dir))
        } else {
            // Rotate the parent onto a second bonder outside the root.
            let parent = &m.atoms[e.parent];
            let d = dir_of(parent.u - root.u, parent.v - root.v)? as i32;
            let socket = *secondary.get_or_insert_with(|| rng.range(1, 5));
            let (u, v) = shift((0, 0), socket, 1);
            let rot = mod6(e.dir + socket - d);
            let dest = shift((u, v), rot, 1);
            if sol.glyphs.iter().all(|g| g.u != u || g.v != v) {
                sol.glyphs.push(GlyphPart {
                    kind: GlyphType::Bonder,
                    u,
                    v,
                    rot,
                });
            } else if !sol
                .glyphs
                .iter()
                .any(|g| g.kind == GlyphType::Bonder && (g.u, g.v, g.rot) == (u, v, rot))
            {
                return None;
            }
            (dest, mod6(socket - d))
        };
        if let Some(old) = angle {
            let d = shortest(orientation - old);
            main.push_str(&(if d >= 0 { "q" } else { "e" }).repeat(d.unsigned_abs() as usize));
        }
        angle = Some(orientation);
        let el = m.atoms[e.child].el;
        if !feeders.iter().any(|f| f.dest == dest && f.el == el) {
            feeders.push(route(p, an, &mut sol, rng, el, dest, false)?);
        }
        let f = feeders.iter().find(|f| f.dest == dest && f.el == el)?;
        let end = deliver(&mut sol, f, main.len());
        let tape = &mut sol.arms[f.arm].tape;
        tape.push('r');
        tape.push_str(&turns(-f.swing));
        wait(&mut main, end);
    }
    // A feeder can release during the carrier's next motion. Return every
    // arm to its input before the shared period repeats.
    let exit = if rng.chance(0.5) { -1 } else { 1 } * rng.range(1, 3);
    // A non-tree bond can close on a separate socket during the exit arc.
    // The full simulator rejects any earlier accidental activation.
    for bond in &m.bonds {
        if plan.edges.iter().any(|e| {
            (e.parent, e.child) == (bond.i, bond.j) || (e.parent, e.child) == (bond.j, bond.i)
        }) {
            continue;
        }
        if exit.abs() < 2 {
            return None;
        }
        let k = exit.signum();
        let arm = &sol.arms[carrier.arm];
        let (x, y) = shift((arm.u, arm.v), arm.rot + carrier.swing + k, arm.len);
        let (a, b) = (&m.atoms[bond.i], &m.atoms[bond.j]);
        let rot = mod6(angle? + k);
        let (u, v) = rot_hex(a.u - root.u, a.v - root.v, rot);
        sol.glyphs.push(GlyphPart {
            kind: GlyphType::Bonder,
            u: x + u,
            v: y + v,
            rot: mod6(rot + dir_of(b.u - a.u, b.v - a.v)? as i32),
        });
    }
    main.push_str(&turns(exit));
    main.push('r');
    main.push_str(&turns(shortest(-exit - carrier.swing)));
    let arm = &mut sol.arms[carrier.arm];
    arm.tape = main;
    let (u, v) = shift((arm.u, arm.v), arm.rot + carrier.swing + exit, arm.len);
    let rot = mod6(angle? + exit);
    let (du, dv) = rot_hex(root.u, root.v, rot);
    sol.outputs.push(IoPart {
        idx: 0,
        u: u - du,
        v: v - dv,
        rot,
    });
    Some(sol)
}

// A triatomic chain can be bent by cutting one end away, moving the
// remaining pair and returning the detached atom from another direction.
struct Bend {
    input: usize,
    center: usize,
    input_rot: i32,
    target: usize,
    fixed: i32,
    loose: i32,
    close_ring: bool,
}
fn direction(m: &Molecule, i: usize, j: usize) -> Option<i32> {
    let (a, b) = (&m.atoms[i], &m.atoms[j]);
    dir_of(b.u - a.u, b.v - a.v).map(|d| d as i32)
}
fn forks(m: &Molecule) -> Vec<(usize, usize, usize)> {
    if m.atoms.len() != 3 || m.bonds.iter().any(|e| e.triplex) {
        return vec![];
    }
    let mut result = vec![];
    for i in 0..3 {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        if [j, k].iter().all(|&x| {
            m.bonds
                .iter()
                .any(|e| (e.i, e.j) == (i, x) || (e.i, e.j) == (x, i))
        }) {
            result.extend([(i, j, k), (i, k, j)]);
        }
    }
    result
}
fn bends(p: &Puzzle, an: &Analysis) -> Vec<Bend> {
    let out = &p.products[0];
    let mut plans = vec![];
    if !an.allowed(GlyphType::Unbonder) || !an.allowed(GlyphType::Bonder) {
        return plans;
    }
    for (input, m) in p.reagents.iter().enumerate() {
        if m.bonds.len() != 2 || m == out {
            continue;
        }
        for (center, a, b) in forks(m) {
            let Some(d) = direction(m, center, b) else {
                continue;
            };
            if direction(m, center, a) != Some(mod6(d + 3)) {
                continue;
            }
            for (target, j, k) in forks(out) {
                if [center, a, b].map(|i| m.atoms[i].el) != [target, j, k].map(|i| out.atoms[i].el)
                {
                    continue;
                }
                let (Some(fixed), Some(loose)) =
                    (direction(out, target, j), direction(out, target, k))
                else {
                    continue;
                };
                plans.push(Bend {
                    input,
                    center,
                    input_rot: mod6(-d),
                    target,
                    fixed,
                    loose,
                    close_ring: out.bonds.len() == 3,
                });
            }
        }
    }
    plans
}

fn pose(idx: usize, anchor: &MolAtom, at: Hex, rot: i32) -> IoPart {
    let (u, v) = rot_hex(anchor.u, anchor.v, rot);
    IoPart {
        idx,
        u: at.0 - u,
        v: at.1 - v,
        rot: mod6(rot),
    }
}

fn bend(p: &Puzzle, plan: &Bend, rng: &mut Rng) -> Option<Solution> {
    // At the cut the gripped centre is (0,0), the loose end (1,0).
    let len = rng.range(1, 3);
    let at = rng.range(0, 5);
    let base = shift((0, 0), at, -len);
    let enter = *rng.pick(&[-2, -1, 1, 2]);
    let move_by = *rng.pick(&[-2, -1, 1, 2]);
    let joint = shift(base, at + move_by, len);
    let orientation = mod6(3 + move_by - plan.fixed);
    let socket = mod6(orientation + plan.loose);
    let dest = shift(joint, socket, 1);
    let mut choices = vec![];
    for radius in 1..=3 {
        for rot in 0..6 {
            let b = shift((1, 0), rot, -radius);
            for k in [-3, -2, -1, 1, 2, 3] {
                if shift(b, rot + k, radius) == dest {
                    choices.push((b, rot, k, radius));
                }
            }
        }
    }
    if choices.is_empty() {
        return None;
    }
    let (helper, rot, k, radius) = *rng.pick(&choices);
    let mut main = String::from("f") + &turns(enter);
    let mut side = "O".repeat(main.len()) + "f";
    main.push_str(&turns(move_by));
    side.push_str(&turns(k));
    wait(&mut main, side.len());
    side.push('r');
    side.push_str(&turns(-k));
    let mut glyphs = vec![
        GlyphPart {
            kind: GlyphType::Unbonder,
            u: 0,
            v: 0,
            rot: 0,
        },
        GlyphPart {
            kind: GlyphType::Bonder,
            u: joint.0,
            v: joint.1,
            rot: socket,
        },
    ];
    let exit: i32 = *rng.pick(&[-3, -2, -1, 1, 2, 3]);
    if plan.close_ring {
        if exit.abs() < 2 {
            return None;
        }
        let step = exit.signum();
        let c = shift(base, at + move_by + step, len);
        let a = shift(c, 3 + move_by + step, 1);
        let b = shift(c, socket + step, 1);
        glyphs.push(GlyphPart {
            kind: GlyphType::Bonder,
            u: a.0,
            v: a.1,
            rot: dir_of(b.0 - a.0, b.1 - a.1)? as i32,
        });
    }
    main.push_str(&turns(exit));
    main.push('r');
    main.push_str(&turns(shortest(-enter - move_by - exit)));
    let input = pose(
        plan.input,
        &p.reagents[plan.input].atoms[plan.center],
        shift(base, at - enter, len),
        plan.input_rot - enter,
    );
    let output = pose(
        0,
        &p.products[0].atoms[plan.target],
        shift(base, at + move_by + exit, len),
        orientation + exit,
    );
    Some(Solution {
        arms: vec![
            ArmPart {
                kind: ArmType::Arm1,
                u: base.0,
                v: base.1,
                rot: mod6(at - enter),
                len,
                start: 0,
                tape: main,
                track: None,
            },
            ArmPart {
                kind: ArmType::Arm1,
                u: helper.0,
                v: helper.1,
                rot,
                len: radius,
                start: 0,
                tape: side,
                track: None,
            },
        ],
        glyphs,
        inputs: vec![input],
        outputs: vec![output],
        ..Solution::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{files::*, rl::*};

    #[test]
    fn concurrent_programs_export_and_replay_through_the_policy() {
        let puzzles = leaderboard_puzzles(include_str!("../../../../src/leaderboard.json"));
        for (name, arms) in [
            ("Water Purifier", 2),
            ("Precision Machine Oil", 3),
            ("Connect the Dots", 4),
        ] {
            let p = &puzzles.iter().find(|(p, _)| p.name == name).unwrap().0;
            let mut b = Base::new(p, 12345);
            let mut asm = Assembly::new(&b, 12345).unwrap();
            for _ in 0..12000 {
                asm.probe(&mut b);
                if b.best.is_some() {
                    break;
                }
            }
            let best = b.best.as_ref().expect(name);
            assert_eq!(best.sol.arms.len(), arms);
            let bytes = write_solution(p, &best.sol, "test", Some(&best.score));
            let (sol, _) = to_solution(p, &parse_solution(&bytes).unwrap()).unwrap();
            let ep = demo_from_solution(&p.id, p, &sol, 96, 1., SRC_SOLVER).unwrap();
            assert_eq!(ep.exec.last(), Some(&b'!'), "{name}");
            let mut env = Env::new(ep.task.clone(), 96);
            for (i, &ins) in ep.exec.iter().enumerate() {
                let a = action_index(ins);
                assert!(env.legal_mask()[a], "{name} step {i} {}", ins as char);
                env.step(a);
            }
            assert!(env.outcome.as_ref().unwrap().ok, "{name}");
        }
    }
}
