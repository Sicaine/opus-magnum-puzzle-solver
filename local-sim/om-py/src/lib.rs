//! `om`: Python bindings for the Opus Magnum RL environment.
//!
//! * `Library` – puzzles (leaderboard, generated) and tasks (puzzle + layout to write programs for).
//! * `Replay` – the episode store that imitation data and self-play feed; `sample()` regenerates
//!   observations in parallel and returns raw little-endian buffers (wrap with `numpy.frombuffer`).
//! * `SelfPlay` – many Gumbel searches at once; `advance()` runs them until they wait for the
//!   network, `pending()` returns that batch, `feed()` gives the network's answers back.
//!
//! Heavy calls release the GIL, so an actor thread and a learner thread can run side by side.
//! Structured results are returned as JSON strings (`json.loads`).

use om_core::chem::Puzzle;
use om_core::solvers::techniques::Book;
use om_core::rl::*;
use om_core::sim::{evaluate, EvalOpts, Solution};
use pyo3::exceptions::{PyKeyError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

fn err<E: std::fmt::Display>(e: E) -> PyErr { PyValueError::new_err(e.to_string()) }
/// Pack only observations, keeping labels, masks and lengths in original order.
/// The returned permutation maps each packed row to its original slot. Each
/// contiguous group uses its own longest length, including a partial last group.
fn pack_observations(b: &mut Batch, width: usize, inference: bool) -> Vec<i32> {
    let mut order: Vec<i32> = (0..b.b as i32).collect();
    if !inference || width < b.b { order.sort_by_key(|&i| b.ntok[i as usize]); }
    let stride = |group: &[i32]| group.iter().map(|&i| b.ntok[i as usize] as usize).max().unwrap_or(0);
    let total: usize = order.chunks(width).map(|g| g.len() * stride(g)).sum();
    let mut toks = Vec::with_capacity(total * N_SLOTS);
    let mut pos = Vec::with_capacity(total * 2);
    for group in order.chunks(width) {
        let n = stride(group);
        for &i in group {
            let at = i as usize * b.max_tok;
            toks.extend_from_slice(&b.toks[at * N_SLOTS..(at + n) * N_SLOTS]);
            pos.extend_from_slice(&b.pos[at * 2..(at + n) * 2]);
        }
    }
    b.toks = toks;
    b.pos = pos;
    order
}

fn batch_tuple<'py>(py: Python<'py>, b: &Batch, order: Option<Vec<i32>>, targets: bool)
    -> PyResult<Bound<'py, pyo3::types::PyTuple>>
{
    let mut fields = vec![b.b.into_pyobject(py)?.into_any()];
    let mut push = |data: &[u8]| fields.push(PyBytes::new(py, data).into_any());
    push(&b.toks);
    push(bytes_of(&b.pos));
    push(bytes_of(&b.ntok));
    push(bytes_of(&b.mask));
    if targets {
        push(bytes_of(&b.policy));
        push(bytes_of(&b.value));
        push(&b.source);
        if !b.intent.is_empty() { push(&b.intent); }
    }
    if let Some(idx) = order { push(bytes_of(&idx)); }
    pyo3::types::PyTuple::new(py, fields)
}

fn f32s(b: &[u8]) -> Vec<f32> { b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect() }
fn bytes_of<T: Copy>(v: &[T]) -> &[u8] { unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) } }

/// Up to `n` reachable layouts of a puzzle (see `make_layouts`); a share `wide` have three or more arms.
fn sample_layouts(p: &Puzzle, n: usize, seed: u32, wide: f64, competitive: bool) -> Vec<Arc<Task>> {
    let an = om_core::analyze_cached(p);
    let multi = competitive.then(|| om_core::solvers::orbit10::alternate(p, &an)).flatten();
    let mut rng = om_core::geom::Rng::new(seed.max(1));
    let mut out = vec![];
    let mut tries = 0;
    while out.len() < n && tries < n * 60 {
        tries += 1;
        let sol = if let Some(other) = multi.as_ref().filter(|_| tries % 5 == 1) {
            om_core::solvers::layout::sample_hub_layout(p, other, &mut rng, None, None, None, true)
        } else if wide > 0.0 && rng.chance(wide) {
            om_core::solvers::width::wide_spine(p, &an, &mut rng)
        } else if rng.chance(0.6) {
            om_core::solvers::layout::sample_hub_layout(p, &an, &mut rng, None, None, None, true)
        } else {
            let mut evo = om_core::solvers::evo::Evo::new(p, rng.int(1 << 30) as u32 + 1, om_core::solvers::evo::EvoOpts::v2());
            evo.random_solution()
        };
        let Some(sol) = sol.filter(|s| om_core::solvers::layout::reachable_parts(p, s).iter().all(|&r| r)) else { continue };
        if let Ok(t) = Task::new(&p.id, p.clone(), sol) { out.push(t); }
    }
    out
}
fn add_layouts(g: &mut Lib, puzzle_id: &str, made: Vec<Arc<Task>>) -> Vec<String> {
    made.into_iter().map(|t| {
        g.layouts_made += 1;
        let name = format!("layout:{}:{}", puzzle_id, g.layouts_made);
        g.tasks.insert(name.clone(), t);
        name
    }).collect()
}

#[derive(Default)]
struct Lib {
    puzzles: HashMap<String, Puzzle>,
    by_file: HashMap<String, String>,
    meta: HashMap<String, Value>,
    tasks: HashMap<String, Arc<Task>>,
    layouts_made: usize,
}

/// Owned by one training run. Do not copy the full collection through
/// Python on every candidate. Only checkpoints need the serialized form.
#[pyclass(module = "om")]
struct TechniqueBook { inner: Mutex<Book> }

#[pymethods]
impl TechniqueBook {
    #[new]
    #[pyo3(signature = (snapshot=None))]
    fn new(snapshot: Option<&str>) -> PyResult<Self> {
        let book = snapshot.map(serde_json::from_str).transpose().map_err(err)?.unwrap_or_default();
        Ok(Self { inner: Mutex::new(book) })
    }
    fn snapshot(&self, py: Python<'_>) -> PyResult<String> {
        py.allow_threads(|| serde_json::to_string(&*self.inner.lock().unwrap())).map_err(err)
    }
    fn insights(&self, py: Python<'_>) -> String {
        py.allow_threads(|| {
            let b=self.inner.lock().unwrap().clone();
            b.insights().to_string()
        })
    }
    fn status(&self, py: Python<'_>) -> String {
        py.allow_threads(|| self.inner.lock().unwrap().training_status().to_string())
    }
}

#[pyclass(module = "om")]
struct Library { inner: RwLock<Lib> }

#[pymethods]
impl Library {
    #[new]
    fn new() -> Self { Library { inner: RwLock::new(Lib::default()) } }

