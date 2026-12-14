//! Training data: demonstrations (any solution → decision sequence), hindsight relabelling (random
//! machine → the puzzle it solves) and the replay store that both imitation and self-play feed.
//! Episodes are stored compactly (layout + one byte per decision + policy targets); observations
//! are regenerated on demand by replaying the simulator, in parallel.

use super::env::*;
use super::feat::*;
use crate::chem::*;
use crate::geom::*;
use crate::sim::*;
use crate::solvers::evo::{Evo, EvoOpts};
use std::collections::HashMap;
use std::sync::Arc;

/// Policy targets of an episode, one row per decision, kept sparse: most rows are one-hot, and a row has N_ACT
/// entries. Row `j` is `ent[start[j]..start[j + 1]]`.
#[derive(Clone, Debug, Default)]
pub struct Targets { pub start: Vec<u32>, pub ent: Vec<(u8, f32)> }
impl Targets {
    pub fn push(&mut self, row: &[f32]) {
        if self.start.is_empty() { self.start.push(0); }
        self.ent.extend(row.iter().enumerate().filter(|(_, &p)| p > 0.0).map(|(a, &p)| (a as u8, p)));
        self.start.push(self.ent.len() as u32);
    }
    pub fn push_one(&mut self, a: usize) { let mut row = [0f32; N_ACT]; row[a] = 1.0; self.push(&row); }
    pub fn len(&self) -> usize { self.start.len().saturating_sub(1) }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    pub fn entries(&self, j: usize) -> &[(u8, f32)] { &self.ent[self.start[j] as usize..self.start[j + 1] as usize] }
    pub fn row(&self, j: usize) -> [f32; N_ACT] { let mut r = [0f32; N_ACT]; for &(a, p) in self.entries(j) { r[a as usize] = p; } r }
}

/// One episode: the instruction executed at every decision (`!` = END), the policy target of every
/// decision and the value target.
#[derive(Clone, Debug)]
pub struct Episode {
    pub task: Arc<Task>,
    pub exec: Vec<u8>,
    pub policy: Targets,
    pub value: f32,
    pub max_len: u32,
    /// 0 leaderboard, 1 solver, 2 hindsight, 3 self-play
    pub source: u8,
    pub outcome: Option<Outcome>,
    /// snapshots along a long episode, so that sampling need not replay it from the start
    pub marks: std::sync::OnceLock<Vec<Env>>,
    /// a macro episode's program and search results, so that replaying it needs no search
    pub mrec: Option<Arc<super::macros::MacroRec>>,
}

pub const SRC_LEADERBOARD: u8 = 0;
pub const SRC_SOLVER: u8 = 1;
pub const SRC_HINDSIGHT: u8 = 2;
pub const SRC_SELFPLAY: u8 = 3;
pub const SOURCE_NAMES: [&str; 4] = ["leaderboard", "solver", "hindsight", "selfplay"];
/// What a batch draws by: the four sources for ordinary episodes, and macro episodes of any source on their own.
pub const N_KINDS: usize = 5;
pub const KIND_MACRO: usize = 4;
pub fn kind(ep: &Episode) -> usize { if ep.mrec.is_some() { KIND_MACRO } else { ep.source.min(3) as usize } }

/// Turn a complete solution into a decision sequence for its layout. The instruction an arm executes
/// at every cycle becomes the target (relabelled to no-op where it does nothing). When no arm's tape
/// wraps past the period the sequence ends with END and replays to exactly the same program;
/// otherwise the first `period + latest start` cycles are kept as plain demonstrations.
pub fn demo_from_solution(key: &str, p: &Puzzle, sol: &Solution, max_len: u32, value: f32, source: u8) -> Result<Episode, String> {
    let mut rt = compile(p, sol, CompileOpts::default())?;
    if rt.arms.iter().any(|a| a.halts) { return Err("a halting arm has no loop to learn".into()); }
    for a in &mut rt.arms { for c in &mut a.tape { if *c == b'o' { *c = b'O'; } } }
    let period = rt.period.max(1) as u32;
    let max_start = rt.arms.iter().map(|a| a.start).max().unwrap_or(0).max(0) as u32;
    let exact = rt.arms.iter().all(|a| a.tape.is_empty() || a.start as u32 + a.tape.len() as u32 <= period);
    let cycles = if exact { period } else { period + max_start };
    // Bound the loop and the startup separately. A delayed arm may need
    // extra rows to expose its full tape without extending the actor horizon.
    if cycles > max_len && (period > max_len || max_start > max_len.min(32)) {
        return Err(format!("program too long ({cycles} cycles)"));
    }
    let mut task = Task::new(key, p.clone(), sol.clone())?;
    // self-play may run as long as this machine does, within reason: long episodes eat search slots
    if let Some(t) = Arc::get_mut(&mut task) {
        t.limit = (cycles + cycles / 4 + 4).min(SELFPLAY_LIMIT);
        t.timing = rt.arms.iter().map(|a| (a.start as u32, a.tape.len() as u32)).collect();
    }
    let mut env = Env::new(task.clone(), max_len.max(cycles + 1));
    let n = env.n_arms();
    let mut exec = Vec::with_capacity(cycles as usize * n + 1);
    let mut policy = Targets::default();
    for c in 0..cycles {
        for i in 0..n {
            let a = &rt.arms[i];
            let idx = c as i64 - a.start as i64;
            let ins = if a.tape.is_empty() || idx < 0 { b'O' } else { let j = (idx % period as i64) as usize; if j < a.tape.len() { a.tape[j] } else { b'O' } };
            let ins = if ins == b' ' { b'O' } else { ins };
            let ai = action_index(ins);
            let tgt = if env.useful(ai) { ai } else { 0 };
            policy.push_one(tgt);
            exec.push(ins);
            env.exec(ins);
            if let Some(e) = env.st.err.clone() { return Err(format!("replay failed at cycle {c}: {e}")); }
        }
    }
    if exact {
        policy.push_one(END);
        exec.push(b'!');
    }
    Ok(Episode { task, exec, policy, value, max_len: max_len.max(cycles + 1), source, outcome: None, marks: Default::default(), mrec: None })
}

