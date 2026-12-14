//! Extract independent production lines from resting contacts. A station
//! owns one output and has no implicit dependency on the source board.
use super::*;
use crate::geom::{hex_key, rot_hex};
use rustc_hash::FxHashMap;
use std::hash::Hasher;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Station {
    board: Solution,
    #[serde(default)]
    feeder: bool,
    inputs: Vec<Vec<u8>>,
    output: Vec<u8>,
    #[serde(skip)]
    plan: Vec<Solution>,
}

fn elements(m: &Molecule) -> Vec<u8> {
    let mut v: Vec<_> = m.atoms.iter().map(|a| a.el).collect();
    v.sort_unstable();
    v
}

fn pose(s: &mut Solution, turn: i32, u: i32, v: i32) {
    let shift = |x: i32, y: i32| {
        let (a, b) = rot_hex(x, y, turn);
        (a + u, b + v)
    };
    for a in &mut s.arms {
        (a.u, a.v) = shift(a.u, a.v);
        a.rot = mod6(a.rot + turn);
        if let Some(t) = &mut a.track {
            for h in &mut t.hexes {
                *h = shift(h.0, h.1);
            }
        }
    }
    for g in &mut s.glyphs {
        (g.u, g.v) = shift(g.u, g.v);
        g.rot = mod6(g.rot + turn);
    }
    for i in s.inputs.iter_mut().chain(&mut s.outputs) {
        (i.u, i.v) = shift(i.u, i.v);
        i.rot = mod6(i.rot + turn);
    }
}

impl Station {
    pub(super) fn label(&self) -> String {
        let glyphs: Vec<_> = self.board.glyphs.iter().map(|g| g.kind.name()).collect();
        format!(
            "{}-arm {} · {}",
            self.board.arms.len(),
            if self.feeder { "feeder" } else { "station" },
            if glyphs.is_empty() {
                "delivery".into()
            } else {
                glyphs.join(" + ")
            }
        )
    }
    fn bind(&self, p: &Puzzle, index: usize) -> Option<Solution> {
        let target = elements(p.products.get(index)?);
        if self.output.len() != target.len()
            || self.board.outputs.len() != 1
            || self.inputs.len() != self.board.inputs.len()
        {
            return None;
        }
        let mut s = self.board.clone();
        s.outputs[0].idx = index;
        // A delivery line can substitute an entirely different cargo. For
        // converting lines prefer the original reagent and try shape matches.
        for (port, source) in s.inputs.iter_mut().zip(&self.inputs) {
            let want = if *source == self.output {
                &target
            } else {
                source
            };
            port.idx = p
                .reagents
                .iter()
                .enumerate()
                .filter(|(_, r)| r.atoms.len() == source.len())
                .min_by_key(|(_, r)| elements(r) != *want)?
                .0;
        }
        permitted(p, &s).then_some(s)
    }
    pub(super) fn hash_plan(&self, h: &mut impl Hasher) {
        for line in &self.plan {
            h.write_u64(foundry::retime::machine_hash(line));
        }
    }
    pub(super) fn replay(
        &self,
        p: &Puzzle,
        base: Option<(&Solution, u32)>,
        end: Instant,
        mut trial: Trial,
    ) -> Trial {
        if self.plan.len() != p.products.len() || self.plan.is_empty() {
            return trial;
        }
        let cap = base.map_or(3000, |(_, n)| n.min(12000));
        for spacing in [5, 8, 12, 20] {
            for turn in 0..6 {
                if Instant::now() >= end || trial.checked >= 20 {
                    return trial;
                }
                let mut candidate = Solution::default();
                for (i, line) in self.plan.iter().enumerate() {
                    let mut part = line.clone();
                    pose(
                        &mut part,
                        if i == 0 { 0 } else { turn },
                        spacing * i as i32,
                        0,
                    );
                    candidate.arms.extend(part.arms);
                    candidate.glyphs.extend(part.glyphs);
                    candidate.inputs.extend(part.inputs);
                    candidate.outputs.extend(part.outputs);
                }
                if !permitted(p, &candidate) {
                    return trial;
                }
                trial.checked += 1;
                let result = evaluate(
                    p,
                    &candidate,
                    EvalOpts {
                        max_cycles: cap,
                        early_stop: cap.min(2048),
                        ..Default::default()
                    },
                );
                if let Some(sc) = result.score {
                    if base.is_none_or(|(_, old)| sc.sum < old)
                        && trial.win.as_ref().is_none_or(|(_, old)| sc.sum < old.sum)
                    {
                        trial.win = Some((candidate, sc));
                    }
                }
                if self.plan.len() == 1 {
                    return trial;
                }
            }
        }
        trial
    }
}