    /// Load `src/leaderboard.json` (the bundled list of Sum-category puzzles). Returns the count.
    fn load_leaderboard(&self, path: &str) -> PyResult<usize> {
        let s = std::fs::read_to_string(path).map_err(err)?;
        let list = om_core::files::leaderboard_puzzles(&s);
        let mut g = self.inner.write().unwrap();
        let n = list.len();
        for (p, x) in list {
            let record = x["record"].as_str().and_then(|r| { let r = r.replace('\'', "\""); serde_json::from_str::<Value>(&r).ok() }).or_else(|| x.get("record").cloned()).unwrap_or(Value::Null);
            let sum = record.get("sum").and_then(|v| v.as_f64());
            g.meta.insert(p.id.clone(), json!({ "group": x["group"], "date": x["date"], "record_sum": sum }));
            if let Some(f) = &p.file_id { g.by_file.insert(f.clone(), p.id.clone()); }
            g.puzzles.insert(p.id.clone(), p);
        }
        Ok(n)
    }
    /// Generated puzzles (ids `g<seed>-<n>`, with a difficulty).
    fn add_generated(&self, seed: u32, count: usize) -> usize {
        let ps = om_core::gen::generate_puzzles(seed, count);
        let mut g = self.inner.write().unwrap();
        let n = ps.len();
        for p in ps { g.puzzles.insert(p.id.clone(), p); }
        n
    }
    /// Leaderboard-shaped puzzles (ids `r<seed>-<n>`), polymers included.
    fn add_rich(&self, seed: u32, count: usize) -> usize {
        let ps = om_core::gen::generate_rich(seed, count);
        let mut g = self.inner.write().unwrap();
        let n = ps.len();
        for p in ps { g.puzzles.insert(p.id.clone(), p); }
        n
    }
    /// JSON list: id, name, group, difficulty, supported, record_sum, products.
    fn puzzles_json(&self) -> String {
        let g = self.inner.read().unwrap();
        let mut v: Vec<Value> = g.puzzles.values().map(|p| {
            let an = om_core::analyze_cached(p);
            let m = g.meta.get(&p.id).cloned().unwrap_or(json!({}));
            json!({ "id": p.id, "name": p.name, "group": m["group"], "difficulty": p.difficulty, "supported": an.supported, "reason": an.reason, "record_sum": m["record_sum"], "products": p.products.len() })
        }).collect();
        v.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        Value::Array(v).to_string()
    }
    fn puzzle_json(&self, id: &str) -> PyResult<String> {
        let g = self.inner.read().unwrap();
        g.puzzles.get(id).map(|p| serde_json::to_string(p).unwrap()).ok_or_else(|| PyKeyError::new_err(id.to_string()))
    }
    /// Add a task: a layout (solution JSON; tapes are ignored) for a puzzle.
    fn add_task(&self, name: &str, puzzle_id: &str, layout_json: &str) -> PyResult<()> {
        let sol: Solution = serde_json::from_str(layout_json).map_err(err)?;
        let mut g = self.inner.write().unwrap();
        let p = g.puzzles.get(puzzle_id).cloned().ok_or_else(|| PyKeyError::new_err(puzzle_id.to_string()))?;
        let t = Task::new(puzzle_id, p, sol).map_err(err)?;
        g.tasks.insert(name.to_string(), t);
        Ok(())
    }
    /// Sample `n` layouts for a puzzle (single-arm hubs from the planner's sampler and multi-arm
    /// layouts from the evolution generator); returns the new task names. Layouts whose parts no
    /// gripper can reach are skipped, so a puzzle may get fewer than `n` or none: the trained network
    /// solved 0 of 2 256 such attempts on puzzles where it solves 8-79 % of the reachable ones.
    fn make_layouts(&self, py: Python<'_>, puzzle_id: &str, n: usize, seed: u32) -> PyResult<Vec<String>> {
        let p = self.inner.read().unwrap().puzzles.get(puzzle_id).cloned().ok_or_else(|| PyKeyError::new_err(puzzle_id.to_string()))?;
        let made = py.allow_threads(|| sample_layouts(&p, n, seed, 0.0, false));
        let mut g = self.inner.write().unwrap();
        Ok(add_layouts(&mut g, puzzle_id, made))
    }
    /// Draw geometric assembly proposals without testing a program. Task::new
    /// clears every tape and start offset before compiling the board.
    fn assembly_layouts(&self, py: Python<'_>, puzzle_id: &str, n: usize, seed: u32) -> PyResult<Vec<String>> {
        let p = self.inner.read().unwrap().puzzles.get(puzzle_id).cloned().ok_or_else(|| PyKeyError::new_err(puzzle_id.to_string()))?;
        let made = py.allow_threads(|| {
            let b = om_core::solvers::Base::new(&p, seed);
            let Some(mut generator) = om_core::solvers::assembly::Assembly::extended(&b, seed) else { return vec![] };
            (0..n.saturating_mul(128)).filter_map(|_| {
                Task::new(&p.id, p.clone(), generator.candidate(&b)?).ok()
            }).take(n).collect()
        });
        Ok(add_layouts(&mut self.inner.write().unwrap(), puzzle_id, made))
    }
    /// Blank boards for program learning. Kept separate from fixed exam layouts.
    #[pyo3(signature = (ids, replay=None, max_len=96))]
    fn production_layouts(&self, py: Python<'_>, ids: Vec<String>, replay: Option<&Replay>, max_len: u32) -> PyResult<Vec<String>> {
        let ps = {
            let g = self.inner.read().unwrap();
            ids.iter().map(|id| g.puzzles.get(id).cloned().ok_or_else(|| PyKeyError::new_err(id.clone()))).collect::<PyResult<Vec<_>>>()?
        };
        let teach = replay.is_some();
        let boards = py.allow_threads(|| ps.into_iter().filter_map(|p| {
            let s = om_core::solvers::orbit12::radial::board(&p)
                .or_else(|| om_core::solvers::orbit10::Stations::board(&p))
                .or_else(|| om_core::solvers::orbit9::Lines::board(&p))?;
            let id = p.id.clone();
            let demo = if teach { demo_from_solution(&id, &p, &s, max_len, 0.5, SRC_SOLVER).ok() } else { None };
            Some((format!("production:{id}"), Task::new(&id, p, s).ok()?, demo))
        }).collect::<Vec<_>>());
        let mut names = vec![];
        let mut demos = vec![];
        {
            let mut g = self.inner.write().unwrap();
            for (name, task, demo) in boards {
                g.tasks.insert(name.clone(), task);
                names.push(name);
                demos.extend(demo);
            }
        }
        if let Some(replay) = replay {
            let mut r = replay.inner.lock().unwrap();
            for demo in demos { r.push(demo); }
        }
        Ok(names)
    }