/// Replays an episode up to decision `j` (exclusive) and returns the env there.
pub fn replay_to(ep: &Episode, j: usize) -> Env {
    let j = j.min(ep.exec.len());
    let run = |mut env: Env, from: usize, to: usize| {
        for &c in &ep.exec[from..to] { if (c == b'!' && env.macros.is_none()) || env.done { break; } env.exec(c); }
        env
    };
    let start = || { let mut e = Env::new(ep.task.clone(), ep.max_len); if let Some(r) = &ep.mrec { e.attach(r.clone()); } e };
    if ep.exec.len() < MARK_EVERY { return run(start(), 0, j); }
    // Keep the old snapshot count, but spend every slot on a nonzero
    // prefix. The initial board can be reconstructed directly. Space the
    // marks evenly, including the final partial interval.
    let stride = ep.exec.len().div_ceil(ep.exec.len().div_ceil(MARK_EVERY) + 1);
    if j < stride { return run(start(), 0, j); }
    let marks = ep.marks.get_or_init(|| {
        let mut env = start();
        let mut out = vec![];
        for k in 1..=(ep.exec.len() - 1) / stride {
            env = run(env, (k - 1) * stride, k * stride);
            out.push(env.clone());
        }
        out
    });
    let k = (j / stride).min(marks.len());
    run(marks[k - 1].clone(), k * stride, j)
}
/// Longest self-play episode on a layout with a known machine, in cycles.
const SELFPLAY_LIMIT: u32 = 256;
/// Decisions between snapshots of a long episode.
const MARK_EVERY: usize = 64;

// ---------------------------------------------------------------- hindsight relabelling

/// The free molecule containing `slot` as a puzzle molecule (relative to its first atom), or None
/// when it is held, partly triplex-bonded, or a single atom.
fn free_molecule(st: &State, slot: u32) -> Option<(Molecule, (i32, i32))> {
    let comp = st.component(slot);
    if comp.len() < 2 { return None; }
    let atoms: Vec<Atom> = comp.iter().map(|&s| st.atoms[s as usize]).collect();
    if atoms.iter().any(|a| a.g > 0) { return None; }
    for a in &atoms { for d in 0..6 { let x = (a.t >> (3 * d)) & 7; if x != 0 && x != 7 { return None; } } }
    let (u0, v0) = (atoms[0].u, atoms[0].v);
    let index: HashMap<(i32, i32), usize> = atoms.iter().enumerate().map(|(i, a)| ((a.u, a.v), i)).collect();
    let mut bonds = vec![];
    for (i, a) in atoms.iter().enumerate() {
        for d in 0..3usize {
            let (nu, nv) = (a.u + DIRS[d].0, a.v + DIRS[d].1);
            let Some(&j) = index.get(&(nu, nv)) else { continue };
            if a.b & (1 << d) != 0 { bonds.push(Bond { i, j, triplex: false, colors: 0 }); }
            else if (a.t >> (3 * d)) & 7 != 0 { bonds.push(Bond { i, j, triplex: true, colors: ((a.t >> (3 * d)) & 7) as u8 }); }
        }
    }
    let mol = Molecule { atoms: atoms.iter().map(|a| MolAtom { el: a.el, u: a.u - u0, v: a.v - v0 }).collect(), bonds, open: vec![] };
    Some((mol, (u0, v0)))
}

fn same_formula(a: &Molecule, b: &Molecule) -> bool {
    let mut x: Vec<u8> = a.atoms.iter().map(|q| q.el).collect(); x.sort();
    let mut y: Vec<u8> = b.atoms.iter().map(|q| q.el).collect(); y.sort();
    x == y && a.bonds.len() == b.bonds.len()
}

