//! Two reusable bonding edges. The carrier builds the six spokes in three
//! double turns, shifts the pivot, then closes the six outer triangles.
//! Coordinates are relative to the first assembly centre.
use super::*;
use crate::geom::{mod6, rot_hex, DIRS};
use crate::solvers::orbit9::{arm, io};

pub fn symmetry(m: &Molecule) -> (usize, usize) {
    if m.atoms.is_empty() || m.atoms.len() > 128 {
        return (0, 0);
    }
    let mut degree = vec![0; m.atoms.len()];
    for b in &m.bonds {
        degree[b.i] += 1;
        degree[b.j] += 1;
    }
    let cells = place_molecule(m, 0, 0, 0);
    degree
        .iter()
        .enumerate()
        .map(|(i, &d)| {
            let h = cells[i];
            let order = (0..6)
                .filter(|&k| {
                    cells.iter().all(|c| {
                        let (x, y) = rot_hex(c.u - h.u, c.v - h.v, k);
                        cells.iter().any(|a| {
                            a.u == h.u + x
                                && a.v == h.v + y
                                && a.el == c.el
                                && a.b == crate::geom::rot_mask(c.b, k)
                                && a.t == crate::geom::rot_tri(c.t, k)
                        })
                    })
                })
                .count();
            (order, d)
        })
        .max()
        .unwrap_or_default()
}

fn metal_angle(el: u8) -> Option<i32> {
    let i = [TIN, LEAD, GOLD, SILVER, COPPER, IRON]
        .iter()
        .position(|&x| x == el)?;
    Some(mod6(1 - i as i32))
}

// A product pose fixes the order of the metal stream. Raw quicksilver
// enters between these pickups. Reject impossible feeds before simulation.
fn stream(cells: &[Cell], h: Cell) -> Option<Vec<i32>> {
    let at = |x: i32, y: i32| {
        cells
            .iter()
            .find(|c| c.u == h.u + x && c.v == h.v + y)
            .map(|c| c.el)
    };
    let mut seq = vec![metal_angle(h.el)?];
    for radius in 1..=2 {
        for j in 0..6 {
            let (x, y) = DIRS[(j + if radius == 1 { 0 } else { 5 }) % 6];
            let el = at(x * radius, y * radius)?;
            if j % 2 == 0 {
                if el != QS {
                    return None;
                }
            } else {
                seq.push(metal_angle(el)?)
            }
        }
    }
    for j in 0..6 {
        let (x, y) = rot_hex(-1, -1, -j);
        seq.push(metal_angle(at(x, y)?)?);
    }
    Some(seq)
}

fn feeder(
    target: (i32, i32),
    len: i32,
    rot: i32,
    delta: i32,
    strokes: usize,
    start: i32,
) -> (ArmPart, (i32, i32)) {
    let (x, y) = DIRS[mod6(rot + delta) as usize];
    let (u, v) = (target.0 - len * x, target.1 - len * y);
    let (du, dv) = DIRS[mod6(rot) as usize];
    let mut a = arm(
        ArmType::Arm1,
        u,
        v,
        rot,
        orbit9::stroke(delta, 0, true).repeat(strokes),
    );
    a.start = start;
    a.len = len;
    (a, (u + len * du, v + len * dv))
}