    fn pattern_features<'py>(&self, py: Python<'py>, names: Vec<String>) -> PyResult<Bound<'py, PyBytes>> {
        let g = self.inner.read().unwrap();
        let mut rows = vec![];
        for name in names {
            let task = g.tasks.get(&name).ok_or_else(|| PyKeyError::new_err(name.clone()))?;
            rows.extend(patterns::features(task));
        }
        Ok(PyBytes::new(py, bytes_of(&rows)))
    }

    /// Score blank macro boards using the same two networks as orbit@5.
    fn factory_scores(&self, puzzle_id: &str, names: Vec<String>) -> PyResult<(f32, Vec<f32>)> {
        use om_core::solvers::{guide, pipeline};
        let g = self.inner.read().unwrap();
        let p = g.puzzles.get(puzzle_id).ok_or_else(|| PyKeyError::new_err(puzzle_id.to_string()))?;
        let an = pipeline::analysis(p);
        let mut scores = Vec::new();
        for name in names {
            let t = g.tasks.get(&name).ok_or_else(|| PyKeyError::new_err(name.clone()))?;
            if t.key != puzzle_id || t.macro_seed == 0 || t.layout.outputs.is_empty() {
                return Err(err("expected a macro board for this puzzle"));
            }
            scores.push(guide::rank(p, &an, &guide::geometry(&t.layout, 0)));
        }
        Ok((guide::compact(p, &an), scores))
    }

    /// The native scheduler replays candidates before returning an improvement.
    fn retime_best(&self, py: Python<'_>, puzzle_id: &str, solution_json: &str) -> PyResult<Option<String>> {
        let p = self.inner.read().unwrap().puzzles.get(puzzle_id).cloned().ok_or_else(|| PyKeyError::new_err(puzzle_id.to_string()))?;
        let sol: Solution = serde_json::from_str(solution_json).map_err(err)?;
        Ok(py.allow_threads(|| om_core::solvers::foundry::retimed_full(&p, &sol)
            .map(|(s, score)| json!({"sum": score.sum, "solution": s}).to_string())))
    }

    /// Tasks whose episodes design their own layout, `per` seeds for each puzzle that has a recipe.
    fn add_design_tasks(&self, puzzle_ids: Vec<String>, per: u32, seed: u32) -> PyResult<Vec<String>> {
        let mut g = self.inner.write().unwrap();
        let mut names = vec![];
        for id in puzzle_ids {
            let p = g.puzzles.get(&id).cloned().ok_or_else(|| PyKeyError::new_err(id.clone()))?;
            if !om_core::solvers::pipeline::analysis(&p).supported { continue; }
            for k in 0..per {
                let name = format!("design:{id}:{}", seed + k);
                g.tasks.insert(name.clone(), Task::designed(&p.id, p.clone(), seed.wrapping_mul(7919).wrapping_add(k + 1)).map_err(err)?);
                names.push(name);
            }
        }
        Ok(names)
    }
    /// Macro tasks (docs/P3.md): one of Pipeline's layouts per seed, `per` seeds for each puzzle Pipeline can
    /// analyse; episodes pick construction moves and may run `limit` cycles. Named `macro:<puzzle>:<seed>`.
    #[pyo3(signature = (puzzle_ids, per, seed, threads, limit=30_000))]
    fn add_macro_tasks(&self, py: Python<'_>, puzzle_ids: Vec<String>, per: u32, seed: u32, threads: usize, limit: u32) -> PyResult<Vec<String>> {
        let jobs: Vec<(String, Puzzle, u32)> = {
            let g = self.inner.read().unwrap();
            puzzle_ids.iter().filter_map(|id| g.puzzles.get(id).map(|p| (id.clone(), p.clone()))).flat_map(|(id, p)| (0..per).map(move |k| (id.clone(), p.clone(), seed + k))).collect()
        };
        let made: Vec<(String, Arc<Task>)> = py.allow_threads(|| {
            let chunk = jobs.len().div_ceil(threads.max(1)).max(1);
            std::thread::scope(|s| {
                let hs: Vec<_> = jobs.chunks(chunk).map(|c| s.spawn(move || c.iter().filter_map(|(id, p, sd)| Task::macro_task(&p.id, p.clone(), *sd, limit).ok().map(|t| (format!("macro:{id}:{sd}"), t))).collect::<Vec<_>>())).collect();
                hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
            })
        });
        let mut g = self.inner.write().unwrap();
        let names = made.iter().map(|m| m.0.clone()).collect();
        for (n, t) in made { g.tasks.insert(n, t); }
        Ok(names)
    }
    /// Forget tasks no search needs any more.
    fn drop_tasks(&self, names: Vec<String>) {
        let mut g = self.inner.write().unwrap();
        for n in names { g.tasks.remove(&n); }
    }
    /// `make_layouts` for many puzzles on `threads` threads, the k-th with seed `seed + k`.
    #[pyo3(signature = (puzzle_ids, n, seed, threads, wide=0.0, competitive=false))]
    fn make_layouts_many(&self, py: Python<'_>, puzzle_ids: Vec<String>, n: usize, seed: u32, threads: usize, wide: f64, competitive: bool) -> PyResult<Vec<String>> {
        let ps: Vec<Puzzle> = {
            let g = self.inner.read().unwrap();
            puzzle_ids.iter().map(|id| g.puzzles.get(id).cloned().ok_or_else(|| PyKeyError::new_err(id.clone()))).collect::<PyResult<_>>()?
        };
        let next = std::sync::atomic::AtomicUsize::new(0);
        let made: Vec<Mutex<Vec<Arc<Task>>>> = ps.iter().map(|_| Mutex::new(vec![])).collect();
        py.allow_threads(|| std::thread::scope(|sc| {
            for _ in 0..threads.max(1) {
                sc.spawn(|| loop {
                    let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if k >= ps.len() { break; }
                    *made[k].lock().unwrap() = sample_layouts(&ps[k], n, seed + k as u32, wide, competitive);
                });
            }
        }));
        let mut g = self.inner.write().unwrap();
        Ok(puzzle_ids.iter().zip(made).flat_map(|(id, m)| add_layouts(&mut g, id, m.into_inner().unwrap())).collect())
    }
    /// Starting states of these tasks, for scoring layouts: (n, toks, pos, ntok) laid out as in `pending`.
    fn root_obs<'py>(&self, py: Python<'py>, names: Vec<String>, max_tok: usize, max_len: u32, threads: usize) -> PyResult<Bound<'py, pyo3::types::PyTuple>> {
        let ts: Vec<Arc<Task>> = {
            let g = self.inner.read().unwrap();
            names.iter().map(|n| g.tasks.get(n).cloned().ok_or_else(|| PyKeyError::new_err(n.clone()))).collect::<PyResult<_>>()?
        };
        let b = py.allow_threads(|| {
            let mut b = Batch::new(ts.len(), max_tok);
            let chunk = ts.len().div_ceil(threads.max(1)).max(1);
            let n_slots = om_core::rl::feat::N_SLOTS;
            std::thread::scope(|sc| {
                let parts = ts.chunks(chunk).zip(b.toks.chunks_mut(chunk * max_tok * n_slots)).zip(b.pos.chunks_mut(chunk * max_tok * 2)).zip(b.ntok.chunks_mut(chunk));
                for (((ts, toks), pos), ntok) in parts {
                    sc.spawn(move || for (i, t) in ts.iter().enumerate() {
                        let n = Env::new(t.clone(), max_len).observe(0, &mut toks[i * max_tok * n_slots..(i + 1) * max_tok * n_slots], &mut pos[i * max_tok * 2..(i + 1) * max_tok * 2], max_tok);
                        ntok[i] = n as i32;
                    });
                }
            });
            b
        });
        (ts.len(), PyBytes::new(py, &b.toks), PyBytes::new(py, bytes_of(&b.pos)), PyBytes::new(py, bytes_of(&b.ntok))).into_pyobject(py)
    }
    /// Run a classical solver on one puzzle for `ms`; its best solution as JSON {"sum", "solution"}, or None.
    /// `seeds` are working machines (JSON) for solvers that build on them.
    #[pyo3(signature = (puzzle_id, runner, ms, seed, seeds=None))]
    fn solve(&self, py: Python<'_>, puzzle_id: &str, runner: &str, ms: f64, seed: u32, seeds: Option<Vec<String>>) -> PyResult<Option<String>> {
        let p = self.inner.read().unwrap().puzzles.get(puzzle_id).cloned().ok_or_else(|| PyKeyError::new_err(puzzle_id.to_string()))?;
        let Some(mut s) = om_core::solvers::make_solver(runner, &p, seed) else { return Err(err(format!("unknown runner {runner}"))) };
        for x in seeds.unwrap_or_default() { s.seed(&serde_json::from_str(&x).map_err(err)?); }
        Ok(py.allow_threads(|| {
            let t0 = std::time::Instant::now();
            while t0.elapsed().as_secs_f64() * 1000.0 < ms { s.iterate(50.0); }
            s.base().best.as_ref().map(|b| json!({ "sum": b.score.sum, "how": b.how, "progress": s.progress(), "solution": b.sol }).to_string())
        }))
    }
    /// Descend from a working solution with the classical polisher until no neighbour improves Sum or `ms` runs out.
    /// Returns JSON {"sum", "evals", "improvements", "solution"}, or None when the solution does not work.
    #[pyo3(signature = (puzzle_id, solution_json, ms, guide=None, techniques=None, native=None))]
    fn polish(&self, py: Python<'_>, puzzle_id: &str, solution_json: &str, ms: f64, guide: Option<&str>, techniques: Option<&str>, native: Option<&TechniqueBook>) -> PyResult<Option<String>> {
        use om_core::solvers::orbit11::{Guide, Lab};
        use om_core::solvers::techniques::{Book, mine, transfer};
        if native.is_some() && techniques.is_some() {
            return Err(err("supply either a snapshot or a native technique book"));
        }
        let mut book: Option<Book> = techniques.map(serde_json::from_str).transpose().map_err(err)?;
        let prior: Guide = guide.map(serde_json::from_str).transpose().map_err(err)?.unwrap_or_default();
        let p = self.inner.read().unwrap().puzzles.get(puzzle_id).cloned().ok_or_else(|| PyKeyError::new_err(puzzle_id.to_string()))?;
        let sol: Solution = serde_json::from_str(solution_json).map_err(err)?;
        Ok(py.allow_threads(|| {
            let score = evaluate(&p, &sol, EvalOpts::stored()).score?;
            let an = om_core::analyze_cached(&p);
            let start = std::time::Instant::now();
            let budget = std::time::Duration::from_secs_f64(ms.max(0.) / 1000.);
            let end = start + budget;
            let mut joint = om_core::solvers::orbit6::Refinement::routed();
            let (mut sol, mut score) = (sol, score);
            let mut motion_trials = 0;
            let mut motion_gains = 0;
            {
                let mut guard = native.map(|n| n.inner.lock().unwrap());
                if let Some(b) = guard.as_deref_mut().or(book.as_mut()) {
                    let until = start + budget / 10;
                    let offset = (prior.samples as usize).wrapping_mul(2);
                    let mut context = Book::context_key(&p,Some((&sol,score.sum)));
                    for i in 0..8 {
                        if b.is_empty() { break; }
                        if std::time::Instant::now() >= until { break; }
                        let Some((x,key)) = b.propose(&p,context,offset.wrapping_add(i),sol.arms.len()>1) else { continue };
                        let trial = transfer(&p, &x, Some((&sol, score.sum)), until);
                        b.observe(&p,&x,key,&trial,until);
                        motion_trials += trial.checked;
                        if let Some((s, sc)) = trial.win {
                            b.credit(&x, &p, "trainer", Some(score.sum), sc.sum);
                            (sol, score) = (s, sc);
                            context=Book::context_key(&p,Some((&sol,score.sum)));
                            motion_gains += 1;
                        }
                    }
                    b.learn(mine(&p, &sol, "trainer"), false);
                }
            }
            while let Some(next) = joint.run(&p, &sol, score, start + budget / 5) {
                (sol, score) = next;
            }
            let mut gains = 0;
            if let Some(s) = om_core::solvers::orbit12::radial::board(&p) {
                if let Some(sc) = evaluate(&p, &s, EvalOpts::stored()).score.filter(|sc| sc.sum < score.sum) {
                    (sol, score) = (s, sc);
                    gains += 1;
                }
            }
            let mut stations = om_core::solvers::orbit10::Stations::new(&p);
            stations.repair(&p, &sol);
            while let Some((candidate, sc)) = stations.search(&p, start + budget / 4) {
                if sc.sum < score.sum {
                    (sol, score) = (candidate, sc);
                    gains += 1;
                }
            }
            let mut lines = om_core::solvers::orbit9::Lines::new(&p);
            while let Some(next) = lines.search(&p, Some((&sol, score.sum)), start + budget * 3 / 10) {
                (sol, score) = next;
                gains += 1;
            }
            let mut lab = Lab::with_guide(prior);
            let mut rng = om_core::geom::Rng::new(score.sum ^ lab.guide.samples as u32);
            let lab_end = start + budget / 2;
            while std::time::Instant::now() < lab_end {
                lab.observe(&p, &sol, score);
                let Some(next) = lab.search(&p, &mut rng, score.sum, lab_end) else { break };
                (sol, score) = next;
            }
            let mut explore = om_core::solvers::orbit12::explore::Explore::new(score.sum);
            let stop = start + budget * 3 / 5;
            if std::time::Instant::now() < stop {
                use om_core::solvers::{Best, evo::{Evo, EvoOpts}};
                let mut generator = Evo::new(&p, score.sum, EvoOpts::v2());
                while std::time::Instant::now() < stop {
                    let best = Best { sol: sol.clone(), score, at: 0., how: String::new() };
                    let Some(next) = explore.search(&p, &mut generator, Some(&best), stop) else { break };
                    (sol,score) = next;
                }
            }
            let mut po = om_core::solvers::evo::Polisher::new();
            po.reset(&p, &an, &sol, score);
            while !po.done && std::time::Instant::now() < end { po.run(&p, &an, end); }
            let (s, sc) = po.cur.as_ref()?;
            let motion_status = {
                let mut guard = native.map(|n| n.inner.lock().unwrap());
                if let Some(b) = guard.as_deref_mut().or(book.as_mut()) {
                    b.learn(mine(&p, s, "trainer"), false);
                }
                guard.as_deref().map(Book::training_status)
            };
            Some(json!({ "motion_status": motion_status, "techniques": book, "sum": sc.sum, "evals": motion_trials + po.evals + joint.tried + lines.trials() + stations.tried + lab.tried + explore.trials, "guide": lab.guide, "exploration_trials": explore.trials, "discovery_improvements": lab.gains + explore.gains, "production_improvements": gains, "improvements": motion_gains + po.improvements + joint.gains + gains + lab.gains + explore.gains, "joint_improvements": joint.gains, "solution": s }).to_string())
        }))
    }
    /// Foundry's exact retimer on a working solution: the shortest period that keeps every hex, glyph, input and output
    /// seeing its uses in the same order. Returns JSON {"skip"} or {"period_before", "ops", "edges", "candidates":
    /// [{"period", "sum" (null when the simulator rejects it), "solution"}]}.
    fn retime(&self, py: Python<'_>, puzzle_id: &str, solution_json: &str) -> PyResult<String> {
        let p = self.inner.read().unwrap().puzzles.get(puzzle_id).cloned().ok_or_else(|| PyKeyError::new_err(puzzle_id.to_string()))?;
        let sol: Solution = serde_json::from_str(solution_json).map_err(err)?;
        Ok(py.allow_threads(|| match om_core::solvers::foundry::retime::retime(&p, &sol, 20_000, 30_000) {
            Err(e) => json!({ "skip": e.name() }).to_string(),
            Ok(r) => {
                let c: Vec<_> = r.sols.iter().map(|(pp, s)| json!({ "period": pp, "sum": evaluate(&p, s, EvalOpts::stored()).score.map(|x| x.sum), "solution": s })).collect();
                json!({ "period_before": r.period0, "ops": r.ops, "edges": r.edges, "candidates": c }).to_string()
            }
        }))
    }
    /// Reachability of a task's layout: [inputs, outputs, bonder, unbonder, projection].
    fn task_reach(&self, name: &str) -> PyResult<Vec<bool>> {
        let g = self.inner.read().unwrap();
        let t = g.tasks.get(name).ok_or_else(|| PyKeyError::new_err(name.to_string()))?;
        Ok(om_core::solvers::layout::reachable_parts(&t.puzzle, &t.layout).to_vec())
    }
    /// Task names, optionally only those starting with `prefix`.
    #[pyo3(signature = (prefix=None))]
    fn task_names(&self, prefix: Option<&str>) -> Vec<String> {
        let g = self.inner.read().unwrap();
        let mut v: Vec<String> = g.tasks.keys().filter(|k| prefix.map_or(true, |p| k.starts_with(p))).cloned().collect();
        v.sort();
        v
    }
    fn task_json(&self, name: &str) -> PyResult<String> {
        let g = self.inner.read().unwrap();
        let t = g.tasks.get(name).ok_or_else(|| PyKeyError::new_err(name.to_string()))?;
        Ok(json!({ "puzzle": t.key, "arms": t.rt.arms.len(), "layout": t.layout }).to_string())
    }
    /// Fixed-budget layout labels. None is a search miss, never a proof of impossibility.
    fn probe_layouts(&self, py: Python<'_>, names: Vec<String>, budget: u64) -> PyResult<Vec<Option<u32>>> {
        let tasks = {
            let g = self.inner.read().unwrap();
            names.iter().map(|n| g.tasks.get(n).cloned().ok_or_else(|| PyKeyError::new_err(n.clone())))
                .collect::<PyResult<Vec<_>>>()?
        };
        if tasks.iter().any(|t| t.rt.arms.len() != 1) {
            return Err(err("layout probes require exactly one arm"));
        }
        Ok(py.allow_threads(|| tasks.iter().map(|task| {
            let mut sol = task.layout.clone();
            let (tape, _) = om_core::solvers::planner::plan_cycle(&task.puzzle, &sol, budget, 1.6, 32);
            sol.arms[0].tape = tape?;
            evaluate(&task.puzzle, &sol, EvalOpts::default()).score.map(|s| s.sum)
        }).collect()))
    }
    /// Evaluate a solution (JSON) on a puzzle; returns the result as JSON.
    fn evaluate(&self, puzzle_id: &str, solution_json: &str) -> PyResult<String> {
        let g = self.inner.read().unwrap();
        let p = g.puzzles.get(puzzle_id).ok_or_else(|| PyKeyError::new_err(puzzle_id.to_string()))?;
        let sol: Solution = serde_json::from_str(solution_json).map_err(err)?;
        Ok(serde_json::to_string(&evaluate(p, &sol, EvalOpts::stored())).unwrap())
    }
    /// The game's `.solution` file for a solution (for omsim verification or importing in the game).
    fn solution_file<'py>(&self, py: Python<'py>, puzzle_id: &str, solution_json: &str, name: &str) -> PyResult<Bound<'py, PyBytes>> {
        let g = self.inner.read().unwrap();
        let p = g.puzzles.get(puzzle_id).ok_or_else(|| PyKeyError::new_err(puzzle_id.to_string()))?;
        let sol: Solution = serde_json::from_str(solution_json).map_err(err)?;
        let score = evaluate(p, &sol, EvalOpts::stored()).score;
        Ok(PyBytes::new(py, &om_core::files::write_solution(p, &sol, name, score.as_ref())))
    }
}