/// Hindsight: a random machine for `base`'s reagents and parts; any molecule it leaves lying free
/// becomes the product of a new puzzle, with an output placed where the molecule lies. Returns the
/// (minimised) machine and its puzzle when the result is a valid solution.
pub fn hindsight(base: &Puzzle, seed: u32, minimise_evals: usize) -> Option<(Puzzle, Solution, Score)> {
    let mut rng = Rng::new(seed ^ 0x9e37_79b9);
    for attempt in 0..12u32 {
        let s = seed.wrapping_mul(31).wrapping_add(attempt * 1_000_003);
        if let Some(x) = hindsight_once(base, s, &mut rng, minimise_evals) { return Some(x); }
    }
    None
}

fn mol_key(m: &Molecule, at: (i32, i32)) -> String {
    let mut a: Vec<(i32, i32, u8)> = m.atoms.iter().map(|x| (x.u, x.v, x.el)).collect(); a.sort();
    format!("{at:?}{a:?}{}", m.bonds.len())
}

fn hindsight_once(base: &Puzzle, seed: u32, rng: &mut Rng, minimise_evals: usize) -> Option<(Puzzle, Solution, Score)> {
    if seed % 4 == 0 {
        if let Some(s) = crate::solvers::orbit11::invent::machine(base, rng) {
            if let Some(x) = relabel(base, s, seed, rng, minimise_evals) { return Some(x); }
        }
    }
    let mut evo = Evo::new(base, seed, EvoOpts::v2());
    let sol = evo.random_solution()?;
    relabel(base, sol, seed, rng, minimise_evals)
}

/// Any machine, relabelled: the molecule it leaves lying free becomes the product of a new puzzle.
/// Failed self-play programs that closed their loop go through here too, which turns them into
/// correct demonstrations that end with END.
pub fn relabel(base: &Puzzle, mut sol: Solution, seed: u32, rng: &mut Rng, minimise_evals: usize) -> Option<(Puzzle, Solution, Score)> {
    sol.outputs.clear();
    let rt = compile(base, &sol, CompileOpts { allow_empty: false, partial: true }).ok()?;
    let blocked: std::collections::HashSet<u32> = rt.footprint.iter().copied().collect();
    let mut st = State::new(&rt, false, false);
    let period = rt.period.max(1) as u32;
    let horizon = (rt.arms.iter().map(|a| a.start).max().unwrap_or(0) as u32 + 4 * period).min(300);
    // molecule (with position) -> cycles at which it was seen lying free
    let mut seen_at: HashMap<String, (Molecule, (i32, i32), Vec<u32>)> = HashMap::new();
    while st.cycle < horizon && st.err.is_none() {
        st.step(&rt, None);
        if st.err.is_some() { break; }
        let mut seen = std::collections::HashSet::new();
        for (slot, _) in st.alive_atoms() {
            if seen.contains(&slot) { continue; }
            let comp = st.component(slot);
            for &s in &comp { seen.insert(s); }
            let Some((m, at)) = free_molecule(&st, slot) else { continue };
            if m.atoms.iter().any(|x| blocked.contains(&hex_key(x.u + at.0, x.v + at.1))) { continue; }
            seen_at.entry(mol_key(&m, at)).or_insert_with(|| (m, at, vec![])).2.push(st.cycle);
        }
    }
    // prefer molecules that reappear at the same place one period later (a steady loop)
    let mut cands: Vec<(f64, Molecule, (i32, i32))> = seen_at.into_values().filter_map(|(m, at, cyc)| {
        let periodic = cyc.iter().any(|&c| cyc.contains(&(c + period)));
        let trivial = base.reagents.iter().any(|r| same_formula(r, &m));
        if trivial && !rng.chance(0.1) { return None; }
        Some((if periodic { 2.0 } else { 0.0 } + rng.next_f64(), m, at))
    }).collect();
    cands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    for (_, mol, (u, v)) in cands.into_iter().take(4) {
        let mut p = base.clone();
        p.id = format!("hs:{seed}");
        p.name = format!("hindsight {seed}");
        p.products = vec![mol];
        p.output_scale = 1;
        let mut s = sol.clone();
        s.outputs = vec![IoPart { idx: 0, u, v, rot: 0 }];
        let r = evaluate(&p, &s, EvalOpts { max_cycles: 600, ..Default::default() });
        if let Some(score) = r.score { return Some(minimise(&p, s, score, minimise_evals)); }
    }
    None
}