impl Book {
    // Bind the primary station first. Fill the other ports from a bounded
    // window of compatible lines. Only the primary gets credit for a win.
    pub(super) fn bind_station(&self, x: &mut Pattern, p: &Puzzle, seed: usize) -> Option<()> {
        let station = x.station.as_mut()?;
        if !(1..=4).contains(&p.products.len()) || p.products.iter().any(|m| !m.open.is_empty()) {
            return None;
        }
        let primary = (0..p.products.len())
            .filter(|&i| station.output.len() == p.products[i].atoms.len())
            .max_by_key(|&i| station.output == elements(&p.products[i]))?;
        for i in 0..p.products.len() {
            let line = if i == primary {
                station.bind(p, i)?
            } else {
                let wanted = elements(&p.products[i]);
                (0..self.len().min(64))
                    .map(|k| &self.entries[(seed % self.len() + k) % self.len()])
                    .filter(|e| e.source != p.id)
                    .filter_map(|e| e.station.as_ref())
                    .filter(|st| st.output == wanted)
                    .find_map(|st| st.bind(p, i))
                    .or_else(|| station.bind(p, i))?
            };
            station.plan.push(line);
        }
        Some(())
    }
}

pub(super) fn eligible(p: &Puzzle, s: &Solution, rt: &Runtime) -> bool {
    !p.production
        && (1..=8).contains(&s.arms.len())
        && (1..=4).contains(&s.outputs.len())
        && (s.arms.len() > 1 || !s.glyphs.is_empty())
        && s.glyphs.len() <= 12
        && s.inputs.len() <= 12
        && rt.period <= 128
        && rt.outputs.iter().all(|o| o.poly.is_none())
        && s.arms
            .iter()
            .all(|a| a.start <= 128 && a.tape.len() <= 128 && !a.kind.wheel())
}

// Atom IDs survive motion and are never reused, unlike the simulator slots.
// A free single-atom handoff can become a temporary output for a feeder test.
#[derive(Default)]
pub(super) struct Handoffs {
    pickups: Vec<(usize, i64, u32)>,
    releases: Vec<(usize, i64, Atom)>,
}
impl Handoffs {
    pub fn pickup(&mut self, arm: usize, t: i64, a: &Atom) {
        if self.pickups.len() < 64 {
            self.pickups.push((arm, t, a.id));
        }
    }
    pub fn release(&mut self, arm: usize, t: i64, a: Atom) {
        if self.releases.len() < 64 && a.b == 0 && a.t == 0 {
            self.releases.push((arm, t, a));
        }
    }
}