#[pyclass(module = "om")]
struct Replay { inner: Mutex<om_core::rl::Replay> }

fn stats_json(r: &om_core::rl::Replay) -> String {
    let c = r.counts();
    json!({ "episodes": r.eps.len(), "decisions": r.decisions, "capacity": r.capacity,
            "produced": r.produced, "sampled": r.sampled,
            "by_source": { "leaderboard": c[0], "solver": c[1], "hindsight": c[2], "selfplay": c[3], "macro": c[4] },
            "added": { "leaderboard": r.added[0], "solver": r.added[1], "hindsight": r.added[2], "selfplay": r.added[3] } }).to_string()
}

#[pymethods]
impl Replay {
    #[new]
    fn new(capacity_decisions: usize) -> Self { Replay { inner: Mutex::new(om_core::rl::Replay::new(capacity_decisions)) } }
    fn __len__(&self) -> usize { self.inner.lock().unwrap().decisions }
    fn pattern_examples(&self, py: Python<'_>, ids: Vec<String>, limit: usize) -> Vec<Vec<f32>> {
        let allowed: std::collections::HashSet<_> = ids.into_iter().collect();
        let examples = {
            let replay = self.inner.lock().unwrap();
            let mut rows = vec![];
            for source in [SRC_LEADERBOARD, SRC_SOLVER] {
                let pool: Vec<_> = replay.eps.iter().filter(|ep| ep.source == source && ep.mrec.is_none()
                    && (ep.exec.last() == Some(&b'!') || ep.task.has_timing()) && allowed.contains(&ep.task.key)).collect();
                let n = pool.len().min(limit / 2);
                for i in 0..n { rows.push(Arc::clone(pool[i * pool.len() / n])); }
            }
            rows
        };
        py.allow_threads(|| examples.iter().filter_map(|ep| patterns::example(ep)).collect())
    }