/// Greedy clean-up: drop instructions, glyphs and idle arms while the solution stays valid and its
/// Sum does not get worse.
pub fn minimise(p: &Puzzle, mut sol: Solution, mut score: Score, budget: usize) -> (Puzzle, Solution, Score) {
    let mut evals = 0;
    let try_it = |cand: &Solution, score: &mut Score, evals: &mut usize| -> bool {
        *evals += 1;
        let r = evaluate(p, cand, EvalOpts { max_cycles: (score.cycles * 2 + 50).min(2000), ..Default::default() });
        match r.score { Some(s) if s.sum <= score.sum => { *score = s; true } _ => false }
    };
    let mut changed = true;
    while changed && evals < budget {
        changed = false;
        for gi in (0..sol.glyphs.len()).rev() {
            if evals >= budget { break; }
            let mut c = sol.clone(); c.glyphs.remove(gi);
            if try_it(&c, &mut score, &mut evals) { sol = c; changed = true; }
        }
        for ai in 0..sol.arms.len() {
            let tape: Vec<u8> = sol.arms[ai].tape.bytes().collect();
            for j in (0..tape.len()).rev() {
                if evals >= budget { break; }
                if matches!(tape[j], b'O' | b'X' | b' ') { continue; }
                let mut c = sol.clone();
                let mut t: Vec<u8> = c.arms[ai].tape.bytes().collect();
                if j >= t.len() { continue; }
                t.remove(j);
                c.arms[ai].tape = String::from_utf8(t).unwrap();
                if try_it(&c, &mut score, &mut evals) { sol = c; changed = true; }
            }
        }
        for ai in (0..sol.arms.len()).rev() {
            if sol.arms.len() > 1 && sol.arms[ai].tape.bytes().all(|c| c == b'O' || c == b'X') {
                let mut c = sol.clone(); c.arms.remove(ai);
                if try_it(&c, &mut score, &mut evals) { sol = c; changed = true; }
            }
        }
    }
    (p.clone(), sol, score)
}

// ---------------------------------------------------------------- replay store

#[derive(Clone, Debug, Default)]
pub struct Batch {
    pub b: usize,
    pub max_tok: usize,
    pub toks: Vec<u8>,
    pub pos: Vec<i16>,
    pub ntok: Vec<i32>,
    pub mask: Vec<bool>,
    pub policy: Vec<f32>,
    pub value: Vec<f32>,
    pub source: Vec<u8>,
    pub intent: Vec<u8>,
}
impl Batch {
    pub fn new(b: usize, max_tok: usize) -> Batch {
        Batch { b, max_tok, toks: vec![0; b * max_tok * N_SLOTS], pos: vec![0; b * max_tok * 2], ntok: vec![0; b], mask: vec![false; b * N_ACT], policy: vec![0.0; b * N_ACT], value: vec![0.0; b], source: vec![0; b], intent: vec![] }
    }
    /// Fill row `i` from an env (observation + mask).
    pub fn fill(&mut self, i: usize, env: &Env, rot: i32) -> [bool; N_ACT] {
        let t = self.max_tok;
        let n = env.observe(rot, &mut self.toks[i * t * N_SLOTS..(i + 1) * t * N_SLOTS], &mut self.pos[i * t * 2..(i + 1) * t * 2], t);
        self.ntok[i] = n as i32;
        let m = env.legal_mask();
        self.mask[i * N_ACT..(i + 1) * N_ACT].copy_from_slice(&m);
        m
    }
}

/// Absolute endpoints keep the remaining weighted draws valid after a FIFO
/// eviction. Arc handles stay valid when the global checkpoint order shifts.
#[derive(Default)]
struct DecisionIndex(std::collections::VecDeque<(usize, Arc<Episode>)>);
impl DecisionIndex {
    fn append(&mut self, ep: &Arc<Episode>) {
        let end = self.0.back().map_or(0, |x| x.0) + ep.exec.len();
        self.0.push_back((end, ep.clone()));
    }
    fn remove(&mut self, ep: &Arc<Episode>) {
        if self.0.front().is_some_and(|x| Arc::ptr_eq(&x.1, ep)) {
            self.0.pop_front();
        } else {
            // The macro bucket mixes permanent demos and evictable games.
            let i = self.0.iter().position(|x| Arc::ptr_eq(&x.1, ep)).unwrap();
            self.0.remove(i);
            for (end, _) in self.0.range_mut(i..) { *end -= ep.exec.len(); }
        }
    }
    fn draw(&self, rng: &mut Rng) -> (Arc<Episode>, usize) {
        let (end, first) = self.0.front().unwrap();
        let base = end - first.exec.len();
        let x = base + rng.int(self.0.back().unwrap().0 - base);
        let i = self.0.partition_point(|(end, _)| *end <= x);
        let (end, ep) = &self.0[i];
        (ep.clone(), x - (end - ep.exec.len()))
    }
}

fn solved_game(ep: &Episode) -> bool {
    kind(ep) == SRC_SELFPLAY as usize && ep.outcome.as_ref().is_some_and(|o| o.ok)
}

pub struct Replay {
    pub eps: std::collections::VecDeque<Arc<Episode>>,
    pub capacity: usize,
    pub decisions: usize,
    prefix: Vec<usize>,
    sources: [DecisionIndex; N_KINDS],
    solved: DecisionIndex,
    oldest: [Option<usize>; 4],
    pub produced: u64,
    pub sampled: u64,
    pub added: [u64; 4],
    by_src: [usize; N_KINDS],
    /// largest share of the buffer self-play may take before it evicts its own oldest episodes
    pub selfplay_share: f64,
}