pub(super) fn split(
    p: &Puzzle,
    s: &Solution,
    rt: &Runtime,
    trace: &[Touch],
    runner: &str,
    handoffs: &Handoffs,
) -> Vec<Pattern> {
    let mut cells = FxHashMap::<u32, u16>::default();
    for t in trace.iter().filter(|t| t.rest) {
        *cells.entry(t.hex).or_default() |= 1 << t.arm;
    }
    let mask = |u, v| cells.get(&hex_key(u, v)).copied().unwrap_or(0);
    let inputs: Vec<_> = rt
        .inputs
        .iter()
        .map(|v| v.iter().fold(0, |m, c| m | mask(c.u, c.v)))
        .collect();
    let glyphs: Vec<_> = rt
        .glyphs
        .iter()
        .map(|g| g.cells.iter().fold(0, |m, &(u, v)| m | mask(u, v)))
        .collect();
    let outputs: Vec<_> = rt
        .outputs
        .iter()
        .map(|o| o.cells.iter().fold(0, |m, c| m | mask(c.u, c.v)))
        .collect();
    let mut lines = vec![];
    let mut sinks: Vec<_> = outputs
        .iter()
        .enumerate()
        .map(|(i, &arms)| {
            let o = s.outputs[i].clone();
            (arms, p.products[o.idx].clone(), o, None)
        })
        .collect();
    for (arm, t, a) in &handoffs.releases {
        let k = hex_key(a.u, a.v);
        if sinks.len() >= outputs.len() + 4 {
            break;
        }
        if rt.footprint.contains(&k) || sinks.iter().any(|s| s.3 == Some(k)) {
            continue;
        }
        if handoffs
            .pickups
            .iter()
            .any(|(i, u, id)| i != arm && u >= t && *id == a.id)
        {
            let product = Molecule {
                atoms: vec![MolAtom {
                    el: a.el,
                    u: 0,
                    v: 0,
                }],
                ..Default::default()
            };
            sinks.push((1 << arm, product, orbit9::io(0, a.u, a.v), Some(k)));
        }
    }
    for (i, (initial, mol, mut o, cut)) in sinks.into_iter().enumerate() {
        if initial == 0 {
            continue;
        }
        let mut group = initial;
        loop {
            let old = group;
            for m in cells
                .iter()
                .filter_map(|(k, m)| (Some(*k) != cut).then_some(m))
                .chain(&glyphs)
                .chain(&inputs)
            {
                if m & group != 0 {
                    group |= m;
                }
            }
            if old == group {
                break;
            }
        }
        if outputs
            .iter()
            .enumerate()
            .any(|(j, m)| j != i && m & group != 0)
        {
            continue;
        }
        let mut body = Solution::default();
        for (j, a) in s.arms.iter().enumerate() {
            if group & (1 << j) != 0 {
                body.arms.push(a.clone());
            }
        }
        for (g, m) in s.glyphs.iter().zip(&glyphs) {
            if group & m != 0 {
                body.glyphs.push(g.clone());
            }
        }
        for (port, m) in s.inputs.iter().zip(&inputs) {
            if group & m != 0 {
                body.inputs.push(port.clone());
            }
        }
        if body.inputs.is_empty() {
            continue;
        }

        let mut isolated = p.clone();
        isolated.products = vec![mol.clone()];
        let turn = -o.rot;
        let (u, v) = rot_hex(o.u, o.v, turn);
        o.idx = 0;
        body.outputs.push(o);
        pose(&mut body, turn, -u, -v);
        let delay = body.arms.iter().map(|a| a.start).min().unwrap_or(0);
        for a in &mut body.arms {
            a.start -= delay;
        }
        // This rejects unobserved dependencies, missing catalysts and shared timing.
        if !permitted(&isolated, &body)
            || evaluate(
                &isolated,
                &body,
                EvalOpts {
                    max_cycles: 2048,
                    early_stop: 512,
                    ..Default::default()
                },
            )
            .score
            .is_none()
        {
            continue;
        }
        let sources = body
            .inputs
            .iter()
            .map(|i| elements(&p.reagents[i.idx]))
            .collect();
        for (k, port) in body.inputs.iter_mut().enumerate() {
            port.idx = k;
        }
        let line = Station {
            board: body,
            inputs: sources,
            output: elements(&mol),
            feeder: cut.is_some(),
            plan: vec![],
        };
        let mut hash = rustc_hash::FxHasher::default();
        hash.write(&serde_json::to_vec(&line).unwrap());
        lines.push(Pattern {
            moves: format!("station-{:016x}", hash.finish()),
            station: Some(Box::new(line)),
            source: p.id.clone(),
            name: p.name.clone(),
            runner: runner.into(),
            cargo: mol.atoms.len(),
            attempts: 0,
            wins: 0,
            lineage: Lineage::default(),
        });
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn puzzle(id: &str, els: &[u8]) -> Puzzle {
        let mols: Vec<_> = els
            .iter()
            .map(|e| serde_json::json!({"atoms":[{"el":e,"u":0,"v":0}],"bonds":[]}))
            .collect();
        serde_json::from_value(
            serde_json::json!({"id":id,"name":id,"reagents":mols,"products":mols}),
        )
        .unwrap()
    }
    #[test]
    fn separate_lines_rebind_and_recombine() {
        let p = puzzle("source", &[2, 3]);
        let mut s = Solution::default();
        for (i, u) in [0, 6].into_iter().enumerate() {
            s.arms
                .push(orbit9::arm(ArmType::Arm1, u, 0, 0, "fard".into()));
            s.inputs.push(orbit9::io(i, u + 1, 0));
            s.outputs.push(orbit9::io(i, u, 1));
        }
        assert!(evaluate(&p, &s, EvalOpts::stored()).ok);
        let lines: Vec<_> = mine(&p, &s, "orbit")
            .into_iter()
            .filter(|x| x.station.is_some())
            .collect();
        assert_eq!(lines.len(), 2);
        let mut b = Book::default();
        b.learn(lines, false);
        let b: Book = serde_json::from_slice(&serde_json::to_vec(&b).unwrap()).unwrap();
        for els in [&[4][..], &[3, 2][..]] {
            let target = puzzle("new", els);
            let (x, _) = b.propose(&target, 0, 0, false).unwrap();
            let (sol, sc) = transfer(&target, &x, None, Instant::now() + Duration::from_secs(1))
                .win
                .unwrap();
            assert_eq!(sol.arms.len(), els.len());
            assert_eq!(
                evaluate(&target, &sol, EvalOpts::stored())
                    .score
                    .unwrap()
                    .sum,
                sc.sum
            );
        }
        let mut locked = puzzle("locked", &[4]);
        locked.parts_available = Some(0.);
        assert!(b.propose(&locked, 0, 0, false).is_none());
        assert!(b.propose(&p, 0, 0, false).is_none());
    }
    #[test]
    fn splits_at_single_atom_handoff() {
        let p = puzzle("chain", &[2]);
        let mut next = orbit9::arm(ArmType::Arm1, 0, 2, 4, "fard".into());
        next.start = 2;
        let s = Solution {
            arms: vec![orbit9::arm(ArmType::Arm1, 0, 0, 0, "fard".into()), next],
            inputs: vec![orbit9::io(0, 1, 0)],
            outputs: vec![orbit9::io(0, 1, 1)],
            ..Default::default()
        };
        let result = evaluate(&p, &s, EvalOpts::stored());
        assert!(result.ok, "{:?}", result.err);
        let lines = mine(&p, &s, "orbit");
        assert!(lines.iter().any(|x| x
            .station
            .as_ref()
            .is_some_and(|s| s.feeder && s.board.arms.len() == 1)));
    }
    #[test]
    fn calcifier_keeps_processing_glyph() {
        let mut p = puzzle("calc", &[2]);
        p.products[0].atoms[0].el = SALT;
        let s = shuttle(&p, "aa", 0, 1, 0).unwrap();
        assert!(evaluate(&p, &s, EvalOpts::stored()).ok);
        let mut b = Book::default();
        b.learn(
            mine(&p, &s, "orbit")
                .into_iter()
                .filter(|x| x.station.is_some())
                .collect(),
            false,
        );
        assert_eq!(b.len(), 1);
        p.id = "new".into();
        p.reagents[0].atoms[0].el = 3;
        let (x, _) = b.propose(&p, 0, 0, false).unwrap();
        let (sol, _) = transfer(&p, &x, None, Instant::now() + Duration::from_secs(1))
            .win
            .unwrap();
        assert_eq!(sol.glyphs[0].kind, GlyphType::Calc);
        p.products[0].atoms[0].el = 5;
        let (x, _) = b.propose(&p, 0, 0, false).unwrap();
        assert!(
            transfer(&p, &x, None, Instant::now() + Duration::from_secs(1))
                .win
                .is_none()
        );
    }
}
