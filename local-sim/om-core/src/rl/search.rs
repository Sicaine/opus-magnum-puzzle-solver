//! Gumbel AlphaZero search (Danihelka et al., ICLR 2022) and the batched self-play driver.
//!
//! The network is outside (Python, on the GPU). The driver keeps many independent searches; each
//! advances until it needs a network evaluation, then `pending()` hands every waiting leaf to the
//! caller as one batch and `feed()` returns the priors and values. Root: Gumbel-top-k sampling plus
//! sequential halving; interior nodes: the deterministic selection of the paper; policy target:
//! softmax(logits + σ(completed Q)).

use super::data::*;
use super::env::*;
use crate::geom::Rng;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct SearchCfg {
    pub sims: u32,
    pub max_k: usize,
    pub c_visit: f32,
    pub c_scale: f32,
    /// greedy evaluation: no Gumbel noise
    pub greedy: bool,
    /// Allow a confident instruction search to finish at half budget.
    pub adaptive: bool,
    /// objective weights (cost, cycles, area)
    pub obj: [f32; 3],
}
impl Default for SearchCfg { fn default() -> Self { SearchCfg { sims: 32, max_k: 8, c_visit: 50.0, c_scale: 1.0, greedy: false, adaptive: false, obj: [1.0; 3] } } }

const NONE: u32 = u32::MAX;

#[derive(Clone)]
struct Node {
    env: Env,
    expanded: bool,
    logits: [f32; N_ACT],
    mask: [bool; N_ACT],
    v: f32,
    terminal: Option<f32>,
    child: [u32; N_ACT],
    n: [u32; N_ACT],
    w: [f32; N_ACT],
}
impl Node {
    fn new(env: Env, thr: f32, w: [f32; 3]) -> Node {
        let terminal = if env.done { Some(env.outcome.as_ref().map_or(-1.0, |o| reward(o, thr, w))) } else { None };
        let mask = if env.done { [false; N_ACT] } else { env.legal_mask() };
        Node { env, expanded: false, logits: [0.0; N_ACT], mask, v: 0.0, terminal, child: [NONE; N_ACT], n: [0; N_ACT], w: [0.0; N_ACT] }
    }
    fn q(&self, a: usize) -> f32 { if self.n[a] > 0 { self.w[a] / self.n[a] as f32 } else { 0.0 } }
    fn prior(&self) -> [f32; N_ACT] { softmax_masked(&self.logits, &self.mask) }
    /// completed Q (paper eq. 10): visited actions keep their Q, the others get v_mix.
    fn completed_q(&self) -> [f32; N_ACT] {
        let pi = self.prior();
        let sum_n: u32 = self.n.iter().sum();
        let (mut pq, mut pp) = (0.0f32, 0.0f32);
        for a in 0..N_ACT { if self.n[a] > 0 { pq += pi[a] * self.q(a); pp += pi[a]; } }
        let v_mix = if pp > 0.0 { (self.v + sum_n as f32 * pq / pp) / (1.0 + sum_n as f32) } else { self.v };
        let mut out = [0.0; N_ACT];
        for a in 0..N_ACT { out[a] = if self.n[a] > 0 { self.q(a) } else { v_mix }; }
        out
    }
    fn sigma(&self, q: f32, cfg: &SearchCfg) -> f32 {
        let max_n = *self.n.iter().max().unwrap_or(&0) as f32;
        (cfg.c_visit + max_n) * cfg.c_scale * (q + 1.0) * 0.5
    }
    fn improved_policy(&self, cfg: &SearchCfg) -> [f32; N_ACT] {
        let cq = self.completed_q();
        let mut l = [0.0; N_ACT];
        for a in 0..N_ACT { l[a] = self.logits[a] + self.sigma(cq[a], cfg); }
        softmax_masked(&l, &self.mask)
    }
}

pub fn softmax_masked(l: &[f32; N_ACT], m: &[bool; N_ACT]) -> [f32; N_ACT] {
    let mx = (0..N_ACT).filter(|&a| m[a]).map(|a| l[a]).fold(f32::NEG_INFINITY, f32::max);
    let mut p = [0.0; N_ACT];
    if !mx.is_finite() { return p; }
    let mut s = 0.0;
    for a in 0..N_ACT { if m[a] { p[a] = (l[a] - mx).exp(); s += p[a]; } }
    for x in &mut p { *x /= s; }
    p
}