impl Replay {
    pub fn new(capacity_decisions: usize) -> Replay {
        Replay { eps: Default::default(), capacity: capacity_decisions, decisions: 0, prefix: vec![], sources: Default::default(), solved: DecisionIndex::default(), oldest: [None; 4], produced: 0, sampled: 0, added: [0; 4], by_src: [0; N_KINDS], selfplay_share: 0.7 }
    }
    pub fn push(&mut self, ep: Episode) {
        if ep.exec.is_empty() { return; }
        self.decisions += ep.exec.len();
        self.added[ep.source.min(3) as usize] += 1;
        if kind(&ep) == SRC_SELFPLAY as usize { self.produced += ep.exec.len() as u64; }
        self.by_src[kind(&ep)] += ep.exec.len();
        let ep = Arc::new(ep);
        self.oldest[ep.source.min(3) as usize].get_or_insert(self.eps.len());
        self.sources[kind(&ep)].append(&ep);
        if solved_game(&ep) { self.solved.append(&ep); }
        self.eps.push_back(ep);
        // When full, evict the oldest self-play episode while self-play holds more than
        // `selfplay_share` of the buffer, otherwise the oldest hindsight episode (or self-play when
        // no hindsight is left). Leaderboard and solver demonstrations are a fixed set that cannot
        // be regenerated, so they are never evicted, even if they alone exceed the capacity.
        while self.decisions > self.capacity {
            let sp = self.by_src[SRC_SELFPLAY as usize] as f64;
            let first = if sp > self.selfplay_share * self.capacity as f64 { SRC_SELFPLAY } else { SRC_HINDSIGHT };
            let Some(idx) = self.oldest[first as usize].or_else(|| self.oldest[2..].iter().flatten().copied().min()) else { break };
            let old = self.eps.remove(idx).unwrap();
            let src = old.source.min(3);
            for pos in self.oldest.iter_mut().flatten() {
                if *pos > idx { *pos -= 1; }
            }
            self.oldest[src as usize] = self.eps.range(idx..)
                .position(|e| e.source.min(3) == src).map(|i| idx + i);
            self.prefix.truncate(idx);
            self.sources[kind(&old)].remove(&old);
            if solved_game(&old) { self.solved.remove(&old); }
            self.decisions -= old.exec.len();
            self.by_src[kind(&old)] -= old.exec.len();
        }
    }
    /// Decisions by kind (`N_KINDS`).
    pub fn counts(&self) -> [usize; N_KINDS] { self.by_src }
    // Uniform draws alone need the global prefix. Extend from the first
    // evicted position to preserve exact insertion order and RNG behaviour.
    fn extend_prefix(&mut self) {
        let mut s = self.prefix.last().copied().unwrap_or(0);
        for e in self.eps.range(self.prefix.len()..) {
            s += e.exec.len();
            self.prefix.push(s);
        }
    }

    pub fn pick(&mut self, b: usize, seed: u32, augment: bool, weights: Option<[f32; N_KINDS]>) -> Vec<(Arc<Episode>, usize, i32)> {
        self.pick_mixed(b, seed, augment, weights, 0.)
    }

    /// Draw a source by total mass, then a decision within it. Rare sources
    /// cannot exhaust a rejection budget. Unweighted draws keep the old RNG sequence.
    pub fn pick_mixed(&mut self, b: usize, seed: u32, augment: bool, weights: Option<[f32; N_KINDS]>, priority: f64) -> Vec<(Arc<Episode>, usize, i32)> {
        if weights.is_none() { self.extend_prefix(); }
        if self.decisions == 0 { return vec![]; }
        let mut rng = Rng::new(seed.max(1));
        let mut picks = Vec::with_capacity(b);
        let mut total = 0.;
        let mut ends = [0.; N_KINDS];
        if let Some(w) = weights {
            for k in 0..N_KINDS {
                if w[k].is_finite() { total += self.by_src[k] as f64 * w[k].max(0.) as f64; }
                ends[k] = total;
            }
            if total == 0. { return picks; }
        }
        for _ in 0..b {
            let (ep, j) = if weights.is_some() {
                let target = rng.next_f64() * total;
                let k = ends.partition_point(|&end| end <= target);
                let mut index = &self.sources[k];
                if k == SRC_SELFPLAY as usize {
                    self.sampled += 1;
                    if priority > 0. && !self.solved.0.is_empty() && rng.chance(priority) { index = &self.solved; }
                }
                index.draw(&mut rng)
            } else {
                let x = rng.int(self.decisions);
                let i = self.prefix.partition_point(|&p| p <= x);
                (self.eps[i].clone(), x - if i == 0 { 0 } else { self.prefix[i - 1] })
            };
            picks.push((ep, j, if augment { rng.int(6) as i32 } else { 0 }));
        }
        picks
    }
    pub fn sample(&mut self, b: usize, max_tok: usize, seed: u32, augment: bool, source_weight: Option<[f32; N_KINDS]>, threads: usize) -> Batch {
        let picks = self.pick(b, seed, augment, source_weight);
        build_batch(&picks, max_tok, threads)
    }
}