pub fn board(p: &Puzzle) -> Option<Solution> {
    let [m] = p.products.as_slice() else {
        return None;
    };
    if m.atoms.len() <= 7 {
        return spokes(p, m);
    }
    if m.atoms.len() != 19 || m.bonds.len() != 24 || m.bonds.iter().any(|b| b.triplex) {
        return None;
    }
    let input = p
        .reagents
        .iter()
        .position(|r| r.atoms.len() == 1 && r.atoms[0].el == QS)?;
    let mut best = None;
    for rot in 0..6 {
        let cells = place_molecule(m, 0, 0, rot);
        for &h in cells.iter().filter(|a| a.b.count_ones() == 6) {
            let Some(sequence) = stream(&cells, h) else {
                continue;
            };
            let mut wheel = arm(ArmType::Ravari, -5, 1, sequence[0], String::new());
            wheel.start = 3;
            for (i, &from) in sequence.iter().enumerate() {
                let turn = orbit::turn(sequence[(i + 1) % sequence.len()] - from, 6);
                if !turn.is_empty() {
                    while wheel.tape.len() < 4 * i {
                        wheel.tape.push('O')
                    }
                    wheel.tape += &turn;
                }
            }
            // One return slot beyond the theoretical 4 ticks per metal.
            let (mut raw, source) = feeder((-1, 0), 3, 3, 1, 6, 6);
            raw.tape.pop();
            raw.tape.push('a');
            while raw.tape.len() < 4 * (sequence.len() - 1) {
                raw.tape.push('O')
            }
            raw.tape += "fqrdd";
            let (metals, _) = feeder((-1, 0), 2, 2, -1, sequence.len() - 1, 7);
            let mut pivot = arm(ArmType::Arm1, 0, -3, 2, "fd".into());
            pivot.len = 3;
            pivot.start = 4;
            pivot.track = Some(Track {
                hexes: vec![(0, -3), (1, -3), (1, -4)],
            });
            for i in 0..6 {
                pivot.tape += if i % 3 == 2 { "OOeg" } else { "OOee" };
            }
            pivot.tape += &"OOOq".repeat(6);
            pivot.tape += "rag";
            for len in 1..=3 {
                for angle in 0..6 {
                    for delta in [-1, 1] {
                        let (feed, pick) = feeder((-3, 2), len, angle, delta, sequence.len(), 0);
                        if pick != source {
                            continue;
                        }
                        let station = |kind, u, v, rot| GlyphPart { kind, u, v, rot };
                        let mut output = io(0, 3 - h.u, -2 - h.v);
                        output.rot = rot;
                        let s = Solution {
                            arms: vec![
                                raw.clone(),
                                metals.clone(),
                                feed,
                                pivot.clone(),
                                wheel.clone(),
                            ],
                            inputs: vec![io(
                                input,
                                source.0 - p.reagents[input].atoms[0].u,
                                source.1 - p.reagents[input].atoms[0].v,
                            )],
                            outputs: vec![output],
                            glyphs: vec![
                                station(GlyphType::Prolif, -4, 1, 0),
                                station(GlyphType::Bonder, -1, 0, 0),
                                station(GlyphType::Bonder, -1, -1, 5),
                            ],
                            ..Default::default()
                        };
                        if permitted(p, &s) {
                            if let Some(sc) = evaluate(p, &s, EvalOpts::stored()).score {
                                if best.as_ref().is_none_or(|(sum, _)| sc.sum < *sum) {
                                    best = Some((sc.sum, s));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    best.map(|(_, s)| s)
}

// Derive a pivot program from the gaps between consecutive spokes.
// Unlike the two-ring line, the search has no fixed arm locations or
// exit pose. It finds the port only after releasing the completed part.
fn spokes(p: &Puzzle, m: &Molecule) -> Option<Solution> {
    let n = m.bonds.len();
    if !(2..=6).contains(&n) || m.atoms.len() != n + 1 || m.bonds.iter().any(|b| b.triplex) {
        return None;
    }
    let cells = place_molecule(m, 0, 0, 0);
    let hub = cells.iter().find(|c| c.b.count_ones() == n as u32)?;
    let source = |el| {
        p.reagents
            .iter()
            .position(|r| r.atoms.len() == 1 && r.atoms[0].el == el)
    };
    let centre = source(hub.el)?;
    let mut tips = cells.iter().filter(|a| a.b.count_ones() == 1);
    let label = tips.next()?.el;
    if tips.any(|a| a.el != label) {
        return None;
    }
    let leaf = source(label)?;
    let mut dirs: Vec<i32> = (0..6).filter(|i| hub.b & (1 << i) != 0).collect();
    // Omit the largest gap. Every smaller gap fits the four-cycle feeder.
    let gap = (0..n).max_by_key(|&i| mod6(dirs[(i + 1) % n] - dirs[i]))?;
    dirs.rotate_left((gap + 1) % n);
    let mut spin = String::from("OO");
    for w in dirs.windows(2) {
        let d = mod6(w[1] - w[0]) as usize;
        spin += &"e".repeat(d);
        spin += &"O".repeat(4 - d);
    }
    let rotations: Vec<_> = (0..6).map(|d| place_molecule(m, 0, 0, d)).collect();
    let mut best = None;
    let input = |idx: usize, xy: (i32, i32)| {
        let a = &p.reagents[idx].atoms[0];
        io(idx, xy.0 - a.u, xy.1 - a.v)
    };
    for len in [2, 3, 1] {
        for rot in 0..6 {
            for entry in [-1, 1] {
                let (mut holder, src) = feeder((0, 0), len, rot, entry, 1, 0);
                holder.tape.truncate(2);
                holder.tape += &spin;
                holder.tape += &orbit::turn(entry, 6);
                holder.tape.push('r');
                holder.tape += &orbit::turn(-2 * entry, 6);
                for r in 0..6 {
                    for delta in [-1, 1] {
                        let (feed, pick) = feeder((1, 0), 1, r, delta, n, 2);
                        let mut s = Solution {
                            arms: vec![holder.clone(), feed],
                            inputs: vec![input(centre, src), input(leaf, pick)],
                            glyphs: vec![GlyphPart {
                                kind: GlyphType::Bonder,
                                u: 0,
                                v: 0,
                                rot: 0,
                            }],
                            ..Default::default()
                        };
                        if !permitted(p, &s) {
                            continue;
                        }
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
                        for _ in 0..rt.period {
                            st.step(&rt, None);
                            if st.err.is_some() {
                                break;
                            }
                            if st.cycle < 4 * n as u32 {
                                continue;
                            }
                            if let Some(o) = orbit::find_output(&st, 0, &rotations, &rt.footprint) {
                                s.outputs.push(o);
                                if let Some(sc) = evaluate(p, &s, EvalOpts::default()).score {
                                    if best.as_ref().is_none_or(|(sum, _)| sc.sum < *sum) {
                                        best = Some((sc.sum, s));
                                    }
                                }
                                break;
                            }
                        }
                    }
                }
            }
        }
        if best.is_some() {
            break;
        }
    }
    best.map(|(_, s)| s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_spoke_products() {
        for n in [2, 3, 4, 5, 6] {
            let mut p:Puzzle=serde_json::from_value(serde_json::json!({"reagents":[{"atoms":[{"el":2,"u":0,"v":0}],"bonds":[]},{"atoms":[{"el":3,"u":0,"v":0}],"bonds":[]}],"products":[{"atoms":[{"el":2,"u":0,"v":0}],"bonds":[]}]})).unwrap();
            let m = &mut p.products[0];
            for i in 0..n {
                let (u, v) = DIRS[i * 6 / n];
                m.atoms.push(MolAtom { el: 3, u, v });
                m.bonds.push(Bond {
                    i: 0,
                    j: i + 1,
                    triplex: false,
                    colors: 0,
                });
            }
            assert_eq!(symmetry(m).1, n);
            let s = board(&p).unwrap_or_else(|| panic!("no board for {n} spokes"));
            assert!(evaluate(&p, &s, EvalOpts::default()).ok);
        }
    }
}
