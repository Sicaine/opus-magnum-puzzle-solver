//! Macro episodes (docs/P3.md). On one of Pipeline's layouts every move is a construction step picked in three
//! decisions: an atom of a loose molecule (or a wheel to turn), a cell for that atom, and a turn of its molecule.
//! The step runs Pipeline's arm search; its cycles are written to the program while the other arms wait. Every turn
//! whose cells are free is offered, and only the turn taken is searched: searching all six when they are offered
//! made one tree-search expansion cost up to a second and a half. A turn the search cannot reach is taken off the
//! offers and costs a decision. An episode keeps its program and what each search found, so replaying it for
//! training needs no search.

use super::env::*;
use crate::sim::*;
use crate::solvers::pipeline::{Hex, Plant, Pose};
use std::sync::Arc;

/// Pointer actions: action `N_INS + i` takes pick `i`.
pub const MAX_PICKS: usize = N_ACT - N_INS;
/// Decisions an episode may take before it is scored as it stands.
pub const MAX_DECISIONS: u32 = 300;
/// Back to picking an atom: the only move when no turn of the molecule can reach the cell.
pub const BACK: usize = 0;

#[derive(Clone, Debug)]
pub enum Pick { Atom(u32), Wheel(u8), Cell(Hex), Turn(u8, Pose) }

/// What an episode's decisions did beyond their actions: its program, the cycles of each step, and for each turn
/// taken whether the search reached it.
#[derive(Clone, Debug, Default)]
pub struct MacroRec { pub grid: Vec<Vec<u8>>, pub lens: Vec<u32>, pub hits: Vec<u8> }

#[derive(Clone, Debug)]
pub struct Macro {
    /// 0 atom, 1 cell, 2 turn
    pub level: u8,
    pub atom: u32,
    pub cell: Hex,
    pub picks: Vec<Pick>,
    pub decisions: u32,
    pub lens: Vec<u32>,
    pub hits: Vec<u8>,
    /// replaying a recorded episode: its record, and how far into its steps and turns
    rec: Option<(Arc<MacroRec>, usize, usize)>,
    start: Arc<State>,
}

impl Macro {
    pub fn new(st: &State) -> Macro {
        Macro { level: 0, atom: 0, cell: (0, 0), picks: vec![], decisions: 0, lens: vec![], hits: vec![], rec: None, start: Arc::new(st.clone()) }
    }
    pub fn record(&self, grid: &[Vec<u8>]) -> MacroRec { MacroRec { grid: grid.to_vec(), lens: self.lens.clone(), hits: self.hits.clone() } }
}

impl Env {
    fn plant(&self) -> Plant {
        let mut p = (**self.task.plant.as_ref().expect("macro task")).clone();
        p.st = self.st.clone();
        p.tape.clear();
        p
    }
    /// Replay this episode's moves from a record instead of searching.
    pub fn attach(&mut self, rec: Arc<MacroRec>) { if let Some(m) = self.macros.as_mut() { m.rec = Some((rec, 0, 0)); } }

    /// The picks of the current level.
    pub(crate) fn macro_offer(&mut self) {
        let plant = self.plant();
        let Some(mut m) = self.macros.take() else { return };
        m.picks.clear();
        match m.level {
            0 => {
                let wheels: Vec<u8> = (0..self.task.rt.arms.len()).filter(|&i| self.task.rt.arms[i].kind.wheel()).map(|i| i as u8).collect();
                let atoms: Vec<u32> = plant.loose_molecules().into_iter().flatten().collect();
                m.picks.extend(atoms.into_iter().take(MAX_PICKS - wheels.len()).map(Pick::Atom));
                for w in wheels {
                    let mut ov = vec![b'O'; self.task.rt.arms.len()];
                    ov[w as usize] = b'a';
                    let mut s = self.st.search_clone();
                    s.step(&self.task.rt, Some(&ov));
                    if s.err.is_none() { m.picks.push(Pick::Wheel(w)); }
                }
            }
            1 => {
                let mol = plant.molecule(m.atom);
                let Some(px) = plant.pos(m.atom) else { m.level = 0; self.macros = Some(m); return self.macro_offer() };
                let mut cells = plant.target_cells();
                cells.sort_by_key(|h| crate::geom::hex_dist(h.0 - px.0, h.1 - px.1));
                let turns = if mol.len() == 1 { 1 } else { 6 };
                for cell in cells {
                    if m.picks.len() >= MAX_PICKS { break; }
                    let free = (0..turns).any(|turn| free_pose(&plant, &mol, m.atom, cell, turn).is_some());
                    if free { m.picks.push(Pick::Cell(cell)); }
                }
            }
            _ => {
                let mol = plant.molecule(m.atom);
                let turns = if mol.len() == 1 { 1 } else { 6 };
                for turn in 0..turns {
                    if let Some(pose) = free_pose(&plant, &mol, m.atom, m.cell, turn) { m.picks.push(Pick::Turn(turn as u8, pose)); }
                }
            }
        }
        self.macros = Some(m);
    }

