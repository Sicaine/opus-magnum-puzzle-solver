//! The solver pool: one worker thread per core (autoscaled from the cores this process may use),
//! time-slicing persistent jobs (solver version x puzzle x replica). Results are merged per
//! (solver version, puzzle), never get worse, are saved to disk and fed back into new jobs.

use om_core::chem::Puzzle;
use om_core::solvers::techniques::{Book, mine, transfer};
use om_core::solvers::{make_solver, Best, HistPoint, Saved, Solver, RUNNERS};
use rustc_hash::FxHasher;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::hash::Hasher;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

// Keep explicit settings authoritative. With a local trainer, reserve most
// logical CPUs for replay, search, data loading and GPU submission.
fn worker_budget(cores:usize, requested:usize, max:usize, training:bool)->usize {
    if requested>0 { requested.min(max) } else if training { (cores/4).max(1) } else { cores }
}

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

struct Job { key: JobKey, tick: usize, cursor: usize, context: Option<u32>, solver: Box<dyn Solver>, last_evals: u64 }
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
    active: RwLock<Arc<[Arc<Mutex<Job>>]>>,
    training_until: AtomicU64,
    pub techniques: Mutex<Book>,
    // Forget waits for in-flight slices so stale jobs cannot repopulate the book.
    run_guard: RwLock<()>,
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
struct SavedEntry {
    // One optional snapshot per file keeps the original array format readable.
    #[serde(default, skip_serializing_if="Option::is_none")]
    techniques: Option<Book>,
    rid: String, pid: String, sig: String, best: Best, history: Vec<HistPoint>, elapsed: f64 }