    fn stats(&self) -> String { stats_json(&self.inner.lock().unwrap()) }
    /// Write the self-play episodes to `path`; the lock is held only to take them. Returns (episodes, decisions).
    fn save_selfplay(&self, py: Python<'_>, path: &str) -> PyResult<(usize, usize)> {
        let eps = self.inner.lock().unwrap().selfplay();
        let n = py.allow_threads(|| om_core::rl::data::save_episodes(&eps, std::path::Path::new(path))).map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok((eps.len(), n))
    }
    /// Write every episode to `path` (a store built for one purpose, such as the macro demonstrations).
    fn save_all(&self, py: Python<'_>, path: &str) -> PyResult<(usize, usize)> {
        let eps: Vec<Arc<Episode>> = self.inner.lock().unwrap().eps.iter().cloned().collect();
        let n = py.allow_threads(|| om_core::rl::data::save_episodes(&eps, std::path::Path::new(path))).map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok((eps.len(), n))
    }
    /// Add the episodes saved in `path`, keeping what is there. Returns (episodes, decisions).
    fn load_more(&self, py: Python<'_>, path: &str) -> PyResult<(usize, usize)> {
        let eps = py.allow_threads(|| om_core::rl::data::load_episodes(std::path::Path::new(path))).map_err(PyValueError::new_err)?;
        let mut r = self.inner.lock().unwrap();
        let (n, d) = (eps.len(), eps.iter().map(|e| e.exec.len()).sum());
        for e in eps { r.push(e); }
        Ok((n, d))
    }
    /// Replace the self-play episodes with those saved in `path`. Returns (episodes, decisions).
    fn load_selfplay(&self, py: Python<'_>, path: &str) -> PyResult<(usize, usize)> {
        let eps = py.allow_threads(|| om_core::rl::data::load_episodes(std::path::Path::new(path))).map_err(PyValueError::new_err)?;
        let mut r = self.inner.lock().unwrap();
        r.drop_source(om_core::rl::data::SRC_SELFPLAY);
        let (n, d) = (eps.len(), eps.iter().map(|e| e.exec.len()).sum());
        for e in eps { r.push(e); }
        Ok((n, d))
    }