    pub(crate) fn macro_mask(&self) -> [bool; N_ACT] {
        let mut mk = [false; N_ACT];
        let Some(m) = &self.macros else { return mk };
        if self.done { return mk; }
        for i in 0..m.picks.len() { mk[N_INS + i] = true; }
        if m.level == 0 && m.decisions > 0 { mk[END] = true; }
        if m.level > 0 && m.picks.is_empty() { mk[BACK] = true; }
        if m.level == 0 && m.picks.is_empty() && m.decisions == 0 { mk[END] = true; }
        mk
    }

    /// Take action `a` of a macro episode.
    pub(crate) fn macro_step(&mut self, a: usize) {
        let Some(mut m) = self.macros.take() else { return };
        m.decisions += 1;
        let pick = a.checked_sub(N_INS).and_then(|i| m.picks.get(i).cloned());
        let mut cycles: Option<Vec<(u8, u8)>> = None;
        match (a, pick) {
            (END, _) => {
                let mut plant = self.plant();
                // the loop closes when the round left the board as it found it
                let close = match m.rec.as_ref() { Some(_) => None, None => plant.close(&m.start).then(|| plant.tape.clone()) };
                self.macros = Some(m);
                match close { Some(t) => self.write_cycles(&t), None => self.replay_rest() }
                if !self.done { self.finish_now(); }
                return;
            }
            (_, Some(Pick::Atom(x))) => { m.level = 1; m.atom = x; }
            (_, Some(Pick::Wheel(w))) => { cycles = Some(vec![(w, b'a')]); m.level = 0; }
            (_, Some(Pick::Cell(c))) => { m.level = 2; m.cell = c; }
            (_, Some(Pick::Turn(_, pose))) => {
                let recorded = m.rec.as_mut().map(|(r, _, k)| { *k += 1; r.hits.get(*k - 1).copied().unwrap_or(0) });
                let found = match recorded {
                    Some(hit) => (hit != 0).then(Vec::new),
                    None => {
                        let mut p = self.plant();
                        let found = p.try_carry(&pose).then(|| std::mem::take(&mut p.tape));
                        m.hits.push(found.is_some() as u8);
                        found
                    }
                };
                match found {
                    Some(c) => { cycles = Some(c); m.level = 0; }
                    // not reachable: the other turns stay on offer (BACK when none is left)
                    None => {
                        m.picks.remove(a - N_INS);
                        if m.decisions >= MAX_DECISIONS { self.macros = Some(m); self.finish_now(); return; }
                        self.macros = Some(m);
                        return;
                    }
                }
            }
            _ => { m.level = 0; }
        }
        let n = cycles.as_ref().map(|c| c.len() as u32);
        self.macros = Some(m);
        if let Some(c) = cycles {
            let recorded = self.macros.as_mut().and_then(|m| m.rec.as_mut()).map(|(r, i, _)| { *i += 1; r.lens.get(*i - 1).copied().unwrap_or(0) });
            match recorded {
                Some(len) => self.replay_cycles(len),
                None => { self.write_cycles(&c); if let (Some(m), Some(n)) = (self.macros.as_mut(), n) { m.lens.push(n); } }
            }
        }
        if self.done { return; }
        let made = self.st.out_count.iter().all(|&c| c >= self.task.rt.target);
        if made || self.macros.as_ref().map_or(true, |m| m.decisions >= MAX_DECISIONS) { self.finish_now(); return; }
        self.macro_offer();
    }