/// One search over the decision at `root`.
struct Tree {
    nodes: Vec<Node>,
    thr: f32,
    w: [f32; 3],
    g: [f32; N_ACT],
    remaining: Vec<usize>,
    queue: VecDeque<usize>,
    per_phase: u32,
    sims_done: u32,
    /// path of (node, action) to the leaf awaiting evaluation (empty path = root)
    waiting: Option<(Vec<(u32, usize)>, u32)>,
    finished: bool,
    shortened: bool,
}

pub struct Decision { pub action: usize, pub policy: [f32; N_ACT], pub root_value: f32 }

impl Tree {
    fn new(env: Env, thr: f32, w: [f32; 3]) -> Tree {
        let root = Node::new(env, thr, w);
        // a forced move (at most one legal action) needs no search and no network call
        let forced = root.mask.iter().filter(|&&m| m).count() <= 1;
        Tree { nodes: vec![root], thr, w, g: [0.0; N_ACT], remaining: vec![], queue: VecDeque::new(), per_phase: 0, sims_done: 0,
               waiting: if forced { None } else { Some((vec![], 0)) }, finished: forced, shortened: false }
    }
    fn leaf_env(&self) -> Option<&Env> { self.waiting.as_ref().map(|(_, n)| &self.nodes[*n as usize].env) }
    fn leaf_mask(&self) -> Option<[bool; N_ACT]> { self.waiting.as_ref().map(|(_, n)| self.nodes[*n as usize].mask) }

    fn schedule(&mut self, cfg: &SearchCfg) {
        let m = self.remaining.len().max(1);
        let phases = (m as f32).log2().ceil().max(1.0) as u32;
        self.per_phase = (cfg.sims / (phases * m as u32)).max(1);
        self.queue.clear();
        for _ in 0..self.per_phase { for &a in &self.remaining { self.queue.push_back(a); } }
    }
    fn root_score(&self, a: usize, cfg: &SearchCfg) -> f32 {
        let r = &self.nodes[0];
        self.g[a] + r.logits[a] + if r.n[a] > 0 { r.sigma(r.q(a), cfg) } else { 0.0 }
    }

