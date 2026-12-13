//! Contract a straight rail and rewrite every trip across the removed edges.
//! Project part anchors onto the rail along either adjacent hex direction.
//! The simulator decides whether chemistry, timing and clearance still work.
use super::*;
use crate::geom::DIRS;

#[derive(Clone, Copy)]
pub(super) struct Cut {
    first: usize,
    count: usize,
    skew: bool,
}

pub(super) fn cuts(sol: &Solution) -> Vec<Cut> {
    let Some(t) = sol.arms.iter().find_map(|a| a.track.as_ref()) else {
        return vec![];
    };
    let h = &t.hexes;
    if !(3..=128).contains(&h.len())
        || sol
            .arms
            .iter()
            .any(|a| a.track.as_ref().is_some_and(|x| x.hexes != *h) || a.tape.contains(['B', 'C']))
    {
        return vec![];
    }
    let d = (h[1].0 - h[0].0, h[1].1 - h[0].1);
    if !DIRS.contains(&d)
        || !h
            .windows(2)
            .all(|w| (w[1].0 - w[0].0, w[1].1 - w[0].1) == d)
    {
        return vec![];
    }
    let mut out = vec![];
    for count in [4, 2, 1] {
        if h.len() < count + 2 {
            continue;
        }
        for first in (0..h.len() - count).rev() {
            for skew in [false, true] {
                out.push(Cut { first, count, skew });
            }
        }
    }
    out
}

impl Cut {
    pub(super) fn apply(self, sol: &mut Solution) -> Option<()> {
        let Self { first, count, skew } = self;
        let mut rail = sol.arms.iter().find_map(|a| a.track.clone())?;
        let h = &rail.hexes;
        let (u0, v0) = h[first];
        let (du, dv) = (h[1].0 - h[0].0, h[1].1 - h[0].1);
        let shift = |u: &mut i32, v: &mut i32| {
            let (x, y) = (*u - u0, *v - v0);
            let along = match (du, dv, skew) {
                (0, _, true) => dv * (x + y),
                (0, _, false) => dv * y,
                (_, 0, true) => du * (x + y),
                (_, _, true) => dv * y,
                _ => du * x,
            };
            let delta = along.clamp(0, count as i32);
            *u -= du * delta;
            *v -= dv * delta;
        };
        for a in &mut sol.arms {
            if a.track.is_some() {
                let mut at = h.iter().position(|&x| x == (a.u, a.v))?;
                let (tape, lead) = expand_tape(a);
                let mut next = Vec::with_capacity(tape.len());
                for c in tape {
                    if c == b'g' || c == b't' {
                        let dest = if c == b'g' {
                            at + 1
                        } else {
                            at.checked_sub(1)?
                        };
                        if dest >= h.len() {
                            return None;
                        }
                        let edge = at.min(dest);
                        at = dest;
                        if (first..first + count).contains(&edge) {
                            continue;
                        }
                    }
                    next.push(c);
                }
                if next.is_empty() {
                    return None;
                }
                a.start += lead;
                a.tape = String::from_utf8(next).ok()?;
            }
            shift(&mut a.u, &mut a.v);
        }
        rail.hexes.truncate(h.len() - count);
        for a in &mut sol.arms {
            if a.track.is_some() {
                a.track = Some(rail.clone());
            }
        }
        for g in &mut sol.glyphs {
            shift(&mut g.u, &mut g.v);
        }
        for io in sol.inputs.iter_mut().chain(&mut sol.outputs) {
            shift(&mut io.u, &mut io.v);
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_riders_cross_both_ways_on_all_axes() {
        for (u, v) in DIRS {
            let track = Track {
                hexes: (0..7).map(|i| (u * i, v * i)).collect(),
            };
            let rider = |i, tape: &str| ArmPart {
                kind: ArmType::Arm1,
                u: u * i,
                v: v * i,
                rot: 0,
                len: 1,
                start: 0,
                tape: tape.into(),
                track: Some(track.clone()),
            };
            let mut s = Solution {
                arms: vec![rider(0, "fggggggrtttttt"), rider(6, "ttttttgggggg")],
                ..Default::default()
            };
            assert!(!cuts(&s).is_empty());
            Cut {
                first: 2,
                count: 2,
                skew: false,
            }
            .apply(&mut s)
            .unwrap();
            assert_eq!(s.arms[0].tape, "fggggrtttt");
            assert_eq!(s.arms[1].tape, "ttttgggg");
            assert_eq!((s.arms[1].u, s.arms[1].v), (4 * u, 4 * v));
            assert_eq!(s.arms[0].track, s.arms[1].track);
            assert_eq!(s.arms[0].track.as_ref().unwrap().hexes.len(), 5);
            s.arms[1].track.as_mut().unwrap().hexes.pop();
            assert!(cuts(&s).is_empty());
            s.arms.pop();
            s.arms[0].track.as_mut().unwrap().hexes[1] = (10, 10);
            assert!(cuts(&s).is_empty());
        }
    }
}
