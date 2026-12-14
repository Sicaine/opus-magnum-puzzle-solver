//! The solver pool: one worker thread per core (autoscaled from the cores this process may use),
//! time-slicing persistent jobs (solver version x puzzle x replica). Results are merged per
//! (solver version, puzzle), never get worse, are saved to disk and fed back into new jobs.

use om_core::chem::Puzzle;
use om_core::solvers::{make_solver, Best, HistPoint, Saved, Solver, RUNNERS};
use rustc_hash::FxHasher;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::hash::Hasher;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

pub fn detected_cores() -> usize { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) }

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode { Focus, Sweep }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub running: bool,
    pub mode: Mode,
    pub focus: String,
    /// worker threads in use (0 = auto: every detected core)
    pub threads: usize,
    pub enabled: BTreeMap<String, bool>,
    /// runner ids in the race (newest version of each family, or one family's versions when comparing)
    pub lineup: Vec<String>,
    pub compare: Option<String>,
    pub set: String,
    pub slice_ms: f64,
}

pub fn family(rid: &str) -> &str { rid.split('@').next().unwrap_or(rid) }
pub fn version(rid: &str) -> u32 { rid.split('@').nth(1).and_then(|v| v.parse().ok()).unwrap_or(1) }
/// Newest version of every family.
pub fn default_lineup() -> Vec<String> {
    let mut best: BTreeMap<&str, &str> = BTreeMap::new();
    for (rid, _) in RUNNERS { let f = family(rid); if best.get(f).map_or(true, |b| version(b) < version(rid)) { best.insert(f, rid); } }
    let order = ["planner", "evolution", "hybrid", "nrpa", "width", "pipeline", "foundry", "repair", "orbit"];
    // Families missing from `order` follow at the end, so a new solver shows up without an edit here.
    let rest: Vec<&str> = best.keys().copied().filter(|f| !order.contains(f)).collect();
    order.iter().copied().chain(rest).filter_map(|f| best.get(f).map(|s| s.to_string())).collect()
}
pub fn family_lineup(fam: &str) -> Vec<String> {
    let mut v: Vec<String> = RUNNERS.iter().map(|r| r.0.to_string()).filter(|r| family(r) == fam).collect();
    v.sort_by_key(|r| std::cmp::Reverse(version(r)));
    v
}