    /// Network output for the waiting leaf.
    fn feed(&mut self, logits: &[f32], value: f32, cfg: &SearchCfg, rng: &mut Rng) {
        let Some((path, leaf)) = self.waiting.take() else { return };
        {
            let n = &mut self.nodes[leaf as usize];
            // a broken network (NaN/inf) must not break the search: treat it as uninformative
            for a in 0..N_ACT { n.logits[a] = if !n.mask[a] { f32::NEG_INFINITY } else if logits[a].is_finite() { logits[a].clamp(-1e4, 1e4) } else { 0.0 }; }
            n.v = if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 };
            n.expanded = true;
        }
        if leaf == 0 {
            let r = &self.nodes[0];
            let legal: Vec<usize> = (0..N_ACT).filter(|&a| r.mask[a]).collect();
            for &a in &legal { self.g[a] = if cfg.greedy { 0.0 } else { -(-(rng.next_f64().max(1e-12)).ln()).ln() as f32 }; }
            let mut order = legal.clone();
            order.sort_by(|&a, &b| (self.g[b] + r.logits[b]).total_cmp(&(self.g[a] + r.logits[a])));
            order.truncate(cfg.max_k.max(1));
            self.remaining = order;
            if self.remaining.len() <= 1 || cfg.sims == 0 { self.finished = true; return; }
            self.schedule(cfg);
        } else {
            self.backup(&path, if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 });
        }
    }
    fn backup(&mut self, path: &[(u32, usize)], v: f32) {
        for &(n, a) in path.iter().rev() { let node = &mut self.nodes[n as usize]; node.n[a] += 1; node.w[a] += v; }
        self.sims_done += 1;
    }

    // Require agreement between the raw network, the improved target and
    // the noisy winner. Never shorten an exam, layout decision or END.
    fn settled(&self, cfg: &SearchCfg) -> bool {
        let r = &self.nodes[0];
        if cfg.greedy || r.env.macros.is_some() || r.env.design.is_some() || r.v <= RESIGN_VALUE
            || self.remaining.iter().any(|&a| r.n[a] == 0) { return false; }
        let prior = softmax_masked(&r.logits, &r.mask);
        let Some(a) = prior.iter().position(|&x| x >= 0.98) else { return false };
        if a == END { return false; }
        let d = self.decision(cfg);
        d.action == a && d.policy[a] >= 0.95
    }

    /// Run simulations until a leaf needs the network or the search is over.
    fn advance(&mut self, cfg: &SearchCfg) {
        while !self.finished && self.waiting.is_none() {
            if self.sims_done >= cfg.sims { self.finished = true; break; }
            if cfg.adaptive && cfg.sims >= 16 && self.sims_done == cfg.sims.div_ceil(2) && self.settled(cfg) {
                self.shortened = true;
                self.finished = true;
                break;
            }
            if self.queue.is_empty() {
                // halve
                let mut rem = self.remaining.clone();
                rem.sort_by(|&a, &b| self.root_score(b, cfg).total_cmp(&self.root_score(a, cfg)));
                rem.truncate(rem.len().div_ceil(2).max(1));
                self.remaining = rem;
                if self.remaining.len() <= 1 { self.finished = true; break; }
                self.schedule(cfg);
            }
            let a0 = self.queue.pop_front().unwrap();
            let mut path: Vec<(u32, usize)> = vec![];
            let mut cur = 0u32;
            let mut a = a0;
            loop {
                path.push((cur, a));
                let ch = self.nodes[cur as usize].child[a];
                if ch == NONE {
                    let mut env = self.nodes[cur as usize].env.clone();
                    env.step(a);
                    let node = Node::new(env, self.thr, self.w);
                    let id = self.nodes.len() as u32;
                    let term = node.terminal;
                    self.nodes.push(node);
                    self.nodes[cur as usize].child[a] = id;
                    match term {
                        Some(r) => { self.backup(&path, r); }
                        None => { self.waiting = Some((path, id)); }
                    }
                    break;
                }
                let node = &self.nodes[ch as usize];
                if let Some(r) = node.terminal { self.backup(&path, r); break; }
                // interior selection: argmax π'(a) − N(a)/(1 + ΣN)
                let pi = node.improved_policy(cfg);
                let sum_n: u32 = node.n.iter().sum();
                let mut best = (f32::NEG_INFINITY, usize::MAX);
                for b in 0..N_ACT {
                    if !node.mask[b] { continue; }
                    let s = pi[b] - node.n[b] as f32 / (1.0 + sum_n as f32);
                    if s > best.0 { best = (s, b); }
                }
                if best.1 == usize::MAX { self.backup(&path, node.v); break; }
                cur = ch; a = best.1;
            }
        }
    }

    fn decision(&self, cfg: &SearchCfg) -> Decision {
        let r = &self.nodes[0];
        let action = if self.remaining.is_empty() { (0..N_ACT).find(|&a| r.mask[a]).unwrap_or(0) }
                     else { *self.remaining.iter().max_by(|&&a, &&b| self.root_score(a, cfg).total_cmp(&self.root_score(b, cfg))).unwrap() };
        let policy = if r.expanded { r.improved_policy(cfg) } else { let mut p = [0.0; N_ACT]; p[action] = 1.0; p };
        Decision { action, policy, root_value: r.v }
    }
}

// ---------------------------------------------------------------- self-play driver

pub struct Slot {
    shortened: usize,
    started: std::time::Instant,
    env: Env,
    // The catalog can refresh mid-game, and design moves can change env.task.
    // Replay always starts from the original layout.
    initial: Arc<Task>,
    tree: Option<Tree>,
    exec: Vec<u8>,
    policy: Targets,
    vals: Vec<f32>,
    rng: Rng,
    /// decisions in a row that the search thought lost, and whether this attempt may give up (a share never does,
    /// which shows whether giving up is right)
    low: u32,
    may_resign: bool,
    resign_at: u32,
}
/// Failures score about −0.9, a valid but worse machine −0.5.
const RESIGN_VALUE: f32 = -0.85;
const RESIGN_AFTER: u32 = 12;
const NEVER_RESIGN: f64 = 0.1;

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Finished {
    pub shortened: usize,
    pub elapsed_ms: f64,
    pub task: String, pub outcome: Outcome, pub reward: f32, pub decisions: usize, pub threshold: f32,
    pub solution: Option<crate::sim::Solution>,
    /// per decision (cycle-major, arms in order): the search's top-3 instructions and the root value
    pub top: Vec<Vec<(String, f32)>>, pub values: Vec<f32>, pub n_arms: usize,
    /// the attempt's starting state (tokens, positions), which is its layout; self-play only
    pub root: Option<(Vec<u8>, Vec<i16>)>,
}

