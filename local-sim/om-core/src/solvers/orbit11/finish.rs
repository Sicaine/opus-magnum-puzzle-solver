//! Meet in the middle on the last delivery. Only invert rigid movements,
//! never a reaction or spawn. Full forward replay checks the joined tape.
use super::*;
use crate::geom::{rot_hex, rot_mask, rot_tri};

pub(super) fn unroll(s: &Solution, rt: &Runtime, n: usize) -> Solution {
    let mut c = s.clone();
    for (a, b) in c.arms.iter_mut().zip(&rt.arms) {
        a.start = 0;
        a.tape = (0..n)
            .map(|t| {
                let k = t as i32 - b.start;
                if k < 0 {
                    return 'O';
                }
                b.tape
                    .get((k % rt.period) as usize)
                    .copied()
                    .unwrap_or(b'O') as char
            })
            .collect();
    }
    c
}

fn predecessor(cells: &[Cell], pivot: (i32, i32), turn: i32) -> Vec<Cell> {
    cells
        .iter()
        .map(|c| {
            let (u, v) = rot_hex(c.u - pivot.0, c.v - pivot.1, -turn);
            Cell {
                u: u + pivot.0,
                v: v + pivot.1,
                el: c.el,
                b: rot_mask(c.b, -turn),
                t: rot_tri(c.t, -turn),
            }
        })
        .collect()
}

// The held atom must be a possible product anchor. Reverse swings about
// the arm base and pivots about that anchor. Each transform updates bonds.
fn meet(
    st: &State,
    base: (i32, i32),
    slot: u32,
    cells: &[Cell],
    anchor: usize,
    depth: usize,
    last: u8,
) -> Option<String> {
    let held = st.atoms[slot as usize];
    let h = cells[anchor];
    if (held.u, held.v) == (h.u, h.v)
        && cells.iter().all(|c| {
            st.at(c.u, c.v).is_some_and(|id| {
                let a = st.atoms[id as usize];
                (a.el, a.b, a.t) == (c.el, c.b, c.t)
            })
        })
    {
        return Some(String::new());
    }
    if depth == 0 {
        return None;
    }
    for (op, undo, d, center) in [
        (b'a', b'd', 1, base),
        (b'd', b'a', -1, base),
        (b'q', b'e', 1, (h.u, h.v)),
        (b'e', b'q', -1, (h.u, h.v)),
    ] {
        if last == undo || (center != base && cells.len() == 1) {
            continue;
        }
        let prev = predecessor(cells, center, d);
        if let Some(mut tail) = meet(st, base, slot, &prev, anchor, depth - 1, op) {
            tail.push(op as char);
            return Some(tail);
        }
    }
    None
}

pub(super) fn shortcuts(p: &Puzzle, s: &Solution, sc: Score) -> VecDeque<Solution> {
    let mut out = VecDeque::new();
    if sc.cycles > 384 || s.arms.len() > 6 || p.products.len() != 1 || p.products[0].atoms.len() > 8
    {
        return out;
    }
    let Ok(rt) = compile(p, s, CompileOpts::default()) else {
        return out;
    };
    if rt.period <= 0 || rt.arms.iter().any(|a| a.halts) {
        return out;
    }
    let mut st = State::new(&rt, false, false);
    let n = sc.cycles as usize;
    let tape = unroll(s, &rt, n);
    for t in 0..n.saturating_sub(1) {
        st.step(&rt, None);
        if st.err.is_some() || st.done {
            break;
        }
        let left = n - t - 1;
        if left > 12 || left < 2 || st.out_count.first().copied().unwrap_or(0) + 1 < rt.target {
            continue;
        }
        for o in &rt.outputs {
            if o.poly.is_some() {
                continue;
            }
            for (i, a) in st.arms.iter().enumerate() {
                for &slot in a.held.iter().filter(|&&id| id != NO_ATOM) {
                    if st.component(slot).len() != o.cells.len() {
                        continue;
                    }
                    for (anchor, c) in o.cells.iter().enumerate() {
                        if c.el != st.atoms[slot as usize].el {
                            continue;
                        }
                        for d in 0..=3.min(left - 2) {
                            if let Some(mut tail) =
                                meet(&st, (a.u, a.v), slot, &o.cells, anchor, d, 0)
                            {
                                tail.push('r');
                                for freeze in [false, true] {
                                    let mut candidate = tape.clone();
                                    for (j, b) in candidate.arms.iter_mut().enumerate() {
                                        b.tape.truncate(if i == j || freeze {
                                            t + 1
                                        } else {
                                            t + 1 + tail.len()
                                        });
                                        if i == j {
                                            b.tape += &tail
                                        }
                                    }
                                    out.push_back(candidate);
                                }
                                if out.len() >= 24 {
                                    return out;
                                }
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

// Compress one local window, or make a non-repeating edit on the complete
// run. No closure constraint. Startup, middle and last batches may differ.
pub(super) fn cut(
    p: &Puzzle,
    s: &Solution,
    sc: Score,
    rng: &mut Rng,
    whole: bool,
) -> Option<Solution> {
    let rt = compile(p, s, CompileOpts::default()).ok()?;
    if rt.period < 2 || rt.arms.iter().any(|a| a.halts) {
        return None;
    }
    let n = if whole { sc.cycles } else { rt.period as u32 } as usize;
    if !(3..=512).contains(&n) {
        return None;
    }
    let mut c = if whole { unroll(s, &rt, n) } else { s.clone() };
    if !whole {
        for (b, a) in c.arms.iter_mut().zip(&rt.arms) {
            b.start = a.start;
            b.tape = String::from_utf8(a.tape.clone()).ok()?;
            while b.tape.len() < n {
                b.tape.push('O')
            }
        }
    }
    let end = if whole && rng.chance(0.5) {
        n.saturating_sub(rng.int(8.min(n - 1)))
    } else {
        rng.int(n - 1) + 2
    };
    let i = rng.int(c.arms.len());
    for (j, a) in c.arms.iter_mut().enumerate() {
        if i == j && rng.chance(0.55) {
            a.tape
                .replace_range(end - 2..end, rng.pick(&["a", "d", "q", "e", "f", "r", "O"]));
        } else {
            a.tape.remove(end - 1);
        }
    }
    Some(c)
}

// Enumerate every 2-to-1 replacement in a short single-arm program.
// Drain across slices. Full replay permits different intermediate states.
pub(super) fn windows(s: &Solution) -> VecDeque<Solution> {
    let mut out = VecDeque::new();
    let [a] = s.arms.as_slice() else { return out };
    if !(3..=32).contains(&a.tape.len()) || !a.tape.is_ascii() {
        return out;
    }
    for i in 1..a.tape.len() {
        for op in ["O", "a", "d", "f", "r", "q", "e", "w", "s", "g", "t"] {
            let mut c = s.clone();
            c.arms[0].tape.replace_range(i - 1..=i, op);
            out.push_back(c);
        }
    }
    out
}