/// Observations, masks and targets for picked decisions (replays every episode, in parallel).
pub fn build_batch(picks: &[(Arc<Episode>, usize, i32)], max_tok: usize, threads: usize) -> Batch {
    build_labelled_batch(picks, max_tok, threads, false)
}

pub fn build_labelled_batch(picks: &[(Arc<Episode>, usize, i32)], max_tok: usize, threads: usize, labels: bool) -> Batch {
    let b = picks.len();
    let mut batch = Batch::new(b, max_tok);
    if b == 0 { return batch; }
    let threads = threads.max(1).min(b);
    let chunk = b.div_ceil(threads);
    // Give each worker exclusive output rows. No per-worker Batch allocation
    // or serial merge pass, and the pick order is independent of scheduling.
    fn rows<'a, T>(buf: &mut &'a mut [T], count: usize) -> &'a mut [T] {
        let (head, tail) = std::mem::take(buf).split_at_mut(count);
        *buf = tail;
        head
    }
    let mut toks = batch.toks.as_mut_slice();
    let mut pos = batch.pos.as_mut_slice();
    let mut ntok = batch.ntok.as_mut_slice();
    let mut mask = batch.mask.as_mut_slice();
    let mut policy = batch.policy.as_mut_slice();
    let mut value = batch.value.as_mut_slice();
    if labels { batch.intent.resize(b, 0); }
    let mut intent = batch.intent.as_mut_slice();
    let mut source = batch.source.as_mut_slice();
    std::thread::scope(|sc| {
        for ps in picks.chunks(chunk) {
            let n = ps.len();
            let stride = max_tok * N_SLOTS;
            let toks = rows(&mut toks, n * stride);
            let pos = rows(&mut pos, n * max_tok * 2);
            let ntok = rows(&mut ntok, n);
            let mask = rows(&mut mask, n * N_ACT);
            let policy = rows(&mut policy, n * N_ACT);
            let value = rows(&mut value, n);
            let intent = rows(&mut intent, if labels { n } else { 0 });
            let source = rows(&mut source, n);
            sc.spawn(move || {
                for (i, (ep, j, rot)) in ps.iter().enumerate() {
                    let env = replay_to(ep, *j);
                    ntok[i] = env.observe(*rot, &mut toks[i * stride..(i + 1) * stride],
                        &mut pos[i * max_tok * 2..(i + 1) * max_tok * 2], max_tok) as i32;
                    let mut legal = env.legal_mask();
                    // A later arm in this cycle can make the demonstrated action legal.
                    for &(a, p) in ep.policy.entries(*j) {
                        legal[a as usize] = true;
                        policy[i * N_ACT + a as usize] = p;
                    }
                    mask[i * N_ACT..(i + 1) * N_ACT].copy_from_slice(&legal);
                    value[i] = ep.value;
                    source[i] = ep.source;
                    if labels { intent[i] = super::patterns::intent(env, ep, *j); }
                }
            });
        }
    });
    batch
}

// ---------------------------------------------------------------- leaderboard demonstrations

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct LbStats { pub records: usize, pub simulated: usize, pub exact: usize, pub demos: usize, pub with_end: usize, pub skipped: std::collections::BTreeMap<String, usize> }

