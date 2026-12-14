//! Labels for compact machine ranking and intermediate handling.
use super::*;
use crate::chem::*;
use crate::sim::*;
pub fn features(t: &Task) -> Vec<f32> {
    let mut row = vec![];
    for side in [&t.puzzle.reagents, &t.puzzle.products] {
        let mut bins = [0f32; 18];
        for m in side {
            bins[0] += 1.;
            bins[17] += m.bonds.len() as f32;
            for a in &m.atoms {
                bins[(a.el as usize).clamp(1, 16)] += 1.
            }
        }
        row.extend(bins)
    }
    row.push(t.layout.arms.len() as f32);
    for kind in [
        ArmType::Arm1,
        ArmType::Arm2,
        ArmType::Arm3,
        ArmType::Arm6,
        ArmType::Piston,
    ] {
        row.push(t.layout.arms.iter().filter(|a| a.kind == kind).count() as f32);
    }
    row.push(t.layout.glyphs.len() as f32);
    row.push(solution_cost(&t.layout) as f32);
    row.push(t.layout.inputs.len() as f32);
    row.push(t.layout.arms.iter().map(|a| a.len as f32).sum());
    // Geometry of reusable subassemblies, independent of global pose and arm order.
    let reach: Vec<_> = t
        .layout
        .arms
        .iter()
        .map(crate::solvers::layout::reach_list)
        .collect();
    let touches = |points: &[(i32, i32)]| {
        reach
            .iter()
            .filter(|r| points.iter().any(|pt| r.contains(pt)))
            .count()
    };
    let mut motifs = [0f32; 6];
    for g in &t.layout.glyphs {
        let cells = crate::solvers::layout::cells_at(g.kind.cells(), g.u, g.v, g.rot);
        let shared = touches(&cells) > 1;
        match g.kind {
            GlyphType::Multi => motifs[0] += 1.,
            GlyphType::Bonder if shared => motifs[1] += 1.,
            GlyphType::Anim | GlyphType::Proj if shared => motifs[2] += 1.,
            _ => {}
        }
    }
    for input in &t.layout.inputs {
        let m = &t.puzzle.reagents[input.idx];
        if m.atoms.len() > 1 {
            motifs[3] += 1.
        }
        if touches(&[(input.u, input.v)]) > 1 {
            motifs[4] += 1.
        }
    }
    motifs[5] = t
        .layout
        .arms
        .iter()
        .filter(|a| a.track.is_some() && a.len > 1)
        .count() as f32;
    row.extend(motifs);
    row
}
pub fn example(ep: &Episode) -> Option<Vec<f32>> {
    // END is safe only for non-wrapping demonstrations. For a delayed
    // loop, slice each tape out of the expanded trace using its own start.
    let timing = &ep.task.timing;
    let raw = match ep.exec.strip_suffix(b"!") {
        Some(raw) => raw,
        None if !timing.is_empty() => ep.exec.as_slice(),
        None => return None,
    };
    let mut s = ep.task.layout.clone();
    let n = s.arms.len();
    if n == 0 || raw.len() % n != 0 || ep.mrec.is_some() || ep.source > SRC_SOLVER {
        return None;
    }
    for (i, a) in s.arms.iter_mut().enumerate() {
        let (start, len) = if timing.is_empty() {
            (0, raw.len() / n)
        } else {
            let &(start, len) = timing.get(i)?;
            (start as usize, len as usize)
        };
        if start.checked_add(len)? > raw.len() / n {
            return None;
        }
        a.start = i32::try_from(start).ok()?;
        a.tape = raw
            .chunks_exact(n)
            .skip(start)
            .take(len)
            .map(|row| row[i] as char)
            .collect();
        // A space deliberately pads a period. expand_tape trims O.
        if !timing.is_empty() && a.tape.ends_with('O') {
            a.tape.pop();
            a.tape.push(' ');
        }
    }
    let rt = compile(&ep.task.puzzle, &s, CompileOpts::default()).ok()?;
    let mut st = State::new(&rt, true, false);
    let mut uses = 0u32;
    let mut grabbing = vec![false; n];
    while !st.done && st.err.is_none() && st.cycle < 3000 {
        st.step(&rt, None);
        for (i, a) in st.arms.iter().enumerate() {
            if !grabbing[i] && a.held.iter().any(|&h| h != NO_ATOM) {
                uses += 1
            }
            grabbing[i] = a.grabbing;
        }
    }
    if !st.done || st.err.is_some() {
        return None;
    }
    let mut row = features(&ep.task);
    let sum = solution_cost(&s) + st.cycle + st.area?.len() as u32;
    row.push(rt.arms.iter().map(|a| a.start).max().unwrap_or(0) as f32);
    row.extend([rt.period as f32, uses as f32 / n as f32, sum as f32]);
    Some(row)
}

// 0 ignored, 1 carry, 2 pivot, 3 release, 4 transfer. Follow persistent
// atom ids, never the reusable slots. No future information enters tokens.
pub(super) fn intent(mut env: Env, ep: &Episode, j: usize) -> u8 {
    if ep.source > SRC_SOLVER || ep.mrec.is_some() || ep.task.design != 0 {
        return 0;
    }
    let k = env.k;
    let Some(a) = env.st.arms.get(k) else {
        return 0;
    };
    if !a.held.iter().any(|&h| h != NO_ATOM) {
        return 0;
    }
    match ep.exec[j] {
        b'a' | b'd' | b'w' | b's' | b'g' | b't' => 1,
        b'q' | b'e' => 2,
        b'r' if env.n_arms() > 1 => {
            let ids: Vec<_> = a
                .held
                .iter()
                .filter(|&&h| h != NO_ATOM)
                .flat_map(|&h| env.st.component(h))
                .map(|h| env.st.atoms[h as usize].id)
                .collect();
            for &c in ep.exec[j..].iter().take(3 * env.n_arms() - k) {
                if c == b'!' {
                    break;
                }
                env.exec(c);
                if env.st.err.is_some() {
                    break;
                }
                if env.k == 0
                    && env.st.arms.iter().enumerate().any(|(i, b)| {
                        i != k
                            && b.held.iter().any(|&h| {
                                h != NO_ATOM && ids.contains(&env.st.atoms[h as usize].id)
                            })
                    })
                {
                    return 4;
                }
            }
            3
        }
        b'r' => 3,
        _ => 0,
    }
}