/// A failed attempt up to the last cycle its loop was closed, as a demonstration of whatever it made.
fn relabelled_demo(env: &Env, t: u32, rng: &mut Rng) -> Option<Episode> {
    let seed = rng.int(1 << 30) as u32 + 1;
    let (p, sol, _) = relabel(&env.task.puzzle, env.solution_until(t as usize), seed, rng, 60)?;
    demo_from_solution(&p.id, &p, &sol, env.max_len, 0.0, SRC_HINDSIGHT).ok()
}

pub struct SelfPlay {
    pub tasks: Vec<Arc<Task>>,
    cumulative: Vec<f64>,
    pub cfg: SearchCfg,
    pub max_len: u32,
    pub slots: Vec<Slot>,
    /// recent valid Sums per puzzle key (ranked-reward threshold = `alpha` percentile)
    pub history: HashMap<String, VecDeque<f32>>,
    pub alpha: f32,
    pub best: HashMap<String, (u32, crate::sim::Solution)>,
    pub episodes: Vec<Episode>,
    pub finished: Vec<Finished>,
    order: Vec<usize>,
    rng: Rng,
    pub threads: usize,
    pub decisions: u64,
    pub leaf_evals: u64,
    /// stop starting new episodes (evaluation mode: one pass over the tasks)
    pub one_pass: bool,
    next_task: usize,
    /// failed attempts turned into demonstrations (`relabel`)
    pub relabelled: u64,
}

impl SelfPlay {
    pub fn new(tasks: Vec<Arc<Task>>, n_envs: usize, cfg: SearchCfg, max_len: u32, seed: u32, threads: usize) -> SelfPlay {
        let cumulative = (1..=tasks.len()).map(|i| i as f64).collect();
        let mut sp = SelfPlay { tasks, cumulative, cfg, max_len, slots: vec![], history: HashMap::new(), alpha: 0.75, best: HashMap::new(), episodes: vec![], finished: vec![],
                                order: vec![], rng: Rng::new(seed.max(1)), threads: threads.max(1), decisions: 0, leaf_evals: 0, one_pass: false, next_task: 0, relabelled: 0 };
        for i in 0..n_envs { if let Some(s) = sp.new_slot(seed.wrapping_add(i as u32 * 7919)) { sp.slots.push(s); } }
        sp
    }
    /// Evaluation: every task exactly once, greedy.
    pub fn one_pass(tasks: Vec<Arc<Task>>, n_envs: usize, mut cfg: SearchCfg, max_len: u32, threads: usize) -> SelfPlay {
        cfg.greedy = true;
        let mut sp = SelfPlay::new(vec![], 0, cfg, max_len, 1, threads);
        sp.tasks = tasks; sp.one_pass = true;
        for i in 0..n_envs.min(sp.tasks.len()) { if let Some(s) = sp.new_slot(i as u32 + 1) { sp.slots.push(s); } }
        sp
    }
    /// The Python actor configures its curriculum after creating the slots.
    /// Draw the first wave from that curriculum too, without resetting live games.
    pub fn set_sampling_weights(&mut self, weights: Vec<f64>) {
        assert_eq!(weights.len(), self.tasks.len());
        let mut sum = 0.;
        self.cumulative = weights.into_iter().map(|w| {
            if w.is_finite() && w > 0. { sum += w; }
            sum
        }).collect();
        if sum == 0. || !sum.is_finite() {
            for (i, x) in self.cumulative.iter_mut().enumerate() { *x = (i + 1) as f64; }
        }
        if !self.one_pass && self.decisions == 0 && self.slots.iter().all(|s| s.tree.is_none()) {
            for i in 0..self.slots.len() {
                let seed = self.rng.int(1 << 30) as u32 + 1;
                self.slots[i] = self.new_slot(seed).unwrap();
            }
        }
    }
    fn new_slot(&mut self, seed: u32) -> Option<Slot> {
        if self.tasks.is_empty() { return None; }
        let task = if self.one_pass {
            if self.next_task >= self.tasks.len() { return None; }
            self.next_task += 1; self.next_task - 1
        } else {
            let x = self.rng.next_f64() * self.cumulative.last()?;
            self.cumulative.partition_point(|&p| p <= x).min(self.tasks.len() - 1)
        };
        let may_resign = !self.one_pass && !self.rng.chance(NEVER_RESIGN);
        Some(Slot { shortened: 0, started: std::time::Instant::now(), env: Env::new(self.tasks[task].clone(), self.max_len), initial: self.tasks[task].clone(), tree: None, exec: vec![], policy: Targets::default(), vals: vec![], rng: Rng::new(seed.max(1)), low: 0, may_resign, resign_at: 0 })
    }
    pub fn threshold(&self, key: &str) -> f32 {
        match self.history.get(key) {
            Some(h) if h.len() >= 4 => {
                let mut v: Vec<f32> = h.iter().copied().collect(); v.sort_by(|a, b| a.total_cmp(b));
                v[((v.len() - 1) as f32 * (1.0 - self.alpha)).round() as usize]
            }
            Some(h) if !h.is_empty() => h.iter().copied().fold(f32::INFINITY, f32::min) + 0.5,
            _ => f32::INFINITY,
        }
    }