/// Every record of the community leaderboard repository (`repo`, a clone of
/// zachtronics-leaderboards/om-leaderboard) whose puzzle is in `puzzles` (keyed by file id) and
/// whose score our simulator reproduces exactly (cycles, cost, area) becomes a demonstration. Value
/// target: rank by Sum among the puzzle's records (best +1 … worst −0.5).
pub fn leaderboard_demos(repo: &std::path::Path, puzzles: &HashMap<String, Puzzle>, max_len: u32, threads: usize) -> (Vec<Episode>, LbStats) {
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        if let Ok(rd) = std::fs::read_dir(d) { for e in rd.flatten() { let p = e.path(); if p.is_dir() { walk(&p, out); } else if p.extension().map_or(false, |x| x == "json") { out.push(p); } } }
    }
    let mut files = vec![];
    walk(repo, &mut files);
    files.sort();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new((vec![], LbStats::default()));
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1) {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= files.len() { break; }
                let skip = |why: &str| { let mut r = results.lock().unwrap(); r.1.records += 1; *r.1.skipped.entry(why.to_string()).or_default() += 1; };
                let Some(rec) = std::fs::read_to_string(&files[i]).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) else { continue };
                let sc = &rec["score"];
                if sc["overlap"].as_bool() == Some(true) { skip("overlap"); continue; }
                let Some(cycles) = sc["cycles"].as_u64() else { skip("no cycles"); continue };
                let Some(dp) = rec["dataPath"].as_str() else { skip("no solution"); continue };
                let Ok(bytes) = std::fs::read(repo.join(dp)) else { skip("missing file"); continue };
                let Ok(sf) = crate::files::parse_solution(&bytes) else { skip("parse"); continue };
                let Some(p) = puzzles.get(&sf.puzzle) else { skip("puzzle not selected"); continue };
                let Ok((sol, _)) = crate::files::to_solution(p, &sf) else { skip("unsupported part"); continue };
                let r = evaluate(p, &sol, EvalOpts { max_cycles: cycles as u32 + 5, ..Default::default() });
                let exact = r.score.map_or(false, |s| s.cycles as u64 == cycles && s.cost as u64 == sc["cost"].as_u64().unwrap_or(0) && s.area as u64 == sc["area"].as_u64().unwrap_or(0));
                if !exact { let mut g = results.lock().unwrap(); g.1.records += 1; g.1.simulated += 1; *g.1.skipped.entry("not reproduced".into()).or_default() += 1; continue; }
                let sum = r.score.unwrap().sum;
                let demo = demo_from_solution(&p.id, p, &sol, max_len, sum as f32, SRC_LEADERBOARD);
                let mut g = results.lock().unwrap();
                g.1.records += 1; g.1.simulated += 1; g.1.exact += 1;
                match demo {
                    Ok(ep) => { g.1.demos += 1; if ep.exec.last() == Some(&b'!') { g.1.with_end += 1; } g.0.push(ep); }
                    Err(e) => { *g.1.skipped.entry(if e.contains("too long") { "longer than max_len".to_string() } else { "demo failed".to_string() }).or_default() += 1; }
                }
            });
        }
    });
    let (mut eps, stats) = results.into_inner().unwrap();
    // value = rank by Sum within each puzzle (the Sum was parked in `value`)
    let mut by: HashMap<String, Vec<f32>> = HashMap::new();
    for e in &eps { by.entry(e.task.key.clone()).or_default().push(e.value); }
    for v in by.values_mut() { v.sort_by(|a, b| a.partial_cmp(b).unwrap()); }
    for e in &mut eps {
        let v = &by[&e.task.key];
        let rank = v.partition_point(|&x| x < e.value) as f32;
        e.value = if v.len() <= 1 { 1.0 } else { 1.0 - 1.5 * rank / (v.len() - 1) as f32 };
    }
    eps.sort_by(|a, b| a.task.key.cmp(&b.task.key));
    (eps, stats)
}

// ---------------------------------------------------------------- self-play history on disk
// A restart used to lose all self-play: for thousands of steps batches were nearly all demonstrations, and the
// network lost about a third of what it solved. The episodes are saved with each checkpoint and loaded at start.

