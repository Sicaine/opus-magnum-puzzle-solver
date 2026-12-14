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
    // Geometry and demand only. No timing or demonstrated instructions.
    let products = &t.puzzle.products;
    let (order, degree) = products
        .iter()
        .map(crate::solvers::orbit12::radial::symmetry)
        .max()
        .unwrap_or_default();
    let demand = products
        .iter()
        .flat_map(|m| &m.atoms)
        .filter(|a| is_metal(a.el))
        .count();
    let count = |kind| t.layout.glyphs.iter().filter(|g| g.kind == kind).count() as f32;
    let rails: usize = t
        .layout
        .arms
        .iter()
        .filter_map(|a| a.track.as_ref())
        .map(|r| r.hexes.len())
        .sum();
    let pivots = reach
        .iter()
        .filter(|r| {
            t.layout
                .glyphs
                .iter()
                .filter(|g| g.kind == GlyphType::Bonder)
                .any(|g| r.contains(&(g.u, g.v)))
        })
        .count();
    row.extend([
        order as f32,
        degree as f32,
        demand as f32,
        count(GlyphType::Prolif),
        count(GlyphType::Unbonder),
        rails as f32,
        pivots as f32,
        t.layout.arms.iter().filter(|a| a.kind.wheel()).count() as f32,
    ]);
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
    let mut st = State::new(&rt, true, true);
    let mut uses = 0u32;
    let mut simultaneous = 0;
    let mut peak_degree = 0;
    let mut first = None;
    let mut busy = vec![0u32; n];
    let mut grabbing = vec![false; n];
    while !st.done && st.err.is_none() && st.cycle < 3000 {
        st.step(&rt, None);
        if st.out_count.first().copied().unwrap_or(0) > 0 {
            first.get_or_insert(st.cycle);
        }
        let mut active = 0;
        for (i, a) in st.arms.iter().enumerate() {
            if !rt.arms[i].kind.wheel() {
                if let Some(h) = a.held.iter().find(|&&h| h != NO_ATOM) {
                    active += 1;
                    busy[i] += 1;
                    peak_degree = peak_degree.max(st.atoms[*h as usize].b.count_ones());
                }
            }
            if !grabbing[i] && a.held.iter().any(|&h| h != NO_ATOM) {
                uses += 1
            }
            grabbing[i] = a.grabbing;
        }
        simultaneous = simultaneous.max(active);
    }
    if !st.done || st.err.is_some() {
        return None;
    }
    let mut row = features(&ep.task);
    let sum = solution_cost(&s) + st.cycle + st.area?.len() as u32;
    // Targets measured on the verified replay. The most heavily used
    // carrier is described by reach, independent of arm ordering.
    let carrier = busy
        .iter()
        .enumerate()
        .max_by_key(|(_, v)| **v)
        .map_or(0, |(i, _)| s.arms[i].len);
    let events = st.ev.unwrap_or_default();
    let cadence =
        (st.cycle - first.unwrap_or(st.cycle)) as f32 / rt.target.saturating_sub(1).max(1) as f32;
    row.extend([
        simultaneous as f32,
        peak_degree as f32,
        carrier as f32,
        events[GlyphType::Unbonder.idx()] as f32,
        crate::solvers::orbit12::explore::travel(&s) as f32,
        cadence,
    ]);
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
    // Upper bit 3 marks an assembly decision on a highly connected
    // held atom or while several carriers cooperate. Labels only.
    let central = a
        .held
        .iter()
        .any(|&h| h != NO_ATOM && env.st.atoms[h as usize].b.count_ones() >= 3);
    let cooperating = env.st.arms.iter().enumerate().any(|(i, b)| {
        i != k && !env.task.rt.arms[i].kind.wheel() && b.held.iter().any(|&h| h != NO_ATOM)
    });
    let emphasis = if !env.task.rt.arms[k].kind.wheel() && (central || cooperating) {
        8
    } else {
        0
    };
    let label = match ep.exec[j] {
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
                    return 4 | emphasis;
                }
            }
            3
        }
        b'r' => 3,
        _ => 0,
    };
    if label == 0 {
        0
    } else {
        label | emphasis
    }
}