    /// Advance every slot until it waits for the network; returns how many leaves are pending.
    /// Their observations are written by `fill_pending`.
    pub fn advance(&mut self) -> usize {
        let cfg = self.cfg.clone();
        // only the tasks in play: there can be tens of thousands of tasks and this runs every batch
        let thr: Vec<_> = self.slots.iter().map(|s| self.threshold(&s.initial.key)).collect();
        // Near the end of an exam just a few searches remain. Keep small
        // instruction batches on the caller, but let expensive macro moves fan out.
        let threads = if self.slots.len() <= 16 && self.slots.iter().all(|s| s.env.macros.is_none()) {
            1
        } else { self.threads.min(self.slots.len().max(1)) };
        // advance searches in parallel, each thread taking the next slot: a slow slot (a macro move's arm search
        // can take a second) holds up only its own thread. Finished decisions are applied here too
        let one_pass = self.one_pass;
        let work = std::sync::Mutex::new(self.slots.iter_mut().enumerate());
        let worker = || {
            let mut done = vec![];
            loop {
                let Some((si, s)) = work.lock().unwrap().next() else { break };
                loop {
                    if s.env.done { break; }
                    if s.tree.is_none() { s.tree = Some(Tree::new(s.env.clone(), thr[si], cfg.obj)); }
                    let tr = s.tree.as_mut().unwrap();
                    tr.advance(&cfg);
                    if !tr.finished { break; }
                    let d = tr.decision(&cfg);
                    if tr.shortened { s.shortened += 1; }
                    s.tree = None;
                    // a macro episode keeps the action itself
                    s.exec.push(if s.env.macros.is_some() { d.action as u8 } else if d.action == END { b'!' } else { ACTIONS[d.action] });
                    s.policy.push(&d.policy);
                    s.vals.push(d.root_value);
                    s.env.step(d.action);
                    s.low = if d.root_value < RESIGN_VALUE { s.low + 1 } else { 0 };
                    if s.low >= RESIGN_AFTER && s.resign_at == 0 { s.resign_at = s.exec.len() as u32; }
                    if s.may_resign && s.low >= RESIGN_AFTER && !s.env.done && s.env.design.is_none() { s.env.resign(); }
                    if s.env.done {
                        let o = Outcome { resign_at: s.resign_at, ..s.env.outcome.clone().unwrap_or_default() };
                        let z = reward(&o, thr[si], cfg.obj);
                        let vals = std::mem::take(&mut s.vals);
                        let demo = if !o.ok && o.last_closed > 0 && !one_pass && s.env.macros.is_none() { relabelled_demo(&s.env, o.last_closed, &mut s.rng) } else { None };
                        done.push((si, vals, Some(Episode { task: s.initial.clone(), exec: std::mem::take(&mut s.exec), policy: std::mem::take(&mut s.policy), value: z, max_len: s.env.max_len, source: SRC_SELFPLAY, outcome: Some(o), marks: Default::default(), mrec: s.env.macros.as_ref().map(|m| Arc::new(m.record(&s.env.grid))) }), demo));
                        break;
                    }
                }
                let _ = &mut s.rng;
            }
            done
        };
        let mut results = if threads == 1 { worker() } else {
            std::thread::scope(|sc| {
                let hs: Vec<_> = (1..threads).map(|_| sc.spawn(worker)).collect();
                let mut results = worker();
                for h in hs { results.extend(h.join().unwrap()); }
                results
            })
        };
        // in slot order, whichever thread ran them
        results.sort_by_key(|r| r.0);
        let mut restart = vec![];
        for (si, vals, ep, demo) in results {
            let Some(ep) = ep else { continue };
            if let Some(d) = demo { self.relabelled += 1; self.episodes.push(d); }
            // Sparse entries are already in action order. Preserve that tie-break.
            let top = (0..ep.policy.len()).map(|j| {
                let mut actions = ep.policy.entries(j).to_vec();
                actions.sort_by(|a, b| b.1.total_cmp(&a.1));
                actions.into_iter().take(3).map(|(a, p)| {
                    let a = a as usize;
                    let name = if a == END { "END".to_string() } else if a < N_INS { (ACTIONS[a] as char).to_string() } else { format!("#{}", a - N_INS) };
                    (name, p)
                }).collect()
            }).collect();
            let n_arms = ep.task.rt.arms.len();
            self.decisions += ep.exec.len() as u64;
            let key = ep.task.key.clone();
            let o = ep.outcome.clone().unwrap();
            let thr_k = self.threshold(&key);
            let mut sol = None;
            if o.ok {
                let h = self.history.entry(key.clone()).or_default();
                h.push_back(o.obj(self.cfg.obj)); while h.len() > 64 { h.pop_front(); }
                let s = self.slots[si].env.solution();
                let better = self.best.get(&key).map_or(true, |b| o.sum < b.0);
                if better { self.best.insert(key.clone(), (o.sum, s.clone())); }
                sol = Some(s);
            }
            let root = (!self.one_pass).then(|| super::feat::root_obs(&ep.task, self.max_len));
            self.finished.push(Finished { shortened: self.slots[si].shortened, elapsed_ms: self.slots[si].started.elapsed().as_secs_f64() * 1000., task: key, reward: ep.value, decisions: ep.exec.len(), threshold: thr_k, outcome: o, solution: sol, top, values: vals, n_arms, root });
            self.episodes.push(ep);
            restart.push(si);
        }
        restart.sort_unstable(); restart.reverse();
        for si in restart {
            let seed = self.rng.int(1 << 30) as u32 + 1;
            match self.new_slot(seed) { Some(s) => self.slots[si] = s, None => { self.slots.remove(si); } }
        }
        // anything still able to advance (new slots) advances on the next call; gather waiting leaves
        self.order = (0..self.slots.len()).filter(|&i| self.slots[i].tree.as_ref().map_or(false, |t| t.waiting.is_some())).collect();
        if self.order.is_empty() && self.slots.iter().any(|s| !s.env.done) { return self.advance(); }
        self.order.len()
    }