    /// Demonstrations from a clone of the community leaderboard repository. Records of puzzles in
    /// `holdout` are skipped. The expert layouts become tasks named `lbdemo:<puzzle>:<n>`.
    fn add_leaderboard(&self, py: Python<'_>, lib: &Library, repo: &str, holdout: Vec<String>, max_len: u32, threads: usize) -> String {
        let puzzles: HashMap<String, Puzzle> = {
            let g = lib.inner.read().unwrap();
            g.by_file.iter().filter(|(_, id)| !holdout.contains(id)).filter_map(|(f, id)| g.puzzles.get(id).map(|p| (f.clone(), p.clone()))).collect()
        };
        let (eps, stats) = py.allow_threads(|| leaderboard_demos(std::path::Path::new(repo), &puzzles, max_len, threads));
        {
            let mut g = lib.inner.write().unwrap();
            let mut count: HashMap<String, usize> = HashMap::new();
            for e in &eps {
                let n = count.entry(e.task.key.clone()).or_default();
                g.tasks.insert(format!("lbdemo:{}:{}", e.task.key, n), e.task.clone());
                *n += 1;
            }
        }
        let mut r = self.inner.lock().unwrap();
        for e in eps { r.push(e); }
        serde_json::to_string(&stats).unwrap()
    }