impl Pool {
    pub fn new(threads: usize, data_path: Option<std::path::PathBuf>, config_path: Option<std::path::PathBuf>) -> Arc<Pool> {
        let cores = detected_cores();
        let max_threads = (cores * 2).max(threads);
        let enabled = RUNNERS.iter().map(|r| (r.0.to_string(), true)).collect();
        Arc::new(Pool {
            cores, max_threads,
            config: RwLock::new(Config { running: false, mode: Mode::Focus, focus: String::new(), threads, enabled, lineup: default_lineup(), compare: None, set: "lb".into(), slice_ms: 50.0 }),
            puzzles: RwLock::new(HashMap::new()), sets: RwLock::new(HashMap::new()), seeds: RwLock::new(HashMap::new()),
            jobs: Mutex::new(HashMap::new()), active: RwLock::new(Arc::from([])), training_until: AtomicU64::new(0), techniques: Mutex::new(Book::default()), run_guard: RwLock::new(()), cursor: AtomicUsize::new(0),
            results: Mutex::new(HashMap::new()), evals_total: AtomicU64::new(0), busy_ns: AtomicU64::new(0), dirty: AtomicBool::new(false),
            data_path, config_path, shutdown: AtomicBool::new(false), started: Instant::now(),
        })
    }
    pub fn local_training(&self) -> bool {
        self.started.elapsed().as_millis() < self.training_until.load(Ordering::Relaxed) as u128
    }
    pub fn trainer_heartbeat(&self, running: bool) {
        let until = if running { self.started.elapsed().as_millis() as u64 + 15_000 } else { 0 };
        self.training_until.store(until, Ordering::Relaxed);
    }
    pub fn threads_in_use(&self) -> usize {
        worker_budget(self.cores,self.config.read().unwrap().threads,self.max_threads,self.local_training())
    }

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
                // Keep replicas available when a paused trainer releases the CPU.
                let replicas = (worker_budget(self.cores,cfg.threads,self.max_threads,false) / on.len().max(1)).max(1);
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
        *self.active.write().unwrap() = act.into();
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
        Job { key: (rid.clone(), pid.clone(), *replica), tick: 0, cursor: 0, context: None, solver, last_evals }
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
            let _guard = self.run_guard.read().unwrap();
            let active = self.active.read().unwrap().clone();
            if active.is_empty() { std::thread::sleep(Duration::from_millis(50)); continue; }
            let mut ran = false;
            for _ in 0..active.len() {
                let idx = self.cursor.fetch_add(1, Ordering::Relaxed) % active.len();
                let Ok(mut job) = active[idx].try_lock() else { continue };
                let t0 = Instant::now();
                if job.key.2 == 0 && matches!(job.key.0.as_str(), "orbit@12" | "evolution@7") {
                    if job.tick % 4 == 0 {
                        self.try_motion(&mut job, slice);
                        job.solver.base_mut().elapsed += t0.elapsed().as_secs_f64()*1000.;
                    }
                    job.tick += 1;
                }
                job.solver.iterate((slice - t0.elapsed().as_secs_f64()*1000.).max(0.1));
                self.busy_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
                let evals = job.solver.base().evals;
                self.evals_total.fetch_add(evals.saturating_sub(job.last_evals), Ordering::Relaxed);
                job.last_evals = evals;
                self.publish(&job.key, job.solver.as_ref());
                ran = true;
                break;
            }
            if !ran { std::thread::sleep(Duration::from_millis(2)); }
        }
    }
    fn try_motion(&self, job: &mut Job, slice: f64) {
        let (rid, pid, _) = &job.key;
        let p = &job.solver.base().p;
        if pid.starts_with("seed:") || p.production { return; }
        let count = self.techniques.lock().unwrap().len();
        if count == 0 { return; }
        let incumbent = |res: &HashMap<(String,String), RunnerResult>| {
            res.iter().filter(|((_, id), _)| id == pid)
                .filter_map(|(_, r)| r.best.as_ref()).min_by_key(|b| b.score.sum).cloned()
        };
        let base = incumbent(&self.results.lock().unwrap());
        let input = base.as_ref().map(|b| (&b.sol, b.score.sum));
        let current = input.map(|(_,s)|s);
        if current != job.context { job.context = current; job.cursor = 0; }
        let context = Book::context_key(p, input);
        let multi = input.is_some_and(|(s,_)| s.arms.len()>1);
        let proposal = self.techniques.lock().unwrap().propose(p, context, job.cursor, multi);
        job.cursor = job.cursor.wrapping_add(1);
        let Some((x,key)) = proposal else { return };
        let end = Instant::now() + Duration::from_secs_f64((slice * 0.0001).clamp(0., 0.003));
        let trial = transfer(p, &x, input, end);
        job.solver.base_mut().evals += trial.checked;
        self.techniques.lock().unwrap().observe(&job.solver.base().p,&x,key,&trial,end);
        self.mark_dirty();
        let Some((sol, score)) = trial.win else { return };
        // Recheck the whole field under the publication lock. Another worker
        // may have found a better machine while we were replaying this one.
        let mut res = self.results.lock().unwrap();
        let before = incumbent(&res).map(|b| b.score.sum);
        if before.is_some_and(|s| s <= score.sum) { return; }
        let p = &job.solver.base().p;
        let how = format!("Learned {} ({}) from {}", x.title(), x.moves, x.name);
        let r = res.entry((rid.clone(),pid.clone())).or_default();
        let t = job.solver.base().elapsed;
        r.best = Some(Best { sol: sol.clone(), score, at: t, how: how.clone() });
        r.history.push(HistPoint { t, sum: score.sum });
        self.techniques.lock().unwrap().credit(&x, p, rid, before, score.sum);
        drop(res);
        let patterns = mine(p, &sol, rid);
        self.techniques.lock().unwrap().learn(patterns, false);
        self.mark_dirty();
        job.solver.base_mut().record(&sol, score, &how);
        job.solver.seed(&sol);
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
                drop(res);
                let patterns = mine(&b.p, &best.sol, rid);
                self.techniques.lock().unwrap().learn(patterns, false);
                self.mark_dirty();
            }
        }
    }
    /// A machine found outside the race, such as by `oml.budget`. It stays only if it beats this runner's best.
    pub fn add_result(&self, rid: &str, pid: &str, sol: om_core::Solution, ms: f64, how: &str) -> Result<bool, String> {
        let _guard = self.run_guard.read().unwrap();
        if !RUNNERS.iter().any(|r| r.0 == rid) { return Err(format!("unknown runner {rid}")); }
        let p = self.puzzles.read().unwrap().get(pid).cloned().ok_or_else(|| format!("unknown puzzle {pid}"))?;
        let score = om_core::evaluate(&p, &sol, om_core::EvalOpts::stored()).score.ok_or("the machine does not work")?;
        let mut res = self.results.lock().unwrap();
        let r = res.entry((rid.to_string(), pid.to_string())).or_default();
        if r.best.as_ref().map_or(false, |x| x.score.sum <= score.sum) { return Ok(false); }
        let machine = sol.clone();
        r.restored_elapsed += ms;
        let t = r.elapsed();
        r.best = Some(Best { sol, score, at: t, how: how.to_string() });
        r.history.push(HistPoint { t, sum: score.sum });
        drop(res);
        let patterns = mine(&p, &machine, rid);
        self.techniques.lock().unwrap().learn(patterns, false);
        self.mark_dirty();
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
        let mut snapshot = None;
        for e in list {
            if e.techniques.is_some() { snapshot = e.techniques; }
            let Some(p) = ps.get(&e.pid) else { continue };
            if puzzle_sig(p) != e.sig || !RUNNERS.iter().any(|r| r.0 == e.rid) { continue; }
            let r = res.entry((e.rid, e.pid)).or_default();
            if r.best.as_ref().map_or(true, |b| e.best.score.sum < b.score.sum) { r.best = Some(e.best); r.history = e.history; }
            r.restored_elapsed = r.restored_elapsed.max(e.elapsed);
            n += 1;
        }
        let mut book = snapshot.unwrap_or_default();
        if !book.stations_scanned && n > 0 {
            let upgrading = !book.is_empty();
            let mut rows: Vec<_> = res.iter().collect();
            rows.sort_by_key(|(key,_)| *key);
            for ((rid,pid), r) in rows {
                let Some(b) = r.best.as_ref() else { continue };
                if pid.starts_with("seed:") || (upgrading && b.sol.arms.len()<2 && b.sol.glyphs.is_empty()) {continue;}
                if om_core::evaluate(&ps[pid], &b.sol, om_core::EvalOpts::stored()).score.is_some() {
                    book.learn(mine(&ps[pid], &b.sol, rid), true);
                }
            }
            self.mark_dirty();
        }
        book.stations_scanned=true;
        *self.techniques.lock().unwrap() = book;
        n
    }
    pub fn save(&self) {
        if !self.dirty.swap(false, Ordering::Relaxed) { return; }
        let Some(path) = &self.data_path else { return };
        let ps = self.puzzles.read().unwrap();
        let res = self.results.lock().unwrap();
        let mut list: Vec<SavedEntry> = res.iter().filter_map(|((rid, pid), r)| {
            let best = r.best.clone()?; let p = ps.get(pid)?;
            Some(SavedEntry { techniques: None, rid: rid.clone(), pid: pid.clone(), sig: puzzle_sig(p), best, history: r.history.iter().rev().take(60).rev().cloned().collect(), elapsed: r.elapsed() })
        }).collect();
        if let Some(first) = list.first_mut() {
            let mut book=self.techniques.lock().unwrap().clone();
            book.stations_scanned=true;
            first.techniques = Some(book);
        }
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
        let _guard = self.run_guard.write().unwrap();
        self.results.lock().unwrap().clear();
        *self.techniques.lock().unwrap() = Book::default();
        self.jobs.lock().unwrap().clear();
        self.mark_dirty();
        self.reschedule();
    }
}

