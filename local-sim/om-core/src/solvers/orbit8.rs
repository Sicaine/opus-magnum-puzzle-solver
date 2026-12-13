//! Route edits for Orbit. Each proposal still has to pass full machine replay.
use super::*;
use crate::geom::{hex_dist, mod6, rot_hex};

#[derive(Clone, Copy)]
pub(super) enum Route {
    Start(usize, bool),
    Trim(usize),
    Pickup(usize, usize, i32),
    Shortcut(usize, usize, usize),
    Cancel(usize, usize, usize),
}

fn rail(a: &ArmPart) -> Option<usize> {
    let h = &a.track.as_ref()?.hexes;
    let &(u, v) = h.first()?;
    let &(x, y) = h.last()?;
    if h.len() > 2 && hex_dist(u - x, v - y) == 1 {
        return None;
    }
    h.iter().position(|&p| p == (a.u, a.v))
}

fn motion(c: u8) -> (i32, i32, i32) {
    match c {
        b'a' => (1, 0, 0),
        b'd' => (-1, 0, 0),
        b'w' => (0, 1, 0),
        b's' => (0, -1, 0),
        b'g' => (0, 0, 1),
        b't' => (0, 0, -1),
        _ => (0, 0, 0),
    }
}

fn shortest(span: &[u8]) -> String {
    let (mut r, mut l, mut t) = (0, 0, 0);
    for &c in span {
        let (dr, dl, dt) = motion(c);
        r += dr;
        l += dl;
        t += dt;
    }
    let mut result = super::orbit::turn(r, 6);
    result.push_str(&(if l > 0 { "w" } else { "s" }).repeat(l.unsigned_abs() as usize));
    result.push_str(&(if t > 0 { "g" } else { "t" }).repeat(t.unsigned_abs() as usize));
    result
}

/// Construction runs often write several deliveries explicitly. Try ending
/// the entire program before another pickup, even if later trips differ.
/// Only aligned, literal tapes have a common cycle index here.
pub(super) fn boundaries(sol: &Solution) -> Vec<usize> {
    if sol
        .arms
        .iter()
        .any(|a| a.start != 0 || !a.tape.is_ascii() || a.tape.contains(['X', 'B', 'C']))
    {
        return vec![];
    }
    let mut ends = vec![];
    for a in &sol.arms {
        let mut released = false;
        for (i, c) in a.tape.bytes().enumerate() {
            if c == b'r' {
                released = true;
            }
            if released && c == b'f' && i >= 3 {
                ends.push(i);
            }
        }
    }
    ends.sort_unstable();
    ends.dedup();
    ends.truncate(12);
    ends
}

pub(super) fn proposals(sol: &Solution) -> Vec<Route> {
    let mut edits = vec![];
    let mut pairs = vec![];
    for (i, a) in sol.arms.iter().enumerate() {
        if a.kind.wheel() || a.tape.contains(['B', 'C']) || !a.tape.is_ascii() {
            continue;
        }
        let (t, _) = expand_tape(a);
        if t.len() > 2048 {
            continue;
        }
        if a.track.is_some()
            && rail(a).is_some()
            && !sol
                .arms
                .iter()
                .enumerate()
                .any(|(j, b)| j != i && a.track == b.track)
        {
            edits.push(Route::Trim(i));
        }
        if let Some(first) = t.iter().position(|&c| c == b'f') {
            if first > 0 {
                edits.push(Route::Start(i, false));
                if sol.arms.len() > 1 {
                    edits.push(Route::Start(i, true));
                }
            } else if a.track.is_none()
                && matches!(t.get(1), Some(b'a' | b'd'))
                && t.get(1) == t.get(2)
            {
                for j in 0..sol.inputs.len().min(16) {
                    edits.push(Route::Pickup(i, j, if t[1] == b'a' { 1 } else { -1 }));
                }
            }
        }
        // Try net motion for straight runs, then remove cancelling moves
        // separated by useful work. This can change intermediate chemistry.
        let mut start = 0;
        for end in 0..=t.len() {
            if end < t.len() && b"adwsgtO".contains(&t[end]) {
                continue;
            }
            if end > start + 1 && shortest(&t[start..end]).len() < end - start {
                edits.push(Route::Shortcut(i, start, end));
            }
            start = end + 1;
        }
        for j in 0..t.len() {
            let other = match t[j] {
                b'a' => b'd',
                b'd' => b'a',
                b'w' => b's',
                b's' => b'w',
                b'g' => b't',
                b't' => b'g',
                b'q' => b'e',
                b'e' => b'q',
                _ => continue,
            };
            if let Some(k) = (j + 1..t.len().min(j + 13)).find(|&k| t[k] == other) {
                pairs.push(Route::Cancel(i, j, k));
                if pairs.len() >= 160 {
                    break;
                }
            }
        }
    }
    edits.truncate(160);
    edits.extend(pairs.into_iter().take(160));
    edits
}

