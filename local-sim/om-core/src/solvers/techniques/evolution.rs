//! Search in motion space. No candidate becomes a parent until the solver
//! verifies it in a real machine and accepts the improvement.
use super::*;
use std::hash::Hasher;

pub fn pair_key(a: &str, delay: usize, b: &str) -> String {
    let key = canonical(&format!("{a}|{delay}|{b}"));
    if delay == 0 {
        key.min(canonical(&format!("{b}|0|{a}")))
    } else {
        key
    }
}

fn valid(m: &str) -> bool {
    (1..=16).contains(&m.len()) && m.bytes().all(|c| MOTION.contains(&c))
}

fn mutate(m: &str, k: usize) -> String {
    let i = (k / 4) % m.len();
    let mut child = m.to_owned();
    match k % 4 {
        0 if m.len() > 1 => {
            child.remove(i);
        }
        1 if i + 1 < m.len() => {
            let mut b = child.into_bytes();
            b.swap(i, i + 1);
            child = String::from_utf8(b).unwrap();
        }
        2 => {
            child.replace_range(
                i..=i,
                &(MOTION[(k / 4 / m.len()) % MOTION.len()] as char).to_string(),
            );
        }
        _ => child.insert(i, m.as_bytes()[i] as char),
    }
    canonical(&child)
}

// Keep both parents' contributions. Prefer a shared movement at the join,
// avoiding an extra tick and immediate undo pairs.
fn splice(a: &str, b: &str, k: usize) -> Option<String> {
    let left = &a[..1 + (k % a.len())];
    let mut right = &b[(k / a.len()) % b.len()..];
    if right.len() > 1 && left.ends_with(&right[..1]) {
        right = &right[1..];
    }
    if matches!(
        (left.as_bytes()[left.len() - 1], right.as_bytes()[0]),
        (b'a', b'd')
            | (b'd', b'a')
            | (b'q', b'e')
            | (b'e', b'q')
            | (b'g', b't')
            | (b't', b'g')
            | (b'w', b's')
            | (b's', b'w')
    ) {
        return None;
    }
    let m = format!("{left}{right}");
    valid(&m).then(|| canonical(&m))
}

impl Book {
    pub fn context_key(p: &Puzzle, base: Option<(&Solution, u32)>) -> u64 {
        let mut h = rustc_hash::FxHasher::default();
        h.write(&serde_json::to_vec(&(p, base)).unwrap_or_default());
        h.finish()
    }

    /// Interleave ordinary transfers with new candidates. Generate moves
    /// independently of any tape, then use the same simulator as direct reuse.
    pub fn propose(
        &self,
        p: &Puzzle,
        context: u64,
        cursor: usize,
        multi: bool,
    ) -> Option<(Pattern, u64)> {
        if self.is_empty() || p.id.starts_with("seed:") || p.production {
            return None;
        }
        let seed = cursor / 2;
        let mut x = self.select(p, seed)?;
        if cursor % 2 == 1 && multi && x.moves.contains('|') {
            // A learned duet can itself become a parent. Shift pickup phase or
            // reverse the second motion while leaving the first arm unchanged.
            let parts: Vec<_> = x.moves.split('|').collect();
            let [a, dt, b] = parts.as_slice() else {
                return None;
            };
            let dt = dt.parse::<usize>().ok()?;
            if ![a, b]
                .iter()
                .all(|m| m.len() <= 16 && valid(&m.replace('O', "")))
                || dt > a.len()
            {
                return None;
            }
            let step = seed / self.len();
            let delay = (dt + 1 + step / 2) % (a.len() + 1);
            let moves = if step % 2 == 0 {
                pair_key(a, delay, b)
            } else {
                pair_key(a, dt, &mirror(b))
            };
            if self.entries.iter().any(|e| e.moves == moves) {
                return None;
            }
            x.lineage = Lineage {
                method: if step % 2 == 0 { "retime" } else { "reflect" }.into(),
                parents: vec![x.moves.clone()],
                generation: x.lineage.generation.saturating_add(1),
            };
            x.moves = moves;
            x.wins = 0;
            x.attempts = 0;
        } else if cursor % 2 == 1 {
            // Visit every possible first parent once per pass in large books.
            // Shift by target and vary the partner distance between passes.
            let size = self.len();
            let start = if size <= 32 {
                0
            } else {
                (seed % size + context as usize % size) % size
            };
            let stride = if size <= 32 {
                1
            } else {
                1 + seed / size % (size / 32)
            };
            let eligible: Vec<_> = (0..size.min(32))
                .map(|i| &self.entries[(start + i * stride) % size])
                .filter(|e| e.source != p.id && valid(&e.moves))
                .collect();
            if eligible.is_empty() {
                return None;
            }
            let n = eligible.len();
            let first = if size <= 32 { seed % n } else { 0 };
            let a = eligible[first];
            let round = seed / n;
            let b = eligible[(first + 1 + round / 3 % n.saturating_sub(1).max(1)) % n];
            let mut parents = vec![a.moves.clone()];
            let mut generation = a.lineage.generation;
            let other = if round / 3 % 2 == 0 {
                b.moves.clone()
            } else {
                mirror(&b.moves)
            };
            let (method, moves) = match (round + seed % n) % 3 {
                0 if n > 1 => ("splice", splice(&a.moves, &other, round / 3 + seed % n)?),
                2 if multi => (
                    "pair",
                    pair_key(&a.moves, (round / 3) % (a.moves.len() + 1), &other),
                ),
                _ => (
                    "mutation",
                    mutate(&a.moves, if n == 1 { round } else { round / 3 }),
                ),
            };
            if (method != "pair" && !valid(&moves)) || self.entries.iter().any(|e| e.moves == moves)
            {
                return None;
            }
            x = a.clone();
            if method != "mutation" {
                parents.push(b.moves.clone());
                generation = generation.max(b.lineage.generation);
                if a.source != b.source {
                    x.name = format!("{} + {}", a.name, b.name);
                }
            }
            x.moves = moves;
            x.lineage = Lineage {
                method: method.into(),
                parents,
                generation: generation.saturating_add(1),
            };
            x.attempts = 0;
            x.wins = 0;
        }
        if !multi && x.moves.contains('|') {
            return None;
        }
        let mut h = rustc_hash::FxHasher::default();
        h.write_u64(context);
        h.write(x.moves.as_bytes());
        if x.station.is_some() {
            self.bind_station(&mut x, p, seed)?;
            x.station.as_ref()?.hash_plan(&mut h);
        }
        let key = h.finish();
        (!self.rejected.contains(&key)).then_some((x, key))
    }