    pub fn pending_len(&self) -> usize { self.order.len() }
    pub fn fill_pending(&self, batch: &mut Batch) {
        let (t, n_slots) = (batch.max_tok, super::feat::N_SLOTS);
        // Amortise thread creation over at least a few dozen observations.
        let chunk = self.order.len().div_ceil(self.threads.max(1)).max(32);
        let slots = &self.slots;
        std::thread::scope(|sc| {
            let parts = self.order.chunks(chunk).zip(batch.toks.chunks_mut(chunk * t * n_slots)).zip(batch.pos.chunks_mut(chunk * t * 2)).zip(batch.ntok.chunks_mut(chunk)).zip(batch.mask.chunks_mut(chunk * N_ACT));
            for ((((order, toks), pos), ntok), mask) in parts {
                let fill = move || for (i, &si) in order.iter().enumerate() {
                    let tr = slots[si].tree.as_ref().unwrap();
                    let n = tr.leaf_env().unwrap().observe(0, &mut toks[i * t * n_slots..(i + 1) * t * n_slots], &mut pos[i * t * 2..(i + 1) * t * 2], t);
                    ntok[i] = n as i32;
                    mask[i * N_ACT..(i + 1) * N_ACT].copy_from_slice(&tr.leaf_mask().unwrap());
                };
                if self.order.len() <= chunk { let mut fill = fill; fill(); } else { sc.spawn(fill); }
            }
        });
    }
    pub fn feed(&mut self, logits: &[f32], values: &[f32]) {
        let cfg = self.cfg.clone();
        let order = std::mem::take(&mut self.order);
        self.leaf_evals += order.len() as u64;
        for (i, &si) in order.iter().enumerate() {
            let s = &mut self.slots[si];
            if let Some(tr) = s.tree.as_mut() { tr.feed(&logits[i * N_ACT..(i + 1) * N_ACT], values[i], &cfg, &mut s.rng); }
        }
    }
    pub fn active(&self) -> usize { self.slots.iter().filter(|s| !s.env.done).count() }
}