    /// Hindsight demonstrations: random machines on generated puzzles (ids starting with `g`, not in
    /// `holdout`) relabelled with the molecule they make. Returns {"made", "tried"}.
    fn add_hindsight(&self, py: Python<'_>, lib: &Library, n: usize, seed: u32, threads: usize, max_len: u32, holdout: Vec<String>) -> String {
        let bases: Vec<Puzzle> = {
            let g = lib.inner.read().unwrap();
            let mut v: Vec<Puzzle> = g.puzzles.values().filter(|p| p.id.starts_with('g') && !holdout.contains(&p.id) && om_core::analyze_cached(p).supported).cloned().collect();
            v.sort_by(|a, b| a.id.cmp(&b.id));
            v
        };
        if bases.is_empty() { return json!({ "made": 0, "tried": 0 }).to_string(); }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let (made, tried) = py.allow_threads(|| {
            let out = Mutex::new((vec![], 0usize));
            std::thread::scope(|sc| {
                for _ in 0..threads.max(1) {
                    sc.spawn(|| loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= n * 12 || out.lock().unwrap().0.len() >= n { break; }
                        let s = seed.wrapping_add((i as u32).wrapping_mul(2654435761)).wrapping_add(1);
                        let base = &bases[(s as usize) % bases.len()];
                        let res = hindsight(base, s, 60).and_then(|(p, sol, _)| demo_from_solution(&p.id, &p, &sol, max_len, 0.0, SRC_HINDSIGHT).ok());
                        let mut g = out.lock().unwrap();
                        g.1 += 1;
                        if let Some(ep) = res { if g.0.len() < n { g.0.push(ep); } }
                    });
                }
            });
            let (v, t) = out.into_inner().unwrap();
            (v, t)
        });
        let k = made.len();
        let mut r = self.inner.lock().unwrap();
        for e in made { r.push(e); }
        json!({ "made": k, "tried": tried }).to_string()
    }

    /// Run a classical solver (`runner`, e.g. "hybrid@1") for `ms` per puzzle and keep its best
    /// solution as a demonstration (and as a task `solver:<puzzle>`). Returns per-puzzle Sums.
    fn add_solver_runs(&self, py: Python<'_>, lib: &Library, puzzle_ids: Vec<String>, runner: &str, ms: f64, threads: usize, max_len: u32) -> PyResult<String> {
        let ps: Vec<Puzzle> = { let g = lib.inner.read().unwrap(); puzzle_ids.iter().filter_map(|id| g.puzzles.get(id).cloned()).collect() };
        if !om_core::solvers::RUNNERS.iter().any(|r| r.0 == runner) && !["planner", "evolution", "hybrid", "nrpa"].contains(&runner) { return Err(err(format!("unknown runner {runner}"))); }
        let runner = runner.to_string();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let found: Vec<(Episode, u32)> = py.allow_threads(|| {
            let out = Mutex::new(vec![]);
            std::thread::scope(|sc| {
                for _ in 0..threads.max(1) {
                    sc.spawn(|| loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= ps.len() { break; }
                        let p = &ps[i];
                        let Some(mut s) = om_core::solvers::make_solver(&runner, p, i as u32 + 1) else { continue };
                        let t0 = std::time::Instant::now();
                        while t0.elapsed().as_secs_f64() * 1000.0 < ms { s.iterate(50.0); }
                        if let Some(b) = s.base().best.clone() {
                            if let Ok(ep) = demo_from_solution(&p.id, p, &b.sol, max_len, 0.5, SRC_SOLVER) { out.lock().unwrap().push((ep, b.score.sum)); }
                        }
                    });
                }
            });
            out.into_inner().unwrap()
        });
        let mut sums = serde_json::Map::new();
        {
            let mut g = lib.inner.write().unwrap();
            for (e, sum) in &found { g.tasks.insert(format!("solver:{}", e.task.key), e.task.clone()); sums.insert(e.task.key.clone(), json!(sum)); }
        }
        let mut r = self.inner.lock().unwrap();
        for (e, _) in found { r.push(e); }
        Ok(Value::Object(sums).to_string())
    }

    /// Best solutions saved by `opus-lab serve` (opus-lab-results.json) as solver demonstrations.
    fn add_results(&self, lib: &Library, path: &str, max_len: u32) -> PyResult<String> {
        let s = std::fs::read_to_string(path).map_err(err)?;
        let list: Vec<Value> = serde_json::from_str(&s).map_err(err)?;
        let (mut added, mut skipped) = (0, 0);
        let mut g = lib.inner.write().unwrap();
        let mut r = self.inner.lock().unwrap();
        for e in list {
            let pid = e["pid"].as_str().unwrap_or_default().to_string();
            let Some(p) = g.puzzles.get(&pid).cloned() else { skipped += 1; continue };
            let Ok(sol) = serde_json::from_value::<Solution>(e["best"]["sol"].clone()) else { skipped += 1; continue };
            match demo_from_solution(&p.id, &p, &sol, max_len, 0.5, SRC_SOLVER) {
                Ok(ep) => { g.tasks.insert(format!("result:{}:{}", pid, e["rid"].as_str().unwrap_or("?")), ep.task.clone()); r.push(ep); added += 1; }
                Err(_) => skipped += 1,
            }
        }
        Ok(json!({ "added": added, "skipped": skipped }).to_string())
    }

    /// Solutions from `oml.demos` (one JSON object per line: pid, rid, sum, solution) as solver
    /// demonstrations. Value target: rank by Sum among the puzzle's solutions, as for leaderboard
    /// records. Each layout becomes a task `solver:<puzzle>:<runner>`. Puzzles in `holdout` are skipped.
    /// Pipeline's builds on these macro tasks, as demonstrations of their moves (value 1). Returns JSON counts.
    fn add_macro_demos(&self, py: Python<'_>, lib: &Library, task_names: Vec<String>, threads: usize) -> PyResult<String> {
        let tasks: Vec<Arc<Task>> = { let g = lib.inner.read().unwrap(); task_names.iter().filter_map(|n| g.tasks.get(n).cloned()).collect() };
        let res: Vec<Result<Episode, String>> = py.allow_threads(|| {
            let chunk = tasks.len().div_ceil(threads.max(1)).max(1);
            std::thread::scope(|s| {
                let hs: Vec<_> = tasks.chunks(chunk).map(|c| s.spawn(move || c.iter().map(|t| om_core::rl::macros::macro_demo(t, t.macro_seed, 1.0, om_core::rl::data::SRC_SOLVER)).collect::<Vec<_>>())).collect();
                hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
            })
        });
        let mut why: std::collections::BTreeMap<String, usize> = Default::default();
        let (mut added, mut decisions) = (0, 0);
        let mut r = self.inner.lock().unwrap();
        for e in res {
            match e {
                Ok(ep) => { added += 1; decisions += ep.exec.len(); r.push(ep); }
                Err(e) => *why.entry(e.split(':').next().unwrap_or("").to_string()).or_default() += 1,
            }
        }
        Ok(json!({ "added": added, "decisions": decisions, "failed": why }).to_string())
    }
    fn add_solver_file(&self, lib: &Library, path: &str, holdout: Vec<String>, max_len: u32) -> PyResult<String> {
        let text = std::fs::read_to_string(path).map_err(err)?;
        let rows: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|r| r["sum"].is_number()).collect();
        let mut sums: HashMap<String, Vec<f64>> = HashMap::new();
        for r in &rows { if let (Some(p), Some(s)) = (r["pid"].as_str(), r["sum"].as_f64()) { sums.entry(p.to_string()).or_default().push(s); } }
        for v in sums.values_mut() { v.sort_by(|a, b| a.total_cmp(b)); }
        let (mut added, mut skipped, mut with_end) = (0, 0, 0);
        let mut g = lib.inner.write().unwrap();
        let mut replay = self.inner.lock().unwrap();
        for r in &rows {
            let (pid, rid, sum) = (r["pid"].as_str().unwrap_or_default(), r["rid"].as_str().unwrap_or("?"), r["sum"].as_f64().unwrap_or(0.0));
            let Some(p) = g.puzzles.get(pid).cloned() else { skipped += 1; continue };
            if holdout.iter().any(|h| h == pid) { skipped += 1; continue; }
            let Ok(sol) = serde_json::from_value::<Solution>(r["solution"].clone()) else { skipped += 1; continue };
            let v = &sums[pid];
            let value = if v.len() <= 1 { 1.0 } else { 1.0 - 1.5 * v.partition_point(|&x| x < sum) as f32 / (v.len() - 1) as f32 };
            match demo_from_solution(&p.id, &p, &sol, max_len, value, SRC_SOLVER) {
                Ok(ep) => {
                    g.tasks.insert(format!("solver:{pid}:{rid}"), ep.task.clone());
                    if ep.exec.last() == Some(&b'!') { with_end += 1; }
                    replay.push(ep); added += 1;
                }
                Err(_) => skipped += 1,
            }
        }
        Ok(json!({ "added": added, "skipped": skipped, "with_end": with_end, "puzzles": sums.len() }).to_string())
    }

    /// Turn a solved construction into an instruction demo only when its
    /// exact END action reproduces the reported Sum on the training layout.
    fn add_verified_program(&self, py: Python<'_>, lib: &Library, puzzle_id: &str,
                            solution_json: &str, expected: u32, max_len: u32) -> PyResult<bool> {
        let p = lib.inner.read().unwrap().puzzles.get(puzzle_id).cloned().ok_or_else(|| PyKeyError::new_err(puzzle_id.to_string()))?;
        let sol: Solution = serde_json::from_str(solution_json).map_err(err)?;
        Ok(py.allow_threads(|| {
            if !om_core::solvers::foundry::retime::permitted(&p, &sol) { return false; }
            let Ok(ep) = demo_from_solution(&p.id, &p, &sol, max_len, 1., SRC_SOLVER) else { return false; };
            if ep.exec.last() != Some(&b'!') { return false; }
            let mut env = replay_to(&ep, ep.exec.len() - 1);
            if env.done { return false; }
            env.step(END);
            if !env.outcome.is_some_and(|o| o.ok && o.sum == expected) { return false; }
            self.inner.lock().unwrap().push(ep);
            true
        }))
    }

    /// One solution (JSON) as a demonstration with the given value target and source
    /// (0 leaderboard, 1 solver, 2 hindsight, 3 self-play).
    fn add_solution(&self, lib: &Library, puzzle_id: &str, solution_json: &str, value: f32, source: u8, max_len: u32) -> PyResult<bool> {
        let p = lib.inner.read().unwrap().puzzles.get(puzzle_id).cloned().ok_or_else(|| PyKeyError::new_err(puzzle_id.to_string()))?;
        let sol: Solution = serde_json::from_str(solution_json).map_err(err)?;
        match demo_from_solution(&p.id, &p, &sol, max_len, value, source) {
            Ok(ep) => { self.inner.lock().unwrap().push(ep); Ok(true) }
            Err(_) => Ok(false),
        }
    }

    /// A training batch: (b, toks u8[b,T,S], pos i16[b,T,2], ntok i32[b], mask u8[b,A],
    /// policy f32[b,A], value f32[b], source u8[b]) as bytes.
    /// intents=True appends one handling label per row before any permutation.
    /// With bucket > 0, tokens and positions use per-bucket padding and the
    /// tuple ends with the packed-to-original row order as i32 bytes.
    #[pyo3(signature = (batch, max_tok, seed, augment=true, threads=4, source_weights=None, success_priority=0.0, bucket=0, intents=false))]
    fn sample<'py>(&self, py: Python<'py>, batch: usize, max_tok: usize, seed: u32, augment: bool, threads: usize, source_weights: Option<Vec<f32>>, success_priority: f64, bucket: usize, intents: bool) -> PyResult<Bound<'py, pyo3::types::PyTuple>> {
        let w = source_weights.map(|v| { let mut a = [1.0f32; N_KINDS]; for (i, x) in v.iter().take(N_KINDS).enumerate() { a[i] = *x; } a });
        let picks = self.inner.lock().unwrap().pick_mixed(batch, seed, augment, w, success_priority);
        let (b, order) = py.allow_threads(|| {
            let mut b = build_labelled_batch(&picks, max_tok, threads, intents);
            let order = (bucket > 0).then(|| pack_observations(&mut b, bucket, false));
            (b, order)
        });
        batch_tuple(py, &b, order, true)
    }
}

