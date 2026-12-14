//! Assemble a machine before consulting the requested product. Sample the
//! two endpoints of a bond first, then fit a feeder and a carrier around it.
use super::*;
use crate::geom::{mod6, DIRS};
use crate::solvers::orbit9::{arm, io};

fn offset(h: (i32, i32), d: i32) -> (i32, i32) {
    let (u, v) = DIRS[mod6(d) as usize];
    (h.0 + u, h.1 + v)
}
pub fn machine(p: &Puzzle, rng: &mut Rng) -> Option<Solution> {
    let ids: Vec<_> = p
        .reagents
        .iter()
        .enumerate()
        .filter_map(|(i, m)| (m.atoms.len() == 1).then_some(i))
        .collect();
    if ids.is_empty() {
        return None;
    }
    let mut s = Solution {
        glyphs: vec![GlyphPart {
            kind: GlyphType::Bonder,
            u: 0,
            v: 0,
            rot: 0,
        }],
        ..Default::default()
    };
    let mut occupied = vec![(0, 0), (1, 0)];
    let mut arrival = 0;
    let mut turns = [0i32; 2];
    for i in 0..2 {
        let endpoint = (i as i32, 0);
        let shared = i == 1 && ids.len() == 1;
        let (base, input, rot, delta) = if shared {
            let input = occupied[3];
            let start = rng.range(0, 5);
            (start..start + 6).find_map(|d| {
                let base = offset(endpoint, d);
                if occupied.contains(&base) {
                    return None;
                }
                let rot = crate::geom::dir_of(input.0 - base.0, input.1 - base.1)? as i32;
                let delta = mod6(d + 3 - rot + 2) - 2;
                Some((base, input, rot, delta))
            })?
        } else {
            (0..12).find_map(|_| {
                let d = rng.range(0, 5);
                let base = offset(endpoint, d);
                let delta = *rng.pick(&[-1, 1, -1, 1, -2, 2]);
                let rot = mod6(d + 3 - delta);
                let input = offset(base, rot);
                (!occupied.contains(&base) && !occupied.contains(&input))
                    .then_some((base, input, rot, delta))
            })?
        };
        occupied.extend([base, input]);
        if !shared {
            let idx = if i == 0 {
                *rng.pick(&ids)
            } else {
                *ids.iter().find(|&&j| j != s.inputs[0].idx)?
            };
            s.inputs.push(io(idx, input.0, input.1));
        }
        let kind = *rng.pick(&[
            ArmType::Arm1,
            ArmType::Arm1,
            ArmType::Arm2,
            ArmType::Arm3,
            ArmType::Arm6,
        ]);
        let travel = orbit::turn(delta, 6);
        arrival = arrival.max(travel.len() + if shared { 2 } else { 0 });
        turns[i] = delta;
        s.arms
            .push(arm(kind, base.0, base.1, rot, format!("f{travel}")));
    }
    // Synchronise contact. One arm lets go while the other carries the
    // bonded pair away. A longer approach can do chemistry on the way.
    for (i, a) in s.arms.iter_mut().enumerate() {
        a.start = (arrival + 1 - a.tape.len()) as i32;
        if i == 0 && ids.len() == 1 {
            a.tape += &"O".repeat(a.start as usize);
            a.start = 0;
        }
        let mut angle = turns[i];
        if angle.abs() == 2 && rng.chance(0.65) {
            let (u, v) = offset((a.u, a.v), a.rot + angle.signum());
            if !occupied.contains(&(u, v)) {
                occupied.push((u, v));
                s.glyphs.push(GlyphPart {
                    kind: GlyphType::Calc,
                    u,
                    v,
                    rot: 0,
                });
            }
        }
        if i == 1 {
            let exit = *rng.pick(&[-2, -1, 1, 2, 3]);
            a.tape += &orbit::turn(exit, 6);
            angle += exit;
            if rng.chance(0.25) {
                a.tape.push(*rng.pick(&['e', 'q']))
            }
        }
        a.tape.push('r');
        a.tape += &orbit::turn(-angle, 6 / a.kind.grips().len() as i32);
    }
    permitted(p, &s).then_some(s)
}

pub(super) fn discover(p: &Puzzle, rng: &mut Rng) -> Option<Solution> {
    let [m] = p.products.as_slice() else {
        return None;
    };
    if m.atoms.len() != 2 {
        return None;
    }
    let mut s = machine(p, rng)?;
    let rt = compile(
        p,
        &s,
        CompileOpts {
            partial: true,
            ..Default::default()
        },
    )
    .ok()?;
    let rotations: Vec<_> = (0..6).map(|d| place_molecule(m, 0, 0, d)).collect();
    let mut st = State::new(&rt, false, false);
    for _ in 0..rt.period * 2 {
        st.step(&rt, None);
        if st.err.is_some() {
            break;
        }
        if let Some(o) = orbit::find_output(&st, 0, &rotations, &rt.footprint) {
            s.outputs.push(o);
            return Some(s);
        }
    }
    None
}
