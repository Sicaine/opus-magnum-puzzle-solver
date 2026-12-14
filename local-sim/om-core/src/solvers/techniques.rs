//! Learn loaded motions from replay, independently of puzzle coordinates,
//! arm numbering and handedness. A book belongs to a race or a trainer,
//! never a global singleton used by standalone benchmarks.
use super::{foundry::retime::permitted, *};
use crate::geom::{mod6, DIRS};
use std::time::{SystemTime, UNIX_EPOCH};

const LIMIT: usize = 512;
const HISTORY: usize = 160;

#[derive(Clone, Serialize, Deserialize)]
pub struct Pattern {
    pub moves: String,
    pub source: String,
    pub name: String,
    pub runner: String,
    pub cargo: usize,
    pub attempts: u64,
    pub wins: u64,
}
impl Pattern {
    pub fn title(&self) -> String {
        let t = &self.moves;
        let mut parts = vec![];
        if t.contains(['a', 'd']) {
            parts.push("Swing")
        }
        if t.contains(['q', 'e']) {
            parts.push("Pivot")
        }
        if t.contains(['w', 's']) {
            parts.push("Piston")
        }
        if t.contains(['g', 't']) {
            parts.push("Rail")
        }
        parts.join(" + ")
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Event {
    seq: u64,
    time: u64,
    kind: String,
    moves: String,
    title: String,
    source: String,
    runner: String,
    target: Option<String>,
    before: Option<u32>,
    after: Option<u32>,
    cargo: usize,
    discovered: usize,
    transfers: u64,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    entries: Vec<Pattern>,
    events: Vec<Event>,
    seq: u64,
    pub transfers: u64,
    pub trials: u64,
    pub firsts: u64,
    pub saved: u64,
}
fn mirror(m: &str) -> String {
    m.chars()
        .map(|c| match c {
            'a' => 'd',
            'd' => 'a',
            'q' => 'e',
            'e' => 'q',
            x => x,
        })
        .collect()
}
fn canonical(m: &str) -> String {
    m.to_owned().min(mirror(m))
}

#[derive(Default)]
struct Load {
    moves: String,
    cargo: usize,
    held: bool,
}

/// Include only moves between an actual pickup and release. Empty
/// returns, waits and rotations of reagent wheels aren't techniques.
pub fn mine(p: &Puzzle, s: &Solution, runner: &str) -> Vec<Pattern> {
    extract(p, s, runner, None)
}

fn extract(p: &Puzzle, s: &Solution, runner: &str, stroke: Option<(usize, usize)>) -> Vec<Pattern> {
    if p.id.starts_with("seed:") || p.id.is_empty() || !permitted(p, s) {
        return vec![];
    }
    let Ok(rt) = compile(p, s, CompileOpts::default()) else {
        return vec![];
    };
    if rt.period <= 0 || rt.arms.len() > 32 {
        return vec![];
    }
    let mut st = State::new(&rt, false, false);
    let mut loads: Vec<_> = rt.arms.iter().map(|_| Load::default()).collect();
    let mut patterns = vec![];
    let horizon = rt
        .period
        .saturating_add(rt.arms.iter().map(|a| a.start).max().unwrap_or(0))
        .clamp(0, 2048) as u32;
    while !st.done && st.cycle < horizon {
        let tick = st.cycle as i64;
        st.step(&rt, None);
        if st.err.is_some() {
            return vec![];
        }
        for (i, a) in rt.arms.iter().enumerate() {
            if a.kind.wheel() || tick < i64::from(a.start) {
                continue;
            }
            let t = (tick - i64::from(a.start)) as usize;
            let op = a
                .tape
                .get(if a.halts { t } else { t % rt.period as usize })
                .copied()
                .unwrap_or(b'O');
            let l = &mut loads[i];
            if op == b'r' {
                if l.held && (1..=16).contains(&l.moves.len()) && patterns.len() < 32 {
                    let moves = canonical(&l.moves);
                    if !patterns.iter().any(|x: &Pattern| x.moves == moves) {
                        patterns.push(Pattern {
                            moves,
                            source: p.id.clone(),
                            name: p.name.clone(),
                            runner: runner.into(),
                            cargo: l.cargo,
                            attempts: 0,
                            wins: 0,
                        })
                    }
                }
                *l = Load::default();
            } else if let Some(&h) = st.arms[i].held.iter().find(|&&h| h != NO_ATOM) {
                if op == b'f' && !l.held && stroke.is_none_or(|pos| pos == (i, t)) {
                    l.held = true;
                    l.cargo = st.component(h).len();
                }
                if l.held && MOTION.contains(&op) && l.moves.len() <= 16 {
                    l.moves.push(op as char);
                    l.cargo = l.cargo.max(st.component(h).len());
                }
            }
        }
    }
    patterns
}

impl Book {
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    fn log(
        &mut self,
        pattern: &Pattern,
        kind: &str,
        target: Option<&Puzzle>,
        before: Option<u32>,
        after: Option<u32>,
        runner: &str,
    ) {
        self.seq += 1;
        if self.events.len() == HISTORY {
            self.events.remove(0);
        }
        self.events.push(Event {
            seq: self.seq,
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            kind: kind.into(),
            moves: pattern.moves.clone(),
            title: pattern.title(),
            source: pattern.name.clone(),
            runner: runner.into(),
            target: target.map(|p| p.name.clone()),
            before,
            after,
            cargo: pattern.cargo,
            discovered: self.len(),
            transfers: self.transfers,
        });
    }
    pub fn learn(&mut self, patterns: Vec<Pattern>, restored: bool) -> bool {
        let old = self.len();
        for pattern in patterns {
            if self.len() >= LIMIT {
                break;
            }
            if self.entries.iter().any(|x| x.moves == pattern.moves) {
                continue;
            }
            self.entries.push(pattern.clone());
            self.log(
                &pattern,
                if restored { "restored" } else { "found" },
                None,
                None,
                None,
                &pattern.runner,
            );
        }
        old != self.len()
    }
    // Rotate through candidates and periodically favour those with evidence
    // of useful transfer. Do not retry the same small set indefinitely.
    pub fn select(&self, p: &Puzzle, cursor: usize) -> Option<Pattern> {
        if self.is_empty() || p.id.starts_with("seed:") {
            return None;
        }
        let mut list: Vec<_> = self.entries.iter().filter(|x| x.source != p.id).collect();
        if list.is_empty() {
            return None;
        }
        if cursor % 5 == 4 {
            list.sort_by(|a, b| {
                let rate = |x: &&Pattern| (x.wins + 1) as f64 / (x.attempts + 2) as f64;
                rate(b).total_cmp(&rate(a))
            });
            return Some(list[0].clone());
        }
        Some(list[(cursor - cursor / 5) % list.len()].clone())
    }
    pub fn tried(&mut self, x: &Pattern, n: u64) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.moves == x.moves) {
            e.attempts += n;
            self.trials += n;
        }
    }
    pub fn credit(
        &mut self,
        x: &Pattern,
        p: &Puzzle,
        runner: &str,
        before: Option<u32>,
        after: u32,
    ) {
        if x.source == p.id || before.is_some_and(|s| after >= s) {
            return;
        }
        let Some(e) = self.entries.iter_mut().find(|e| e.moves == x.moves) else {
            return;
        };
        e.wins += 1;
        self.transfers += 1;
        if let Some(b) = before {
            self.saved += u64::from(b - after)
        } else {
            self.firsts += 1
        }
        self.log(x, "transfer", Some(p), before, Some(after), runner);
    }
    pub fn revision(&self) -> u64 {
        self.seq
    }
    pub fn summary(&self) -> serde_json::Value {
        serde_json::json!({"count":self.len(),"limit":LIMIT,"trials":self.trials,"transfers":self.transfers,"firsts":self.firsts,"saved":self.saved,"seq":self.seq,"events":self.events})
    }
}