#[pyclass(module = "om")]
struct SelfPlay { inner: Mutex<om_core::rl::SelfPlay> }

#[pymethods]
impl SelfPlay {
    /// `tasks`: task names from the library. `one_pass`: evaluation mode (every task once, greedy).
    #[new]
    #[pyo3(signature = (lib, tasks, n_envs, sims=16, max_k=8, max_len=48, seed=1, threads=4, greedy=false, one_pass=false))]
    #[allow(clippy::too_many_arguments)]
    fn new(lib: &Library, tasks: Vec<String>, n_envs: usize, sims: u32, max_k: usize, max_len: u32, seed: u32, threads: usize, greedy: bool, one_pass: bool) -> PyResult<Self> {
        let g = lib.inner.read().unwrap();
        let ts: Vec<Arc<Task>> = tasks.iter().map(|n| g.tasks.get(n).cloned().ok_or_else(|| PyKeyError::new_err(n.clone()))).collect::<PyResult<_>>()?;
        let cfg = SearchCfg { sims, max_k, greedy, ..Default::default() };
        let sp = if one_pass { om_core::rl::SelfPlay::one_pass(ts, n_envs, cfg, max_len, threads) } else { om_core::rl::SelfPlay::new(ts, n_envs, cfg, max_len, seed, threads) };
        Ok(SelfPlay { inner: Mutex::new(sp) })
    }
    /// Run every search until it waits for the network; returns the number of waiting leaves.
    fn advance(&self, py: Python<'_>) -> usize { py.allow_threads(|| self.inner.lock().unwrap().advance()) }
    /// (n, toks, pos, ntok, mask) of the waiting leaves, as bytes.
    /// With bucket > 0, append the same permutation as packed Replay.sample.
    #[pyo3(signature = (max_tok, bucket=0))]
    fn pending<'py>(&self, py: Python<'py>, max_tok: usize, bucket: usize) -> PyResult<Bound<'py, pyo3::types::PyTuple>> {
        let (b, order) = py.allow_threads(|| {
            let g = self.inner.lock().unwrap();
            let mut b = Batch::new(g.pending_len(), max_tok);
            g.fill_pending(&mut b);
            drop(g);
            let order = (bucket > 0).then(|| pack_observations(&mut b, bucket, true));
            (b, order)
        });
        batch_tuple(py, &b, order, false)
    }
    /// Network answers for the pending leaves: logits f32[n, A] and values f32[n], as bytes.
    fn feed(&self, py: Python<'_>, logits: &[u8], values: &[u8]) {
        let (l, v) = (f32s(logits), f32s(values));
        py.allow_threads(|| self.inner.lock().unwrap().feed(&l, &v));
    }
    /// Finished episodes since the last call (JSON list); their decisions go into `replay` if given.
    #[pyo3(signature = (replay=None, keep_solutions=true))]
    fn drain(&self, replay: Option<&Replay>, keep_solutions: bool) -> String {
        let mut g = self.inner.lock().unwrap();
        if let Some(r) = replay {
            let mut r = r.inner.lock().unwrap();
            for e in g.episodes.drain(..) { r.push(e); }
        } else { g.episodes.clear(); }
        if keep_solutions {
            // Avoid materialising a second tree of JSON values for every decision.
            let json = serde_json::to_string(&g.finished).unwrap();
            g.finished.clear();
            return json;
        }
        let fin: Vec<Value> = g.finished.drain(..).map(|f| {
            let mut v = serde_json::to_value(&f).unwrap();
            if !keep_solutions { v["solution"] = Value::Null; }
            v
        }).collect();
        Value::Array(fin).to_string()
    }
    /// Put these library tasks in the given task positions. Attempts under way finish on their old
    /// layout, and a position must keep its puzzle: sampling weights belong to the position.
    fn replace_tasks(&self, lib: &Library, positions: Vec<usize>, names: Vec<String>) -> PyResult<()> {
        let g = lib.inner.read().unwrap();
        let mut s = self.inner.lock().unwrap();
        for (i, n) in positions.into_iter().zip(names) {
            s.tasks[i] = g.tasks.get(&n).cloned().ok_or_else(|| PyKeyError::new_err(n))?;
        }
        Ok(())
    }
    fn set_adaptive(&self, enabled: bool) { self.inner.lock().unwrap().cfg.adaptive = enabled; }
    fn set_threads(&self, threads: usize) { self.inner.lock().unwrap().threads = threads.max(1); }
    fn set_sims(&self, sims: u32) { self.inner.lock().unwrap().cfg.sims = sims.max(1); }
    /// Longest episode from now on, for new attempts.
    fn set_max_len(&self, max_len: u32) { self.inner.lock().unwrap().max_len = max_len.max(1); }
    fn set_alpha(&self, alpha: f32) { self.inner.lock().unwrap().alpha = alpha.clamp(0.0, 1.0); }
    fn set_objective(&self, w_cost: f32, w_cycles: f32, w_area: f32) { self.inner.lock().unwrap().cfg.obj = [w_cost, w_cycles, w_area]; }
    /// Task sampling weights (same order as the task list).
    fn set_weights(&self, w: Vec<f64>) -> PyResult<()> {
        let mut g = self.inner.lock().unwrap();
        if w.len() != g.tasks.len() { return Err(err("weights must match the task list")); }
        g.set_sampling_weights(w);
        Ok(())
    }
    fn relabelled(&self) -> u64 { self.inner.lock().unwrap().relabelled }
    fn stats(&self) -> String {
        let g = self.inner.lock().unwrap();
        let best: serde_json::Map<String, Value> = g.best.iter().map(|(k, (s, _))| (k.clone(), json!(s))).collect();
        json!({ "decisions": g.decisions, "leaf_evals": g.leaf_evals, "relabelled": g.relabelled, "active": g.active(), "slots": g.slots.len(), "best": best }).to_string()
    }
    /// Best solution found per puzzle: {puzzle: {"sum", "solution"}}.
    fn best_json(&self) -> String {
        let g = self.inner.lock().unwrap();
        let m: serde_json::Map<String, Value> = g.best.iter().map(|(k, (s, sol))| (k.clone(), json!({ "sum": s, "solution": sol }))).collect();
        Value::Object(m).to_string()
    }
}

/// Turn the teacher's direction token on or off in every observation of this process.
#[pyfunction]
fn set_teacher(on: bool) { om_core::rl::TEACHER.store(on, std::sync::atomic::Ordering::Relaxed); }

/// Sizes the network needs: actions, slots and their vocabularies.
#[pyfunction]
fn constants() -> String {
    json!({ "trainer_flow": 13, "runners": om_core::solvers::RUNNERS.iter().map(|r| r.0).collect::<Vec<_>>(), "n_act": N_ACT, "n_ins": N_INS, "actions": String::from_utf8(ACTIONS.to_vec()).unwrap(), "end": END,
            "n_slots": N_SLOTS, "slot_vocab": SLOT_VOCAB, "slot_names": SLOT_NAMES, "sources": SOURCE_NAMES }).to_string()
}

#[pymodule]
fn om(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<TechniqueBook>()?;
    m.add_class::<Library>()?;
    m.add_class::<Replay>()?;
    m.add_class::<SelfPlay>()?;
    m.add_function(wrap_pyfunction!(constants, m)?)?;
    m.add_function(wrap_pyfunction!(set_teacher, m)?)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