/// Files before version 3 are not read: self-play kept a designed layout's task in place of the task that designs
/// it, so their design episodes replay wrongly, and nothing in the file tells them apart.
/// Version 3 files are read without their macro episodes: those searched every turn when offering it, and their
/// records do not replay under version 4, which searches only the turn taken.
const MAGIC: &[u8; 8] = b"OMSP0004";
const MAGIC_V3: &[u8; 8] = b"OMSP0003";

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedTask { key: String, puzzle: Puzzle, layout: Solution, limit: u32, design: u32, #[serde(default)] macro_seed: u32, #[serde(default, skip_serializing_if = "Vec::is_empty")] timing: Vec<(u32, u32)> }

impl Replay {
    /// The self-play episodes, oldest first: cheap to take under a lock, written out without it.
    pub fn selfplay(&self) -> Vec<Arc<Episode>> { self.eps.iter().filter(|e| e.source == SRC_SELFPLAY).cloned().collect() }
    /// Drop every episode of one source (another run's self-play, before loading this one's).
    pub fn drop_source(&mut self, src: u8) {
        self.eps.retain(|e| e.source != src);
        self.decisions = self.eps.iter().map(|e| e.exec.len()).sum();
        self.by_src = [0; N_KINDS];
        self.prefix.clear();
        self.oldest = [None; 4];
        self.sources = Default::default();
        self.solved = Default::default();
        for (i, e) in self.eps.iter().enumerate() {
            self.oldest[e.source.min(3) as usize].get_or_insert(i);
            self.by_src[kind(e)] += e.exec.len();
            self.sources[kind(e)].append(e);
            if solved_game(e) { self.solved.append(e); }
        }
    }
}

/// Write episodes to `path` (through a temporary file, so a crash never leaves half a file). Returns decisions written.
pub fn save_episodes(eps: &[Arc<Episode>], path: &std::path::Path) -> std::io::Result<usize> {
    use std::io::Write;
    let mut tasks: Vec<&Arc<Task>> = vec![];
    let mut index: HashMap<*const Task, u32> = HashMap::new();
    for e in eps { index.entry(Arc::as_ptr(&e.task)).or_insert_with(|| { tasks.push(&e.task); tasks.len() as u32 - 1 }); }
    let tmp = path.with_extension("tmp");
    let mut w = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
    let u32le = |w: &mut std::io::BufWriter<std::fs::File>, x: u32| w.write_all(&x.to_le_bytes());
    w.write_all(MAGIC)?;
    u32le(&mut w, tasks.len() as u32)?;
    for t in &tasks {
        let j = serde_json::to_vec(&SavedTask { key: t.key.clone(), puzzle: t.puzzle.clone(), layout: t.layout.clone(), limit: t.limit, design: t.design, macro_seed: t.macro_seed, timing: t.timing.clone() }).map_err(std::io::Error::other)?;
        u32le(&mut w, j.len() as u32)?; w.write_all(&j)?;
    }
    u32le(&mut w, eps.len() as u32)?;
    let mut n = 0;
    for e in eps {
        u32le(&mut w, index[&Arc::as_ptr(&e.task)])?;
        u32le(&mut w, e.max_len)?;
        w.write_all(&e.value.to_le_bytes())?;
        w.write_all(&[e.source])?;
        let o = e.outcome.as_ref().map(|o| serde_json::to_vec(o).unwrap_or_default()).unwrap_or_default();
        u32le(&mut w, o.len() as u32)?; w.write_all(&o)?;
        u32le(&mut w, e.exec.len() as u32)?; w.write_all(&e.exec)?;
        u32le(&mut w, e.policy.ent.len() as u32)?;
        for &s in &e.policy.start { u32le(&mut w, s)?; }
        for &(a, p) in &e.policy.ent { w.write_all(&[a])?; w.write_all(&p.to_le_bytes())?; }
        // a macro episode's record: rows of its program, cycles of each step, whether each turn taken was reached
        match &e.mrec {
            None => u32le(&mut w, u32::MAX)?,
            Some(r) => {
                u32le(&mut w, r.grid.len() as u32)?;
                for row in &r.grid { u32le(&mut w, row.len() as u32)?; w.write_all(row)?; }
                u32le(&mut w, r.lens.len() as u32)?;
                for &l in &r.lens { u32le(&mut w, l)?; }
                u32le(&mut w, r.hits.len() as u32)?; w.write_all(&r.hits)?;
            }
        }
        n += e.exec.len();
    }
    w.flush()?;
    drop(w);
    std::fs::rename(&tmp, path)?;
    Ok(n)
}

/// Read episodes written by `save_episodes`, oldest first.
pub fn load_episodes(path: &std::path::Path) -> Result<Vec<Episode>, String> {
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut at = 0usize;
    let mut take = |n: usize| -> Result<&[u8], String> { let s = b.get(at..at + n).ok_or("file ends early")?; at += n; Ok(s) };
    let magic: [u8; 8] = take(8)?.try_into().unwrap();
    let v3 = &magic == MAGIC_V3;
    if &magic != MAGIC && !v3 { return Err("not a self-play file of this version".into()); }
    let rd = |s: &[u8]| u32::from_le_bytes(s.try_into().unwrap());
    let nt = rd(take(4)?) as usize;
    // a task that cannot be built again (an older file kept a half-designed layout) drops its episodes, not the file
    let mut tasks: Vec<Option<Arc<Task>>> = Vec::with_capacity(nt);
    for _ in 0..nt {
        let n = rd(take(4)?) as usize;
        let t: SavedTask = serde_json::from_slice(take(n)?).map_err(|e| e.to_string())?;
        let task = if t.macro_seed != 0 { Task::macro_task(&t.key, t.puzzle, t.macro_seed, t.limit) } else if t.design != 0 { Task::designed(&t.key, t.puzzle, t.design) } else { Task::new(&t.key, t.puzzle, t.layout) };
        tasks.push(task.ok().map(|mut task| { if let Some(x) = Arc::get_mut(&mut task) { x.limit = t.limit; x.timing = t.timing; } task }));
    }
    let ne = rd(take(4)?) as usize;
    let mut eps = Vec::with_capacity(ne);
    for _ in 0..ne {
        let task = tasks.get(rd(take(4)?) as usize).ok_or("bad task index")?.clone();
        let max_len = rd(take(4)?);
        let value = f32::from_le_bytes(take(4)?.try_into().unwrap());
        let source = take(1)?[0];
        let n = rd(take(4)?) as usize;
        let o = take(n)?;
        let outcome = if n == 0 { None } else { serde_json::from_slice(o).ok() };
        let n = rd(take(4)?) as usize;
        let exec = take(n)?.to_vec();
        let n = rd(take(4)?) as usize;
        let policy = Targets {
            start: take((exec.len() + 1) * 4)?.chunks_exact(4).map(rd).collect(),
            ent: take(n * 5)?.chunks_exact(5).map(|c| (c[0], f32::from_le_bytes(c[1..5].try_into().unwrap()))).collect(),
        };
        let mut mrec = None;
        {
            let rows = rd(take(4)?);
            if rows != u32::MAX {
                let mut r = super::macros::MacroRec::default();
                for _ in 0..rows { let n = rd(take(4)?) as usize; r.grid.push(take(n)?.to_vec()); }
                let n = rd(take(4)?) as usize;
                r.lens = take(n * 4)?.chunks_exact(4).map(rd).collect();
                let n = rd(take(4)?) as usize;
                r.hits = take(n)?.to_vec();
                mrec = Some(Arc::new(r));
            }
        }
        if v3 && mrec.is_some() { continue; }
        if let Some(task) = task { eps.push(Episode { task, exec, policy, value, max_len, source, outcome, marks: Default::default(), mrec }); }
    }
    Ok(eps)
}
