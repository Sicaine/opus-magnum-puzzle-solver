//! The program-writing environment.
//!
//! An episode writes the program for a fixed layout, one cycle at a time. Within a cycle every arm in
//! turn picks one of 11 instructions; the first decision of a cycle may instead be END, which closes
//! the loop. The simulator runs the cycle once every arm has chosen. Instructions that would fail
//! (collision, torn molecule, …) or do nothing are masked.
//!
//! END turns the written grid into tapes exactly the way the game repeats a program: the period is
//! the number of cycles written and each arm starts at its first instruction. The whole solution is
//! then evaluated with the normal simulator, so a finished episode has a real score.

use crate::chem::*;
use crate::geom::mod6;
use crate::sim::*;
use std::sync::Arc;

/// Action alphabet: `O` (no-op), rotate ↺/↻, pivot ↺/↻, extend/retract, track +/−, grab, drop, END.
pub const ACTIONS: [u8; 12] = *b"Oadqewsgtfr!";
/// Instructions and END: the actions of an ordinary episode.
pub const N_INS: usize = 12;
/// Every action: the instructions, then one per token a pointer can pick (docs/P3.md).
pub const N_ACT: usize = 64;
pub const END: usize = 11;
pub fn action_index(c: u8) -> usize {
    match c { b'a' => 1, b'd' => 2, b'q' => 3, b'e' => 4, b'w' => 5, b's' => 6, b'g' => 7, b't' => 8, b'f' => 9, b'r' => 10, b'!' => END, _ => 0 }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Outcome {
    pub ok: bool,
    pub sum: u32, pub cost: u32, pub cycles: u32, pub area: u32, pub instr: u32,
    /// 0..1 progress for failed programs (outputs made, best partial match)
    pub progress: f32,
    pub err: Option<String>,
    pub period: u32,
    /// last cycle count at which every arm was back at its start pose holding nothing (0 = never)
    pub last_closed: u32,
    /// the decision at which resignation would have stopped this attempt (0 = never)
    pub resign_at: u32,
}

/// Compiled layout shared by every env of one task.
#[derive(Debug)]
pub struct Task {
    pub key: String,
    pub puzzle: Puzzle,
    pub layout: Solution,
    pub rt: Runtime,
    /// cycles an episode may run on this layout, when a machine for it is known: 0 uses the run's limit
    pub limit: u32,
    /// nonzero: the episode designs its own layout first, from this seed
    pub design: u32,
    /// a macro task: Pipeline's plant on this layout, which runs the construction moves (docs/P3.md)
    pub(crate) plant: Option<Arc<crate::solvers::pipeline::Plant>>,
    /// the seed of a macro task's layout, so that it can be built again
    pub macro_seed: u32,
    /// Compiled (start, length) of each demonstration tape. Labels only,
    /// never read by observations or the program actor.
    pub(crate) timing: Vec<(u32, u32)>,
}
impl Task {
    pub fn has_timing(&self) -> bool { !self.timing.is_empty() }
    pub fn new(key: &str, puzzle: Puzzle, mut layout: Solution) -> Result<Arc<Task>, String> {
        for a in &mut layout.arms { a.tape.clear(); a.start = 0; }
        if layout.arms.is_empty() { return Err("layout has no arms".into()); }
        let rt = compile(&puzzle, &layout, CompileOpts { allow_empty: true, partial: false })?;
        Ok(Arc::new(Task { key: key.to_string(), puzzle, layout, rt, limit: 0, design: 0, plant: None, macro_seed: 0, timing: vec![] }))
    }
    /// A task whose episodes place the parts themselves.
    pub fn designed(key: &str, puzzle: Puzzle, seed: u32) -> Result<Arc<Task>, String> {
        let rt = compile(&puzzle, &Solution::default(), CompileOpts { allow_empty: true, partial: true })?;
        Ok(Arc::new(Task { key: key.to_string(), puzzle, layout: Solution::default(), rt, limit: 0, design: seed.max(1), plant: None, macro_seed: 0, timing: vec![] }))
    }
    /// A macro task: one of Pipeline's layouts for the puzzle, from `seed`; episodes pick construction moves.
    pub fn macro_task(key: &str, puzzle: Puzzle, seed: u32, limit: u32) -> Result<Arc<Task>, String> {
        let (sol, plant) = crate::solvers::pipeline::macro_plant(&puzzle, seed).ok_or("no layout for a macro task")?;
        let mut t = Task::new(key, puzzle, sol)?;
        let x = Arc::get_mut(&mut t).unwrap();
        x.plant = Some(Arc::new(plant));
        x.macro_seed = seed;
        x.limit = limit;
        Ok(t)
    }
    fn partial(key: &str, puzzle: &Puzzle, layout: Solution) -> Result<Arc<Task>, String> {
        let rt = compile(puzzle, &layout, CompileOpts { allow_empty: true, partial: true })?;
        Ok(Arc::new(Task { key: key.to_string(), puzzle: puzzle.clone(), layout, rt, limit: 0, design: 0, plant: None, macro_seed: 0, timing: vec![] }))
    }
}

#[derive(Clone, Debug)]
pub struct Env {
    pub task: Arc<Task>,
    pub st: State,
    /// instructions written so far, per arm (one byte per cycle)
    pub grid: Vec<Vec<u8>>,
    /// this cycle's choices of the arms decided so far
    pub pending: Vec<u8>,
    /// arm being decided
    pub k: usize,
    /// cycles written
    pub t: u32,
    pub max_len: u32,
    pub done: bool,
    pub outcome: Option<Outcome>,
    pub arm0: Vec<ArmState>,
    /// see `Outcome::last_closed`
    pub last_closed: u32,
    /// parts still to place, in an episode that designs its layout
    pub design: Option<Box<super::design::Design>>,
    /// the construction moves of a macro episode
    pub macros: Option<Box<super::macros::Macro>>,
}

impl Env {
    pub fn new(task: Arc<Task>, max_len: u32) -> Env {
        let max_len = max_len.max(task.limit);
        let design = (task.design != 0).then(|| super::design::Design::new(&task.puzzle, task.design)).flatten().map(|mut d| { d.offer(&task.puzzle); Box::new(d) });
        // Pipeline's search reads reaction counts
        let st = State::new(&task.rt, false, task.plant.is_some());
        let arm0 = st.arms.clone();
        let n = task.rt.arms.len();
        let macros = task.plant.is_some().then(|| Box::new(super::macros::Macro::new(&st)));
        let mut env = Env { st, grid: vec![vec![]; n], pending: vec![], k: 0, t: 0, max_len: max_len.max(1), done: false, outcome: None, arm0, last_closed: 0, design, macros, task };
        if env.macros.is_some() { env.macro_offer(); }
        env
    }
    pub fn n_arms(&self) -> usize { self.task.rt.arms.len() }

    /// Arms not yet back at their start pose with empty grippers: 0 means the loop can close here.
    pub fn open_arms(&self) -> usize {
        self.st.arms.iter().zip(&self.arm0).enumerate().filter(|(i, (s, s0))| (s.grabbing && !self.task.rt.arms[*i].kind.wheel()) || mod6(s.rot - s0.rot) != 0 || s.len != s0.len || s.track_idx != s0.track_idx).count()
    }

    /// Legal without simulating: excludes instructions that would do nothing.
    pub fn useful(&self, a: usize) -> bool {
        if self.done { return false; }
        if let Some(d) = &self.design { return a < d.offers.len(); }
        if self.macros.is_some() { return self.macro_mask()[a]; }
        if a == END { return self.k == 0 && self.t >= 1 && self.grid.iter().any(|r| r.iter().any(|&c| c != b'O')); }
        let (arm, s) = (&self.task.rt.arms[self.k], &self.st.arms[self.k]);
        let wheel = arm.kind.wheel();
        let holds = !wheel && s.grabbing && s.held.iter().any(|&h| h != NO_ATOM);
        match ACTIONS[a] {
            b'O' | b'a' | b'd' => true,
            b'q' | b'e' => holds,
            b'w' => arm.piston && s.len < 3,
            b's' => arm.piston && s.len > 1,
            b'g' | b't' => match &arm.track {
                None => false,
                Some(tr) => tr.looped || { let j = s.track_idx + if ACTIONS[a] == b'g' { 1 } else { -1 }; j >= 0 && (j as usize) < tr.hexes.len() }
            },
            b'f' => !s.grabbing && (0..arm.grips.len()).any(|g| { let (u, v) = State::grip_pos(arm, s, g); self.st.at(u, v).is_some() }),
            b'r' => !wheel && s.grabbing,
            _ => false,
        }
    }

    /// The decision level of a macro episode (0 atom, 1 cell, 2 turn), 0 otherwise.
    pub fn macro_level(&self) -> usize { self.macros.as_ref().map_or(0, |m| m.level as usize) }

    /// Try idle suffixes and simultaneous releases. A carrier can pivot in the
    /// same cycle that its feeder lets go. Recheck idle after a partial move
    /// so the feeder cannot ignore a required release.
    pub fn legal_mask(&self) -> [bool; N_ACT] {
        if let Some(d) = &self.design { let mut m = [false; N_ACT]; for x in &mut m[..d.offers.len().min(END)] { *x = true; } return m; }
        if self.macros.is_some() { return self.macro_mask(); }
        let mut m = [false; N_ACT];
        if self.done { return m; }
        let n = self.n_arms();
        let mut ov = Vec::with_capacity(n);
        for a in 0..N_INS {
            if !self.useful(a) { continue; }
            if a == END || (a == 0 && self.k == 0) { m[a] = true; continue; }
            ov.clear(); ov.extend_from_slice(&self.pending); ov.push(ACTIONS[a]); ov.resize(n, b'O');
            let mut s2 = self.st.search_clone();
            s2.step(&self.task.rt, Some(&ov));
            m[a] = s2.err.is_none();
            if !m[a] {
                let mut changed = false;
                for (i, c) in ov.iter_mut().enumerate().skip(self.k + 1) {
                    if self.st.arms[i].grabbing && !self.task.rt.arms[i].kind.wheel() {
                        *c = b'r';
                        changed = true;
                    }
                }
                if changed {
                    let mut released = self.st.search_clone();
                    released.step(&self.task.rt, Some(&ov));
                    m[a] = released.err.is_none();
                }
            }
        }
        // A doomed cycle (e.g. passive collision) must still terminate.
        if !m.iter().any(|&x| x) { m[0] = true; }
        m
    }

    /// Apply an action (assumed legal). Returns true when the episode ended.
    pub fn step(&mut self, a: usize) -> bool {
        if self.done { return true; }
        if self.design.is_some() { self.design_step(a); return self.done; }
        if self.macros.is_some() { self.macro_step(a); return self.done; }
        if a == END { self.finish(); return true; }
        self.exec(ACTIONS[a]);
        self.done
    }

    /// A design move: take the offer and show the board with the part on it. The last part starts the program.
    fn design_step(&mut self, a: usize) {
        let Some(mut d) = self.design.take() else { return };
        d.take(a);
        let (key, p) = (self.task.key.clone(), self.task.puzzle.clone());
        let task = if d.todo.is_empty() { Task::new(&key, p.clone(), d.sol.clone()) } else { Task::partial(&key, &p, d.sol.clone()) };
        let Ok(task) = task else { self.fail_design(); return };
        let env = Env::new(task, self.max_len);
        let last = d.todo.is_empty();
        *self = env;
        if !last {
            d.offer(&self.task.puzzle);
            if d.offers.is_empty() { self.fail_design(); return; }
            self.design = Some(d);
        }
    }
    /// Give up on this attempt: the search is sure it is lost.
    pub fn resign(&mut self) {
        self.finish();
        if let Some(o) = self.outcome.as_mut() { if !o.ok { o.err = Some("resigned".into()); } }
    }
    fn fail_design(&mut self) {
        self.done = true;
        self.outcome = Some(Outcome { ok: false, err: Some("no place for a part".into()), ..Default::default() });
    }

    /// Execute a raw instruction for the current arm (used to replay demonstrations: no checks).
    /// In a macro episode `c` is the action itself.
    pub fn exec(&mut self, c: u8) {
        if self.design.is_some() { self.design_step(action_index(c)); return; }
        if self.macros.is_some() { self.macro_step(c as usize); return; }
        self.exec_raw(c);
    }
    pub(crate) fn exec_raw(&mut self, c: u8) {
        let c = if c == b' ' { b'O' } else { c };
        self.pending.push(c);
        self.k += 1;
        if self.k == self.n_arms() {
            self.st.step(&self.task.rt, Some(&self.pending));
            for (i, &c) in self.pending.iter().enumerate() { self.grid[i].push(c); }
            self.pending.clear();
            self.k = 0;
            self.t += 1;
            if self.st.err.is_none() && self.open_arms() == 0 && self.grid.iter().any(|r| r.iter().any(|&c| c != b'O')) { self.last_closed = self.t; }
            if self.st.err.is_some() {
                self.done = true;
                self.outcome = Some(Outcome { ok: false, err: self.st.err.clone(), period: self.t, last_closed: self.last_closed, ..Default::default() });
            } else if self.t >= self.max_len { self.finish(); }
        }
    }

    /// The written program as a solution (period = cycles written).
    pub fn solution(&self) -> Solution { self.solution_until(self.t as usize) }

    /// The program of the first `t` cycles as a solution.
    pub fn solution_until(&self, t: usize) -> Solution {
        let mut sol = self.task.layout.clone();
        for (i, row) in self.grid.iter().enumerate() {
            let row = &row[..t.min(row.len())];
            if row.iter().all(|&c| c == b'O') { sol.arms[i].tape.clear(); continue; }
            let mut r = row.to_vec();
            // trailing no-ops still belong to the loop: keep them as blanks so the period stays
            for c in r.iter_mut().rev() { if *c == b'O' { *c = b' '; } else { break; } }
            sol.arms[i].tape = String::from_utf8(r).unwrap();
        }
        sol
    }

    pub(crate) fn finish_now(&mut self) { self.finish(); }
    fn finish(&mut self) {
        self.done = true;
        let sol = self.solution();
        let target = self.task.rt.target.max(1);
        let max_cycles = (200 + self.t * (target + 4)).min(EvalOpts::stored().max_cycles);
        let r = evaluate(&self.task.puzzle, &sol, EvalOpts { max_cycles, progress: true, early_stop: 0, area: true });
        let progress = (0.6 * r.out_frac + 0.25 * r.best_out + 0.15 * r.best_asm) as f32;
        self.outcome = Some(match r.score {
            Some(s) => Outcome { ok: true, sum: s.sum, cost: s.cost, cycles: s.cycles, area: s.area, instr: s.instr, progress: 1.0, err: None, period: self.t, last_closed: self.last_closed, ..Default::default() },
            None => Outcome { ok: false, progress, err: r.err, period: self.t, last_closed: self.last_closed, ..Default::default() },
        });
    }
}

impl Outcome {
    /// Weighted objective (weights for cost, cycles, area; [1, 1, 1] = Sum).
    pub fn obj(&self, w: [f32; 3]) -> f32 { w[0] * self.cost as f32 + w[1] * self.cycles as f32 + w[2] * self.area as f32 }
}

/// Reward of a finished episode against the puzzle's threshold (ranked reward: +1 beats the
/// threshold, 0 ties it, −0.5 is valid but worse; failures −1 plus a little shaping).
pub fn reward(o: &Outcome, threshold: f32, w: [f32; 3]) -> f32 {
    if o.ok {
        let s = o.obj(w);
        if !threshold.is_finite() || s < threshold - 1e-3 { 1.0 } else if (s - threshold).abs() <= 1e-3 { 0.0 } else { -0.5 }
    } else { -1.0 + 0.3 * o.progress.clamp(0.0, 1.0) }
}