    pub fn observe(&mut self, p: &Puzzle, x: &Pattern, key: u64, trial: &Trial, end: Instant) {
        let complete = Instant::now() < end;
        if trial.checked > 0 && (complete || trial.win.is_some()) {
            self.predictor.feedback(p, x, trial.win.is_some());
        }
        self.tried(x, trial.checked);
        // A timeout may leave useful placements untested.
        if trial.win.is_none() && complete && !self.rejected.contains(&key) {
            if self.rejected.len() >= 4096 {
                self.rejected.pop_front();
            }
            self.rejected.push_back(key);
        }
    }
}

pub(super) struct Paired;
struct Slot {
    arm: usize,
    grab: usize,
    release: usize,
}

impl Paired {
    pub(super) fn replay(
        p: &Puzzle,
        x: &Pattern,
        base: Option<(&Solution, u32)>,
        end: Instant,
        mut trial: Trial,
    ) -> Trial {
        let Some((sol, score)) = base else {
            return trial;
        };
        if p.production
            || p.id.starts_with("seed:")
            || p.id == x.source
            || !(2..=32).contains(&sol.arms.len())
        {
            return trial;
        }
        let mut slots = vec![];
        for (i, a) in sol.arms.iter().enumerate() {
            if a.kind.wheel()
                || a.tape.len() > 2048
                || !a.tape.is_ascii()
                || a.tape.contains(['X', 'B'])
            {
                continue;
            }
            for (j, _) in a.tape.match_indices('f').take(4) {
                let Some(n) = a.tape[j + 1..].find('r') else {
                    break;
                };
                if !a.tape[j + 1..j + 1 + n].contains('f') {
                    slots.push(Slot {
                        arm: i,
                        grab: j,
                        release: j + 1 + n,
                    });
                }
            }
        }
        for variant in [x.moves.clone(), mirror(&x.moves)] {
            let parts: Vec<_> = variant.split('|').collect();
            let [a, delay, b] = parts.as_slice() else {
                return trial;
            };
            let Ok(delay) = delay.parse::<usize>() else {
                return trial;
            };
            if delay > a.len()
                || ![a, b]
                    .iter()
                    .all(|m| m.len() <= 16 && valid(&m.replace('O', "")))
            {
                return trial;
            }
            for first in &slots {
                for second in &slots {
                    if Instant::now() >= end {
                        return trial;
                    }
                    if first.arm == second.arm {
                        continue;
                    }
                    // Try a shorter period first, then preserve drop positions
                    // for machines whose other arms depend on the old cadence.
                    let fits = |s: &Slot, m: &str| s.release - s.grab > m.len();
                    if !fits(first, a) || !fits(second, b) {
                        continue;
                    }
                    for keep_drop in [false, true] {
                        if keep_drop
                            && first.release == first.grab + 1 + a.len()
                            && second.release == second.grab + 1 + b.len()
                        {
                            continue;
                        }
                        if Instant::now() >= end {
                            return trial;
                        }
                        let mut candidate = sol.clone();
                        let mut grabs = [0; 2];
                        for (i, (slot, m)) in [(first, a), (second, b)].iter().enumerate() {
                            let tape = &mut candidate.arms[slot.arm].tape;
                            grabs[i] = if keep_drop {
                                slot.release - m.len() - 1
                            } else {
                                slot.grab
                            };
                            tape.replace_range(
                                slot.grab..slot.release,
                                &format!("{}f{m}", "O".repeat(grabs[i] - slot.grab)),
                            );
                        }
                        let start =
                            candidate.arms[first.arm].start as i64 + grabs[0] as i64 + delay as i64
                                - grabs[1] as i64;
                        if !(0..=2048).contains(&start) {
                            continue;
                        }
                        candidate.arms[second.arm].start = start as i32;
                        if candidate == *sol || !permitted(p, &candidate) {
                            continue;
                        }
                        trial.checked += 1;
                        if let Some(sc) = evaluate(
                            p,
                            &candidate,
                            EvalOpts {
                                max_cycles: score.min(12000),
                                early_stop: 2048,
                                ..Default::default()
                            },
                        )
                        .score
                        {
                            if sc.sum < score
                                && trial.win.as_ref().is_none_or(|(_, old)| sc.sum < old.sum)
                                && extract(
                                    p,
                                    &candidate,
                                    "check",
                                    Some(&[(first.arm, grabs[0]), (second.arm, grabs[1])]),
                                )
                                .iter()
                                .any(|e| e.moves == x.moves)
                            {
                                trial.win = Some((candidate, sc));
                            }
                        }
                        if trial.checked >= 20 {
                            return trial;
                        }
                    }
                }
            }
        }
        trial
    }
}