    /// One cycle per (arm, instruction): that arm moves, the others wait.
    fn write_cycles(&mut self, tape: &[(u8, u8)]) {
        let n = self.n_arms();
        for &(arm, c) in tape {
            for i in 0..n { self.exec_raw(if i == arm as usize { c } else { b'O' }); }
            if self.done { return; }
        }
    }
    /// The next `len` cycles of the recorded program.
    fn replay_cycles(&mut self, len: u32) {
        let Some(rec) = self.macros.as_ref().and_then(|m| m.rec.as_ref()).map(|r| r.0.clone()) else { return };
        let n = self.n_arms();
        for _ in 0..len {
            let t = self.t as usize;
            for i in 0..n { self.exec_raw(rec.grid.get(i).and_then(|r| r.get(t)).copied().unwrap_or(b'O')); }
            if self.done { return; }
        }
    }
    /// END while replaying: the rest of the recorded program is the closing of the loop.
    fn replay_rest(&mut self) {
        let Some(rec) = self.macros.as_ref().and_then(|m| m.rec.as_ref()).map(|r| r.0.clone()) else { return };
        let len = rec.grid.first().map_or(0, |r| r.len()).saturating_sub(self.t as usize);
        self.replay_cycles(len as u32);
    }
}

/// The pose that puts atom `x` on `cell` with its molecule turned by `turn`, when its cells are free.
fn free_pose(plant: &Plant, mol: &[u32], x: u32, cell: Hex, turn: usize) -> Option<Pose> {
    let pose = plant.carry_pose(mol, crate::solvers::pipeline::Carry { x, cell, turn: turn as u8 })?;
    if pose.iter().all(|&(id, h)| plant.pos(id) == Some(h)) { return None; }
    if pose.iter().any(|&(_, h)| plant.st.at(h.0, h.1).map_or(false, |o| !mol.contains(&plant.st.atoms[o as usize].id))) { return None; }
    Some(pose)
}

/// Pipeline's build on a macro task as decisions: each move picks its atom, its cell and its turn, and END closes.
/// The episode is run by this environment, so it holds only what the network itself could have done.
pub fn macro_demo(task: &Arc<Task>, seed: u32, value: f32, source: u8) -> Result<super::data::Episode, String> {
    use crate::solvers::pipeline::Move;
    let plant = task.plant.as_ref().ok_or("not a macro task")?;
    let (moves, _) = crate::solvers::pipeline::pipeline_moves(&task.puzzle, plant, seed).ok_or("Pipeline did not build it")?;
    let mut env = Env::new(task.clone(), task.limit);
    let (mut exec, mut policy) = (vec![], super::data::Targets::default());
    let mut take = |env: &mut Env, a: usize| { exec.push(a as u8); policy.push_one(a); env.step(a); };
    let find = |env: &Env, f: &dyn Fn(&Pick) -> bool| env.macros.as_ref().and_then(|m| m.picks.iter().position(f)).map(|i| N_INS + i);
    for mv in moves {
        if env.done { break; }
        match mv {
            Move::Turn(w) => { let a = find(&env, &|p| matches!(p, Pick::Wheel(x) if *x == w)).ok_or("wheel not offered")?; take(&mut env, a); }
            Move::Place(pose) => {
                // the atom the move is about: the one it brings to a glyph, buffer or output
                let targets = env.plant().target_cells();
                let (x, cell) = pose.iter().copied().find(|e| targets.contains(&e.1)).unwrap_or(pose[0]);
                let a = find(&env, &|p| matches!(p, Pick::Atom(y) if *y == x)).ok_or("atom not offered")?;
                take(&mut env, a);
                let Some(a) = find(&env, &|p| matches!(p, Pick::Cell(c) if *c == cell)) else {
                    let pl = env.plant();
                    let targets = pl.target_cells();
                    let mol = pl.molecule(x);
                    let free = (0..6).filter(|&t| free_pose(&pl, &mol, x, cell, t).is_some()).count();
                    let n = env.macros.as_ref().map_or(0, |m| m.picks.len());
                    return Err(format!("cell not offered: target {} of {} cells, {n} offered, {free} free turns, molecule of {}", targets.iter().position(|&h| h == cell).map_or(-1, |i| i as i64), targets.len(), mol.len()));
                };
                take(&mut env, a);
                let a = find(&env, &|p| matches!(p, Pick::Turn(_, q) if pose.iter().all(|e| q.contains(e)))).ok_or("turn not offered")?;
                take(&mut env, a);
                if env.macros.as_ref().map_or(false, |m| m.level == 2) { return Err("turn not reached by the search".into()); }
            }
        }
    }
    if !env.done { take(&mut env, END); }
    let o = env.outcome.clone().unwrap_or_default();
    if !o.ok { return Err(format!("built but failed: {}", o.err.unwrap_or_default())); }
    let mrec = env.macros.as_ref().map(|m| Arc::new(m.record(&env.grid)));
    Ok(super::data::Episode { task: task.clone(), exec, policy, value, max_len: task.limit, source, outcome: Some(o), marks: Default::default(), mrec })
}