#[cfg(test)]
mod technique_tests {
    use super::*;
    #[test]
    fn manual_and_automatic_worker_budgets() {
        assert_eq!(worker_budget(24,0,48,true),6);
        assert_eq!(worker_budget(24,0,48,false),24);
        assert_eq!(worker_budget(24,12,48,true),12);
        assert_eq!(worker_budget(1,0,2,true),1);
        let pool = Pool::new(0,None,None);
        pool.trainer_heartbeat(true);
        assert!(pool.local_training());
        pool.trainer_heartbeat(false);
        assert_eq!(pool.threads_in_use(),pool.cores);
    }
    #[test]
    fn share_replay_restore_and_forget() {
        let path = std::env::temp_dir().join(format!("motion-test-{}.json", std::process::id()));
        let start = || {
            let pool = Pool::new(1, Some(path.clone()), None);
            pool.add_puzzles("gen", om_core::gen::generate_puzzles(7, 24));
            pool
        };
        let pool = start();
        let mut source = pool.new_job(&("orbit@12".into(), "g7-1".into(), 0));
        source.solver.iterate(150.);
        pool.publish(&source.key, source.solver.as_ref());
        assert!(!pool.techniques.lock().unwrap().is_empty());
        let mut target = pool.new_job(&("evolution@7".into(), "g7-2".into(), 0));
        pool.try_motion(&mut target, 100.);
        let best = target.solver.base().best.as_ref().unwrap();
        assert_eq!(om_core::evaluate(&target.solver.base().p, &best.sol, om_core::EvalOpts::stored()).score.unwrap().sum, best.score.sum);
        pool.save();
        let restarted = start();
        assert_eq!(restarted.load(), 2);
        let book = restarted.techniques.lock().unwrap().clone();
        assert_eq!((book.firsts,book.transfers), (1,1));
        assert_eq!(book.summary(),pool.techniques.lock().unwrap().summary());
        restarted.forget();
        assert!(restarted.techniques.lock().unwrap().is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
