//! Learn loaded motions from replay, independently of puzzle coordinates,
//! arm numbering and handedness. A book belongs to a race or a trainer,
//! never a global singleton used by standalone benchmarks.
use super::{foundry::retime::permitted, *};
use crate::geom::{mod6, DIRS};
use std::time::{SystemTime, UNIX_EPOCH};

mod evolution;
mod insights;
mod predict;
mod station;
use evolution::{pair_key, Paired};

const LIMIT: usize = 4096;
const HISTORY: usize = 160;

#[derive(Clone, Serialize, Deserialize)]
pub struct Pattern {
    pub moves: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    station: Option<Box<station::Station>>,
    pub source: String,
    pub name: String,
    pub runner: String,
    pub cargo: usize,
    pub attempts: u64,
    pub wins: u64,
    #[serde(default)]
    pub lineage: Lineage,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Lineage {
    pub parents: Vec<String>,
    pub generation: u32,
    pub method: String,
}
impl Pattern {
    pub fn title(&self) -> String {
        if let Some(st) = &self.station {
            return st.label();
        }
        let t = &self.moves;
        let mut parts = vec![];
        if t.contains('|') {
            parts.push("Two arms");
        }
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
    #[serde(default)]
    lineage: Lineage,
    discovered: usize,
    transfers: u64,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    entries: Vec<Pattern>,
    pub stations_scanned: bool,
    ledger: insights::Ledger,
    predictor: predict::Ranker,
    events: Vec<Event>,
    seq: u64,
    pub transfers: u64,
    pub trials: u64,
    pub firsts: u64,
    pub saved: u64,
    pub replacements: usize,
    pub evolved: u64,
    // Only the most recent rejected experiments are needed across restarts.
    rejected: std::collections::VecDeque<u64>,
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
    grab: i64,
    timed: String,
    last: Option<Atom>,
}

/// Include only moves between an actual pickup and release. Empty
/// returns, waits and rotations of reagent wheels aren't techniques.
pub fn mine(p: &Puzzle, s: &Solution, runner: &str) -> Vec<Pattern> {
    extract(p, s, runner, None)
}

fn extract(
    p: &Puzzle,
    s: &Solution,
    runner: &str,
    stroke: Option<&[(usize, usize)]>,
) -> Vec<Pattern> {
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
    if stroke.is_none() && station::eligible(p, s, &rt) {
        st.trace = Some(Box::default());
    }
    let mut handoffs = station::Handoffs::default();
    let mut loads: Vec<_> = rt.arms.iter().map(|_| Load::default()).collect();
    let mut patterns = vec![];
    let mut strokes = Vec::new();
    let horizon = rt
        .period
        .saturating_add(rt.arms.iter().map(|a| a.start).max().unwrap_or(0))
        .clamp(0, 2048) as u32;
    while !st.done && st.cycle < horizon {
        let tick = st.cycle as i64;
        st.step(&rt, None);
        if st.trace.as_ref().is_some_and(|t| t.len() > 65536) {
            st.trace = None;
        }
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
                if let Some(atom) = l.last.take() {
                    handoffs.release(i, tick, atom);
                }
                if l.held && (1..=16).contains(&l.moves.len()) && patterns.len() < 32 {
                    if stroke.is_none_or(|s| s.len() > 1)
                        && strokes.len() < 32
                        && l.timed.len() <= 16
                    {
                        strokes.push((l.grab, i, l.timed.clone(), l.cargo));
                    }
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
                            station: None,
                            lineage: Lineage::default(),
                        })
                    }
                }
                *l = Load::default();
            } else if let Some(&h) = st.arms[i].held.iter().find(|&&h| h != NO_ATOM) {
                if st.trace.is_some() {
                    let a = st.atoms[h as usize].clone();
                    if op == b'f' {
                        handoffs.pickup(i, tick, &a);
                    }
                    l.last = Some(a);
                }
                if op == b'f' && !l.held && stroke.is_none_or(|pos| pos.contains(&(i, t))) {
                    l.grab = tick;
                    l.held = true;
                    l.cargo = st.component(h).len();
                }
                if l.held && tick > l.grab && l.timed.len() <= 16 {
                    l.timed.push(if MOTION.contains(&op) {
                        op as char
                    } else {
                        'O'
                    });
                }
                if l.held && MOTION.contains(&op) && l.moves.len() <= 16 {
                    l.moves.push(op as char);
                    l.cargo = l.cargo.max(st.component(h).len());
                }
            }
        }
    }
    let lines = st
        .trace
        .as_ref()
        .map(|tr| station::split(p, s, &rt, tr, runner, &handoffs))
        .unwrap_or_default();
    // Pair overlapping loaded intervals only. Keep the relative pickup time,
    // internal waits and handedness of each stroke in the shared frame.
    strokes.sort_by_key(|s| (s.0, s.1));
    let limit = (patterns.len() + 8).min(32);
    'pairs: for (j, (t, i, m, c)) in strokes.iter().enumerate() {
        for (u, k, n, d) in &strokes[j + 1..] {
            if patterns.len() >= limit {
                break 'pairs;
            }
            if u - t > m.len() as i64 {
                break;
            }
            if i == k {
                continue;
            }
            let moves = pair_key(m, (u - t) as usize, n);
            if !patterns.iter().any(|a| a.moves == moves) {
                patterns.push(Pattern {
                    moves,
                    source: p.id.clone(),
                    name: p.name.clone(),
                    runner: runner.into(),
                    cargo: *c + *d,
                    attempts: 0,
                    wins: 0,
                    station: None,
                    lineage: Lineage::default(),
                });
            }
        }
    }
    patterns.extend(lines);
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
            lineage: pattern.lineage.clone(),
            discovered: self.len() + self.replacements,
            transfers: self.transfers,
        });
    }
    pub fn learn(&mut self, patterns: Vec<Pattern>, restored: bool) -> bool {
        let old = self.seq;
        for pattern in patterns {
            if self.entries.iter().any(|x| x.moves == pattern.moves) {
                continue;
            }
            if self.len() >= LIMIT {
                // Keep successful recipes and give newcomers a chance to be tried.
                let Some((i, _)) = self
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.attempts > 0 || pattern.wins > 0)
                    .min_by_key(|(_, e)| (e.wins, std::cmp::Reverse(e.attempts)))
                else {
                    continue;
                };
                if self.entries[i].wins > pattern.wins {
                    continue;
                }
                self.entries.remove(i);
                self.replacements += 1;
            }
            if pattern.lineage.generation > 0 {
                self.evolved += 1;
            }
            if !restored {
                self.ledger.discovery();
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
        old != self.seq
    }
    // Rotate through candidates and periodically favour those with evidence
    // of useful transfer. Do not retry the same small set indefinitely.
    pub fn select(&self, p: &Puzzle, cursor: usize) -> Option<Pattern> {
        if self.is_empty() || p.id.starts_with("seed:") {
            return None;
        }
        let n = self.len();
        let start = (cursor - cursor / 5) % n;
        // Bound time under the shared race lock. A rotating tournament
        // samples distant entries without sorting or allocating the full list.
        let pick = if cursor % 5 == 4 {
            (0..n.min(16))
                .map(|i| &self.entries[(start + i * (n / 16).max(1)) % n])
                .filter(|e| e.source != p.id)
                .max_by(|a, b| {
                    let rate = |x: &&Pattern| {
                        if self.predictor.ready() {
                            self.predictor.score(p, x)
                        } else {
                            (x.wins as f64 + 1.) / (x.attempts as f64 + 2.)
                        }
                    };
                    rate(a).total_cmp(&rate(b))
                })
        } else {
            (0..n.min(32))
                .map(|i| &self.entries[(start + i) % n])
                .find(|e| e.source != p.id)
        };
        pick.cloned()
    }
    pub fn training_status(&self) -> serde_json::Value {
        let latest = self
            .events
            .iter()
            .rev()
            .find(|e| e.kind == "transfer" && e.lineage.generation > 0);
        serde_json::json!({"count":self.len(),"limit":LIMIT,"evolved":self.evolved,
            "transfers":self.transfers,"latest":latest})
    }
    pub fn tried(&mut self, x: &Pattern, n: u64) {
        self.ledger.attempts(n);
        self.trials += n;
        if let Some(e) = self.entries.iter_mut().find(|e| e.moves == x.moves) {
            e.attempts += n;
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
        if let Some(e) = self.entries.iter_mut().find(|e| e.moves == x.moves) {
            e.wins += 1;
        } else {
            // A proposed child enters the population only after verified progress.
            let mut child = x.clone();
            child.source = p.id.clone();
            child.name = p.name.clone();
            child.runner = runner.into();
            child.wins = 1;
            child.attempts = 1;
            self.learn(vec![child], false);
        }
        self.ledger.gain(insights::clock(), &x.moves, before, after);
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
        let ancestry: Vec<_> = self
            .entries
            .iter()
            .filter(|x| !x.lineage.parents.is_empty())
            .map(|x| serde_json::json!({"moves":x.moves,"lineage":x.lineage,"wins":x.wins}))
            .collect();
        serde_json::json!({
            "count":self.len(), "limit":LIMIT, "evolved":self.evolved,
            "replacements":self.replacements, "ancestry":ancestry,
            "paired":self.entries.iter().filter(|x|x.moves.contains('|')).count(),
            "trials":self.trials, "transfers":self.transfers, "firsts":self.firsts,
            "saved":self.saved, "seq":self.seq, "events":self.events
        })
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
    if let Some(st) = &x.station {
        if x.source == p.id || p.production || p.id.starts_with("seed:") {
            return trial;
        }
        return st.replay(p, base, end, trial);
    }
    if x.moves.contains('|') {
        return Paired::replay(p, x, base, end, trial);
    }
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
                && extract(p, &s, "check", Some(&[stroke]))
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

#[cfg(test)]
mod evolution_tests {
    use super::*;
    use std::time::Duration;
    fn end() -> Instant {
        Instant::now() + Duration::from_secs(2)
    }
    fn single(id: &str, el: u8) -> Puzzle {
        let m = serde_json::json!({"atoms":[{"el":el,"u":0,"v":0}],"bonds":[]});
        serde_json::from_value(serde_json::json!({"id":id,"name":id,"reagents":[m],"products":[m]}))
            .unwrap()
    }
    fn source() -> Pattern {
        let p = single("source", 2);
        mine(&p, &shuttle(&p, "a", 0, 1, 0).unwrap(), "orbit").remove(0)
    }
    #[test]
    fn child_only_enters_on_verified_win_and_can_become_a_parent() {
        let mut b = Book::default();
        b.learn(vec![source()], false);
        let q = single("target", 3);
        let (x, key) = b.propose(&q, 0, 1, false).unwrap();
        assert_eq!(x.moves, "aa");
        assert_eq!(b.len(), 1);
        let trial = transfer(&q, &x, None, end());
        b.observe(&q, &x, key, &trial, end());
        let (_, sc) = trial.win.unwrap();
        b.credit(&x, &q, "evolution", None, sc.sum);
        assert_eq!((b.len(), b.evolved, b.transfers), (2, 1, 1));
        let next = single("next", 4);
        let descendant = (0..100)
            .filter_map(|k| b.propose(&next, 2, k, false))
            .map(|(x, _)| x)
            .find(|x| x.lineage.generation == 2 && x.lineage.method == "splice")
            .unwrap();
        assert_eq!(descendant.lineage.parents.len(), 2);
        assert!(transfer(&next, &descendant, None, end()).win.is_some());
    }
    #[test]
    fn remember_failures_by_machine_and_restore_legacy_data() {
        let mut b = Book::default();
        b.learn(vec![source()], false);
        let q = single("target", 3);
        let s = shuttle(&q, "a", 0, 1, 0).unwrap();
        let base = Some((&s, 1));
        let context = Book::context_key(&q, base);
        let (x, k) = b.propose(&q, context, 1, false).unwrap();
        let trial = transfer(&q, &x, base, end());
        assert!(trial.win.is_none());
        b.observe(&q, &x, k, &trial, Instant::now());
        assert!(b.propose(&q, context, 1, false).is_some());
        b.observe(&q, &x, k, &trial, end());
        let b: Book = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert!(b.propose(&q, context, 1, false).is_none());
        assert!(b
            .propose(&q, Book::context_key(&q, None), 1, false)
            .is_some());
        assert_eq!(b.evolved, 0);
        let mut old = serde_json::to_value(&b).unwrap();
        old["entries"][0].as_object_mut().unwrap().remove("lineage");
        old["events"][0].as_object_mut().unwrap().remove("lineage");
        old.as_object_mut().unwrap().remove("rejected");
        assert_eq!(serde_json::from_value::<Book>(old).unwrap().len(), 1);
    }
    #[test]
    fn coordinated_replay_shortens_both_tapes() {
        let mut p = single("source", 2);
        let q = single("other", 3);
        p.reagents.extend(q.reagents.clone());
        p.products.extend(q.products.clone());
        let mut s = shuttle(&single("source", 2), "a", 0, 1, 0).unwrap();
        let mut arm = s.arms[0].clone();
        arm.u += 6;
        s.arms.push(arm);
        s.inputs.push(orbit9::io(1, 7, 0));
        s.outputs.push(orbit9::io(1, 6, 1));
        let score =
            |p: &Puzzle, s: &Solution| evaluate(p, s, EvalOpts::stored()).score.unwrap().sum;
        let optimal = score(&p, &s);
        let pair = mine(&p, &s, "orbit")
            .into_iter()
            .find(|x| x.moves.contains('|'))
            .unwrap();
        assert_eq!(pair.moves, "a|0|a");
        p.id = "other".into();
        let mut book = Book::default();
        book.learn(vec![pair.clone()], false);
        let retimed = book.propose(&p, 0, 1, true).unwrap().0;
        assert_eq!(retimed.moves, "a|1|a");
        assert_eq!(retimed.lineage.parents, vec![pair.moves.clone()]);
        assert!(book.propose(&p, 0, 1, false).is_none());
        for a in &mut s.arms {
            a.tape = "fOOard".into();
        }
        let old = score(&p, &s);
        assert!(old > optimal);
        let (win, sc) = transfer(&p, &pair, Some((&s, old)), end()).win.unwrap();
        assert_eq!(score(&p, &win), sc.sum);
        assert_eq!(sc.sum, optimal);
        assert!(win.arms.iter().all(|a| a.tape == "fard"));
    }
    #[test]
    fn full_book_retires_tested_losers() {
        let mut b = Book::default();
        let mut x = source();
        for i in 0..LIMIT {
            x.moves = (0..12)
                .map(|k| if i & (1 << k) == 0 { 'a' } else { 'q' })
                .collect();
            x.attempts = i as u64;
            x.wins = if i == LIMIT - 1 { 2 } else { 0 };
            b.learn(vec![x.clone()], false);
        }
        let protected = x.moves;
        assert!(b.learn(vec![source()], false));
        assert_eq!((b.len(), b.replacements), (LIMIT, 1));
        assert!(b.entries.iter().any(|e| e.moves == protected));
        assert_eq!(b.events.last().unwrap().discovered, LIMIT + 1);
    }
}