pub fn puzzle_sig(p: &Puzzle) -> String {
    let s = serde_json::to_string(&(&p.reagents, &p.products, p.output_scale)).unwrap_or_default();
    let mut h = FxHasher::default(); h.write(s.as_bytes());
    format!("{:x}:{}", h.finish(), s.len())
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RunnerResult {
    pub best: Option<Best>,
    pub history: Vec<HistPoint>,
    /// search time already spent in earlier sessions
    pub restored_elapsed: f64,
    #[serde(skip)] pub replicas: BTreeMap<usize, (f64, serde_json::Value)>,
}
impl RunnerResult {
    pub fn elapsed(&self) -> f64 { self.replicas.values().map(|r| r.0).fold(self.restored_elapsed, f64::max) }
    pub fn stats(&self) -> serde_json::Value {
        let mut agg = serde_json::Map::new();
        for (_, (_, s)) in &self.replicas {
            if let Some(o) = s.as_object() {
                for (k, v) in o {
                    match (agg.get(k).and_then(|x| x.as_f64()), v.as_f64()) {
                        (Some(a), Some(b)) => { agg.insert(k.clone(), serde_json::json!(a + b)); }
                        (None, _) => { agg.insert(k.clone(), v.clone()); }
                        _ => {}
                    }
                }
            }
        }
        serde_json::Value::Object(agg)
    }
}

struct Job { solver: Box<dyn Solver>, last_evals: u64 }
type JobKey = (String, String, usize);

pub struct Pool {
    pub cores: usize,
    pub max_threads: usize,
    pub config: RwLock<Config>,
    pub puzzles: RwLock<HashMap<String, Arc<Puzzle>>>,
    pub sets: RwLock<HashMap<String, Vec<String>>>,
    /// machines a puzzle's runners start from (the seeded copies of the leaderboard puzzles)
    pub seeds: RwLock<HashMap<String, Vec<om_core::Solution>>>,
    jobs: Mutex<HashMap<JobKey, Arc<Mutex<Job>>>>,
    active: RwLock<Vec<Arc<Mutex<Job>>>>,
    active_keys: RwLock<Vec<JobKey>>,
    cursor: AtomicUsize,
    pub results: Mutex<HashMap<(String, String), RunnerResult>>,
    pub evals_total: AtomicU64,
    pub busy_ns: AtomicU64,
    dirty: AtomicBool,
    pub data_path: Option<std::path::PathBuf>,
    /// where the race settings (running, mode, focus, threads, solvers) are remembered
    pub config_path: Option<std::path::PathBuf>,
    shutdown: AtomicBool,
    pub started: Instant,
}

#[derive(Serialize, Deserialize)]
struct SavedEntry { rid: String, pid: String, sig: String, best: Best, history: Vec<HistPoint>, elapsed: f64 }

impl Pool {
    pub fn new(threads: usize, data_path: Option<std::path::PathBuf>, config_path: Option<std::path::PathBuf>) -> Arc<Pool> {
        let cores = detected_cores();
        let max_threads = (cores * 2).max(threads);
        let enabled = RUNNERS.iter().map(|r| (r.0.to_string(), true)).collect();
        Arc::new(Pool {
            cores, max_threads,
            config: RwLock::new(Config { running: false, mode: Mode::Focus, focus: String::new(), threads, enabled, lineup: default_lineup(), compare: None, set: "lb".into(), slice_ms: 50.0 }),
            puzzles: RwLock::new(HashMap::new()), sets: RwLock::new(HashMap::new()), seeds: RwLock::new(HashMap::new()),
            jobs: Mutex::new(HashMap::new()), active: RwLock::new(vec![]), active_keys: RwLock::new(vec![]), cursor: AtomicUsize::new(0),
            results: Mutex::new(HashMap::new()), evals_total: AtomicU64::new(0), busy_ns: AtomicU64::new(0), dirty: AtomicBool::new(false),
            data_path, config_path, shutdown: AtomicBool::new(false), started: Instant::now(),
        })
    }
    pub fn threads_in_use(&self) -> usize { let t = self.config.read().unwrap().threads; if t == 0 { self.cores } else { t.min(self.max_threads) } }

    pub fn add_puzzles(&self, set: &str, list: Vec<Puzzle>) {
        let mut ps = self.puzzles.write().unwrap();
        let ids: Vec<String> = list.iter().map(|p| p.id.clone()).collect();
        for p in list { ps.insert(p.id.clone(), Arc::new(p)); }
        let mut sets = self.sets.write().unwrap();
        let entry = sets.entry(set.to_string()).or_default();
        for id in ids { if !entry.contains(&id) { entry.push(id); } }
    }

    /// Rebuild the active job list from the config (jobs persist across changes: nothing resets).
    pub fn reschedule(&self) {
        let cfg = self.config.read().unwrap().clone();
        let ps = self.puzzles.read().unwrap();
        let on: Vec<String> = cfg.lineup.iter().filter(|r| *cfg.enabled.get(*r).unwrap_or(&true)).cloned().collect();
        let mut keys: Vec<JobKey> = vec![];
        // polymers are for the Pipeline runner alone
        let supported = |rid: &str, pid: &str| ps.get(pid).map_or(false, |p| if rid.starts_with("pipeline") { om_core::solvers::pipeline::analysis(p).supported } else if matches!(rid, "orbit@5" | "orbit@6" | "orbit@7" | "orbit@8" | "orbit@9" | "orbit@10" | "orbit@11" | "orbit@12" | "evolution@7") || rid.starts_with("foundry") || rid.starts_with("repair") { om_core::solvers::pipeline::analysis(p).supported || om_core::solvers::pipeline::analysis_finite(p).supported } else { om_core::analyze_cached(p).supported });
        match cfg.mode {
            Mode::Focus => {
                let on: Vec<&String> = on.iter().filter(|r| supported(r, &cfg.focus)).collect();
                let replicas = (self.threads_in_use() / on.len().max(1)).max(1);
                for r in &on { for k in 0..replicas { keys.push(((*r).clone(), cfg.focus.clone(), k)); } }
            }
            Mode::Sweep => {
                let sets = self.sets.read().unwrap();
                let list = sets.get(&cfg.set).cloned().unwrap_or_default();
                for pid in &list { for r in on.iter().filter(|r| supported(r, pid)) { keys.push((r.clone(), pid.clone(), 0)); } }
            }
        }
        drop(ps);
        let mut jobs = self.jobs.lock().unwrap();
        let mut act = vec![];
        for k in &keys {
            let j = jobs.entry(k.clone()).or_insert_with(|| Arc::new(Mutex::new(self.new_job(k)))).clone();
            act.push(j);
        }
        *self.active.write().unwrap() = act;
        *self.active_keys.write().unwrap() = keys;
    }
    fn new_job(&self, (rid, pid, replica): &JobKey) -> Job {
        let p = self.puzzles.read().unwrap().get(pid).cloned().expect("puzzle");
        let mut h = FxHasher::default(); h.write(rid.as_bytes()); h.write(pid.as_bytes()); h.write_usize(*replica);
        let mut solver = make_solver(rid, &p, h.finish() as u32).expect("solver");
        // continue from the best known result (saved earlier or found by another replica)
        if let Some(r) = self.results.lock().unwrap().get(&(rid.clone(), pid.clone())) {
            if let Some(b) = &r.best { let _ = solver.adopt(&Saved { best: b.clone(), history: r.history.clone(), elapsed: r.elapsed() }); }
        }
        for ((_, other), r) in self.results.lock().unwrap().iter() {
            if other == pid { if let Some(b) = &r.best { solver.seed(&b.sol); } }
        }
        for m in self.seeds.read().unwrap().get(pid).into_iter().flatten() { solver.seed(m); }
        let last_evals = solver.base().evals;
        Job { solver, last_evals }
    }

    pub fn start_workers(self: &Arc<Self>) {
        for i in 0..self.max_threads {
            let pool = self.clone();
            std::thread::Builder::new().name(format!("solver-{i}")).spawn(move || pool.worker(i)).expect("spawn");
        }
        let pool = self.clone();
        std::thread::spawn(move || loop { std::thread::sleep(Duration::from_secs(5)); if pool.shutdown.load(Ordering::Relaxed) { break; } pool.save(); });
    }
    fn worker(&self, i: usize) {
        loop {
            if self.shutdown.load(Ordering::Relaxed) { return; }
            let (running, slice) = { let c = self.config.read().unwrap(); (c.running, c.slice_ms) };
            if !running || i >= self.threads_in_use() { std::thread::sleep(Duration::from_millis(100)); continue; }
            let active = self.active.read().unwrap().clone();
            let keys = self.active_keys.read().unwrap().clone();
            if active.is_empty() { std::thread::sleep(Duration::from_millis(50)); continue; }
            let mut ran = false;
            for _ in 0..active.len() {
                let idx = self.cursor.fetch_add(1, Ordering::Relaxed) % active.len();
                let Ok(mut job) = active[idx].try_lock() else { continue };
                let t0 = Instant::now();
                job.solver.iterate(slice);
                self.busy_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                let evals = job.solver.base().evals;
                self.evals_total.fetch_add(evals.saturating_sub(job.last_evals), Ordering::Relaxed);
                job.last_evals = evals;
                self.publish(&keys[idx], job.solver.as_ref());
                ran = true;
                break;
            }
            if !ran { std::thread::sleep(Duration::from_millis(2)); }
        }
    }
    fn publish(&self, (rid, pid, replica): &JobKey, s: &dyn Solver) {
        let b = s.base();
        let mut res = self.results.lock().unwrap();
        let r = res.entry((rid.clone(), pid.clone())).or_default();
        r.replicas.insert(*replica, (b.elapsed, s.progress()));
        if let Some(best) = &b.best {
            if r.best.as_ref().map_or(true, |x| best.score.sum < x.score.sum) {
                r.best = Some(best.clone());
                r.history.push(HistPoint { t: b.elapsed, sum: best.score.sum });
                self.dirty.store(true, Ordering::Relaxed);
            }
        }
    }
    /// A machine found outside the race, such as by `oml.budget`. It stays only if it beats this runner's best.
    pub fn add_result(&self, rid: &str, pid: &str, sol: om_core::Solution, ms: f64, how: &str) -> Result<bool, String> {
        if !RUNNERS.iter().any(|r| r.0 == rid) { return Err(format!("unknown runner {rid}")); }
        let p = self.puzzles.read().unwrap().get(pid).cloned().ok_or_else(|| format!("unknown puzzle {pid}"))?;
        let score = om_core::evaluate(&p, &sol, om_core::EvalOpts::stored()).score.ok_or("the machine does not work")?;
        let mut res = self.results.lock().unwrap();
        let r = res.entry((rid.to_string(), pid.to_string())).or_default();
        if r.best.as_ref().map_or(false, |x| x.score.sum <= score.sum) { return Ok(false); }
        r.restored_elapsed += ms;
        self.dirty.store(true, Ordering::Relaxed);
        let t = r.elapsed();
        r.best = Some(Best { sol, score, at: t, how: how.to_string() });
        r.history.push(HistPoint { t, sum: score.sum });
        Ok(true)
    }
    pub fn stop(&self) { self.shutdown.store(true, Ordering::Relaxed); self.save(); }

    // ---------------------------------------------------------------- persistence
    pub fn load(&self) -> usize {
        let Some(path) = &self.data_path else { return 0 };
        let Ok(s) = std::fs::read_to_string(path) else { return 0 };
        let Ok(list) = serde_json::from_str::<Vec<SavedEntry>>(&s) else { eprintln!("could not read {}", path.display()); return 0 };
        let ps = self.puzzles.read().unwrap();
        let mut res = self.results.lock().unwrap();
        let mut n = 0;
        for e in list {
            let Some(p) = ps.get(&e.pid) else { continue };
            if puzzle_sig(p) != e.sig || !RUNNERS.iter().any(|r| r.0 == e.rid) { continue; }
            let r = res.entry((e.rid, e.pid)).or_default();
            if r.best.as_ref().map_or(true, |b| e.best.score.sum < b.score.sum) { r.best = Some(e.best); r.history = e.history; }
            r.restored_elapsed = r.restored_elapsed.max(e.elapsed);
            n += 1;
        }
        n
    }
    pub fn save(&self) {
        if !self.dirty.swap(false, Ordering::Relaxed) { return; }
        let Some(path) = &self.data_path else { return };
        let ps = self.puzzles.read().unwrap();
        let res = self.results.lock().unwrap();
        let list: Vec<SavedEntry> = res.iter().filter_map(|((rid, pid), r)| {
            let best = r.best.clone()?; let p = ps.get(pid)?;
            Some(SavedEntry { rid: rid.clone(), pid: pid.clone(), sig: puzzle_sig(p), best, history: r.history.iter().rev().take(60).rev().cloned().collect(), elapsed: r.elapsed() })
        }).collect();
        drop(res); drop(ps);
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, serde_json::to_vec(&list).unwrap()).is_ok() { let _ = std::fs::rename(&tmp, path); }
    }
    /// Restore the race settings of the last session; returns false when there are none. `threads`
    /// from the command line wins over the saved value.
    pub fn load_config(&self) -> bool {
        let Some(saved) = self.config_path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str::<Config>(&s).ok()) else { return false };
        let mut c = self.config.write().unwrap();
        let threads = if c.threads > 0 { c.threads } else { saved.threads.min(self.max_threads) };
        let known = |r: &String| RUNNERS.iter().any(|x| x.0 == r);
        // the normal race always holds the newest versions, so a new solver version joins by itself
        let lineup = match &saved.compare { Some(f) => family_lineup(f), None => default_lineup() };
        let enabled = saved.enabled.into_iter().filter(|(r, _)| known(r)).chain(c.enabled.clone()).fold(BTreeMap::new(), |mut m, (r, v)| { m.entry(r).or_insert(v); m });
        // a restart never starts the race by itself: it takes 21 cores, and training slows to a third
        *c = Config { running: false, mode: saved.mode, focus: saved.focus, threads, enabled, lineup, compare: saved.compare, set: saved.set, slice_ms: saved.slice_ms };
        true
    }
    pub fn save_config(&self) {
        let Some(path) = &self.config_path else { return };
        let Ok(b) = serde_json::to_vec_pretty(&*self.config.read().unwrap()) else { return };
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, b).is_ok() { let _ = std::fs::rename(&tmp, path); }
    }
    pub fn mark_dirty(&self) { self.dirty.store(true, Ordering::Relaxed); }
    pub fn forget(&self) {
        self.results.lock().unwrap().clear();
        self.jobs.lock().unwrap().clear();
        self.mark_dirty();
        self.reschedule();
    }
}