impl Route {
    pub(super) fn apply(self, s: &mut Solution) -> Option<()> {
        let i = match self {
            Self::Start(i, _)
            | Self::Trim(i)
            | Self::Shortcut(i, _, _)
            | Self::Cancel(i, _, _)
            | Self::Pickup(i, _, _) => i,
        };
        let a = &mut s.arms[i];
        let (mut t, lead) = expand_tape(a);
        a.start += lead;
        match self {
            Self::Start(_, keep_time) => {
                let first = t.iter().position(|&c| c == b'f')?;
                let mut at = rail(a);
                for &c in &t[..first] {
                    let (r, l, d) = motion(c);
                    a.rot = mod6(a.rot + r);
                    if a.kind.piston() {
                        a.len = (a.len + l).clamp(1, 3);
                    }
                    if d != 0 {
                        let j = at?.checked_add_signed(d as isize)?;
                        (a.u, a.v) = *a.track.as_ref()?.hexes.get(j)?;
                        at = Some(j);
                    }
                }
                if keep_time {
                    a.start += first as i32;
                }
                t.rotate_left(first);
            }
            Self::Trim(_) => {
                let mut at = rail(a)?;
                let (mut lo, mut hi) = (at, at);
                let h = &mut a.track.as_mut()?.hexes;
                for &c in &t {
                    at = at.checked_add_signed(motion(c).2 as isize)?;
                    if at >= h.len() {
                        return None;
                    }
                    lo = lo.min(at);
                    hi = hi.max(at);
                }
                if lo == 0 && hi + 1 == h.len() {
                    return None;
                }
                if lo == hi {
                    a.track = None;
                } else {
                    *h = h[lo..=hi].to_vec();
                }
            }
            Self::Pickup(_, j, r) => {
                let input = &mut s.inputs[j];
                let (x, y) = rot_hex(input.u - a.u, input.v - a.v, r);
                (input.u, input.v, input.rot) = (a.u + x, a.v + y, mod6(input.rot + r));
                a.rot = mod6(a.rot + r);
                t.remove(1);
                if t.last() == Some(&if r > 0 { b'd' } else { b'a' }) {
                    t.pop();
                } else {
                    t.push(if r > 0 { b'a' } else { b'd' });
                }
            }
            Self::Shortcut(_, start, end) => {
                let path = shortest(&t[start..end]);
                t.splice(start..end, path.bytes());
            }
            Self::Cancel(_, j, k) => {
                t.remove(k);
                t.remove(j);
            }
        }
        if t.is_empty() {
            return None;
        }
        a.tape = String::from_utf8(t).ok()?;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn move_to_pickup_and_keep_return() {
        let mut s = Solution {
            arms: vec![ArmPart {
                kind: ArmType::Piston,
                u: 0,
                v: 0,
                rot: 0,
                len: 1,
                start: 1,
                tape: "gwafdrast".into(),
                track: Some(Track {
                    hexes: vec![(0, 0), (1, 0), (2, 0)],
                }),
            }],
            ..Default::default()
        };
        Route::Start(0, true).apply(&mut s).unwrap();
        let a = &s.arms[0];
        assert_eq!(
            (a.u, a.v, a.rot, a.len, a.start, a.tape.as_str()),
            (1, 0, 1, 2, 4, "fdrastgwa")
        );
        Route::Trim(0).apply(&mut s).unwrap();
        assert_eq!(s.arms[0].track.as_ref().unwrap().hexes.len(), 2);
    }

    #[test]
    fn net_motion_removes_detours() {
        assert_eq!(shortest(b"aaaagwgtst"), "dd");
        assert_eq!(shortest(b"awdgsgg"), "ggg");
    }
}