// Rebuild an input-to-output shuttle around the learned motion. Assign
// the target's reagent, and locate the correct port by simulating release.
fn shuttle(p: &Puzzle, m: &str, idx: usize, len: i32, rot: i32) -> Option<Solution> {
    let [product] = p.products.as_slice() else {
        return None;
    };
    if !m.contains(['a', 'd']) || m.contains(['w', 's', 'g', 't']) {
        return None;
    }
    let reagent = p.reagents.get(idx)?;
    if reagent.atoms.len() != product.atoms.len() {
        return None;
    }
    let delta = m
        .bytes()
        .map(|c| match c {
            b'a' => 1,
            b'd' => -1,
            _ => 0,
        })
        .sum::<i32>();
    if mod6(delta) == 0 {
        return None;
    }
    let origin = reagent.atoms.first()?;
    let mut a = orbit9::arm(
        ArmType::Arm1,
        0,
        0,
        rot,
        format!("f{m}r{}", orbit::turn(-delta, 6)),
    );
    a.len = len;
    let (du, dv) = DIRS[rot as usize];
    let mut s = Solution {
        arms: vec![a],
        inputs: vec![orbit9::io(idx, du * len - origin.u, dv * len - origin.v)],
        ..Default::default()
    };
    if reagent.atoms.len() == 1 && product.atoms[0].el == SALT && origin.el != SALT {
        let mut angle = 0;
        for c in m.bytes() {
            angle += match c {
                b'a' => 1,
                b'd' => -1,
                _ => 0,
            };
            if mod6(angle) != 0 && mod6(angle) != mod6(delta) {
                let (u, v) = DIRS[mod6(angle + rot) as usize];
                s.glyphs.push(GlyphPart {
                    kind: GlyphType::Calc,
                    u: u * len,
                    v: v * len,
                    rot: 0,
                });
                break;
            }
        }
    }
    let rt = compile(
        p,
        &s,
        CompileOpts {
            partial: true,
            ..Default::default()
        },
    )
    .ok()?;
    let mut st = State::new(&rt, false, false);
    for _ in 0..m.len() + 2 {
        st.step(&rt, None);
        if st.err.is_some() {
            return None;
        }
    }
    let rots: Vec<_> = (0..6).map(|d| place_molecule(product, 0, 0, d)).collect();
    s.outputs
        .push(orbit::find_output(&st, 0, &rots, &rt.footprint)?);
    Some(s)
}

pub struct Trial {
    pub checked: u64,
    pub win: Option<(Solution, Score)>,
}
pub fn transfer(p: &Puzzle, x: &Pattern, base: Option<(&Solution, u32)>, end: Instant) -> Trial {
    let mut trial = Trial {
        checked: 0,
        win: None,
    };
    if p.id == x.source
        || p.id.starts_with("seed:")
        || p.production
        || x.moves.is_empty()
        || x.moves.len() > 16
        || !x.moves.bytes().all(|c| MOTION.contains(&c))
    {
        return trial;
    }
    let cap = base.map_or(3000, |(_, n)| n.min(12000));
    let mut check = |s: Solution, stroke| {
        if !permitted(p, &s) {
            return false;
        }
        trial.checked += 1;
        let ev = evaluate(
            p,
            &s,
            EvalOpts {
                max_cycles: cap,
                early_stop: cap.min(2048),
                ..Default::default()
            },
        );
        if let Some(sc) = ev.score {
            if base.is_none_or(|(_, old)| sc.sum < old)
                && trial.win.as_ref().is_none_or(|(_, v)| sc.sum < v.sum)
                && extract(p, &s, "check", Some(stroke))
                    .iter()
                    .any(|a| a.moves == x.moves)
            {
                trial.win = Some((s, sc));
            }
        }
        trial.checked >= 20 || Instant::now() >= end
    };
    let variants = [x.moves.clone(), mirror(&x.moves)];
    // Try both handednesses at short reach first. Relative orientation can
    // change the footprint even when the tape and product are identical.
    for len in 1..=3 {
        for rot in 0..6 {
            for m in &variants {
                for idx in 0..p.reagents.len().min(4) {
                    if Instant::now() >= end {
                        return trial;
                    }
                    if let Some(s) = shuttle(p, m, idx, len, rot) {
                        if check(s, (0, 0)) {
                            return trial;
                        }
                    }
                }
            }
        }
    }
    for m in variants {
        let Some((sol, _)) = base else { continue };
        for (i, a) in sol.arms.iter().enumerate() {
            if a.kind.wheel()
                || a.tape.len() > 2048
                || !a.tape.is_ascii()
                || a.tape.contains(['X', 'B'])
                || m.contains(['g', 't']) && a.track.is_none()
                || m.contains(['w', 's']) && !a.kind.piston()
            {
                continue;
            }
            for (j, _) in a.tape.match_indices('f') {
                if Instant::now() >= end {
                    return trial;
                }
                let Some(n) = a.tape[j + 1..].find('r') else {
                    break;
                };
                let old = &a.tape[j + 1..j + 1 + n];
                if old.contains('f') || m.len() > n || old == m {
                    continue;
                }
                let mut s = sol.clone();
                let mut replacement = m.clone();
                if sol.arms.len() > 1 {
                    replacement += &"O".repeat(n - m.len())
                }
                s.arms[i].tape.replace_range(j + 1..j + 1 + n, &replacement);
                if check(s, (i, j)) {
                    return trial;
                }
            }
        }
    }
    trial
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn puzzle(id: &str, el: u8) -> Puzzle {
        let m = serde_json::json!({"atoms":[{"el":el,"u":0,"v":0}],"bonds":[]});
        serde_json::from_value(serde_json::json!({"id":id,"name":id,"reagents":[m],"products":[m]}))
            .unwrap()
    }
    #[test]
    fn loaded_motion_transfers_and_survives_restart() {
        let p = puzzle("a", 2);
        let q = puzzle("b", 3);
        let mut b = Book::default();
        for m in ["a", "d", "Oa"] {
            let s = shuttle(&p, m, 0, 1, 0).unwrap();
            assert!(evaluate(&p, &s, EvalOpts::stored()).score.is_some());
            b.learn(mine(&p, &s, "orbit"), false);
        }
        assert_eq!(b.len(), 1);
        assert!(b.select(&p, 0).is_none());
        assert!(b.select(&puzzle("seed:q", 2), 0).is_none());
        let x = b.select(&q, 0).unwrap();
        let run = |base| transfer(&q, &x, base, Instant::now() + Duration::from_secs(1));
        let trial = run(None);
        let (s, sc) = trial.win.unwrap();
        assert_eq!(
            evaluate(&q, &s, EvalOpts::stored()).score.unwrap().sum,
            sc.sum
        );
        assert!(run(Some((&s, sc.sum))).win.is_none());
        b.tried(&x, trial.checked);
        b.credit(&x, &q, "evolution", None, sc.sum);
        let old = shuttle(&q, "OOa", 0, 1, 0).unwrap();
        let sum = evaluate(&q, &old, EvalOpts::stored()).score.unwrap().sum;
        let (_, better) = run(Some((&old, sum))).win.unwrap();
        b.credit(&x, &q, "orbit", Some(sum), better.sum);
        let restored: Book = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(restored.transfers, 2);
        assert_eq!(restored.firsts, 1);
        assert_eq!(restored.saved, u64::from(sum - better.sum));
        assert_eq!(restored.summary(), b.summary());
    }
}
