//! opus-lab: local Opus Lab server.
//!
//!   opus-lab serve   [--port 8080] [--host 127.0.0.1] [--threads N] [--data opus-lab-results.json] [--race-config opus-lab-race.json]
//!   opus-lab bench   [--solver planner@3] [--ms 5000] [--set gen|lb|seed|rich] [--seed 7] [--limit N] [--threads N] [--stats] [--export DIR] [--demos FILE]
//!   opus-lab simbench
//!   opus-lab seeds   [--repo data/om-leaderboard] [--out data/record-seeds.json]
//!
//! `serve` runs every enabled solver over a worker pool sized to the cores this process may use and
//! serves the web UI; `bench` solves a puzzle set in parallel (one puzzle per core) and prints the
//! results; `simbench` measures raw simulator speed.

mod gpu;
mod pool;
mod seeds;
mod train;

use std::io::Write;
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use om_core::chem::Puzzle;
use om_core::solvers::{make_solver, RUNNERS};
use pool::*;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const INDEX_HTML: &str = include_str!("../../web/index.html");
const APP_JS: &str = include_str!("../../web/app.js");
const TRAIN_JS: &str = include_str!("../../web/train.js");
const ENGINE_JS: &str = include_str!("../../../src/engine.js");
const LEADERBOARD_JSON: &str = include_str!("../../../src/leaderboard.json");

struct App { pool: Arc<Pool>, meta: HashMap<String, serde_json::Value>, rate: Mutex<(Instant, u64, f64)>, training: Arc<train::Training>, hw: Arc<gpu::HwMon> }

fn arg(args: &[String], name: &str) -> Option<String> { args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned()) }

/// Leaderboard puzzles (embedded): id "lb:<id>", sorted by how long the Sum record has stood.
fn leaderboard() -> (Vec<Puzzle>, HashMap<String, serde_json::Value>) {
    let data: Vec<serde_json::Value> = serde_json::from_str(LEADERBOARD_JSON).unwrap_or_default();
    let mut out = vec![]; let mut meta = HashMap::new();
    for x in data {
        let id = x["id"].as_str().unwrap_or_default().to_string();
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(x["file"].as_str().unwrap_or_default()) else { continue };
        let Ok(mut p) = om_core::files::parse_puzzle(&bytes, &id) else { continue };
        p.id = format!("lb:{id}");
        p.name = x["name"].as_str().unwrap_or(&id).to_string();
        p.category = x["group"].as_str().map(String::from);
        meta.insert(p.id.clone(), serde_json::json!({ "date": x["date"], "record": x["record"], "group": x["group"] }));
        out.push(p);
    }
    (out, meta)
}

fn load_sets(pool: &Pool, seed_file: &std::path::Path) -> HashMap<String, serde_json::Value> {
    pool.add_puzzles("gen", om_core::gen::generate_puzzles(7, 24));
    let (lb, mut meta) = leaderboard();
    // every leaderboard puzzle a second time, started from the leaderboard's own machines
    let (seeded, machines) = seeds::load(seed_file, &lb);
    for p in &lb { if let Some(m) = meta.get(&p.id).cloned() { meta.insert(seeds::seed_id(&p.id), m); } }
    pool.add_puzzles("lb", lb);
    if !seeded.is_empty() { pool.add_puzzles("seed", seeded); *pool.seeds.write().unwrap() = machines; }
    meta
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("bench") => bench(&args),
        Some("simbench") => simbench(),
        Some("verify") => verify(&args),
        Some("seeds") => seeds::build(arg(&args, "--repo").unwrap_or_else(|| "data/om-leaderboard".into()).as_ref(), &leaderboard().0, arg(&args, "--out").unwrap_or_else(|| seeds::DEFAULT_PATH.into()).as_ref(), detected_cores()),
        Some("serve") | None => serve(&args).await,
        Some(x) => { eprintln!("unknown command {x}; use serve, bench, simbench, verify or seeds"); std::process::exit(2); }
    }
}

async fn serve(args: &[String]) {
    let threads: usize = arg(args, "--threads").and_then(|s| s.parse().ok()).unwrap_or(0);
    let data = arg(args, "--data").unwrap_or_else(|| "opus-lab-results.json".into());
    let race_cfg = arg(args, "--race-config").unwrap_or_else(|| "opus-lab-race.json".into());
    let pool = Pool::new(threads, Some(data.clone().into()), Some(race_cfg.into()));
    let meta = load_sets(&pool, arg(args, "--seeds").unwrap_or_else(|| seeds::DEFAULT_PATH.into()).as_ref());
    let restored = pool.load();
    pool.load_config();
    {
        let mut c = pool.config.write().unwrap();
        let ps = pool.puzzles.read().unwrap();
        let sets = pool.sets.read().unwrap();
        if !ps.contains_key(&c.focus) { c.focus = sets["lb"].iter().find(|id| om_core::analyze_cached(&ps[*id]).supported).cloned().unwrap_or_default(); }
    }
    pool.reschedule();
    pool.start_workers();
    let tdata = arg(args, "--training-data").unwrap_or_else(|| "opus-lab-training.json".into());
    let training = Arc::new(train::Training::new(Some(tdata.clone().into())));
    { let t = training.clone(); std::thread::spawn(move || loop { std::thread::sleep(std::time::Duration::from_secs(5)); t.save(); }); }
    let hw = gpu::HwMon::start();
    let app = Arc::new(App { pool: pool.clone(), meta, rate: Mutex::new((Instant::now(), 0, 0.0)), training: training.clone(), hw });
    let router = Router::new()
        .route("/", get(|| async { Html(INDEX_HTML) }))
        .route("/app.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], APP_JS) }))
        .route("/train.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], TRAIN_JS) }))
        .route("/api/train/state", get(api_train_state))
        .route("/api/train/summary", get(api_train_summary))
        .route("/api/train/metrics", get(api_train_metrics))
        .route("/api/train/control", post(api_train_control))
        .route("/api/train/report", post(api_train_report))
        .route("/engine.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], ENGINE_JS) }))
        .route("/api/info", get(api_info))
        .route("/api/puzzle", get(api_puzzle))
        .route("/api/state", get(api_state))
        .route("/api/techniques", get(api_techniques))
        .route("/api/techniques/insights", get(api_insights))
        .route("/insights.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], include_str!("../../web/insights.js")) }))
        .route("/api/control", post(api_control))
        .route("/api/import", post(api_import))
        .route("/api/results/add", post(api_results_add))
        .route("/api/solution", get(api_solution))
        .route("/api/train/solution", get(api_train_solution))
        .with_state(app);
    let host = arg(args, "--host").unwrap_or_else(|| "127.0.0.1".into());
    let port = arg(args, "--port").unwrap_or_else(|| "8080".into());
    let addr = format!("{host}:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap_or_else(|e| { eprintln!("cannot listen on {addr}: {e}"); std::process::exit(1) });
    println!("opus-lab: {} cores detected, {} worker threads, {} saved results restored from {data}", pool.cores, pool.threads_in_use(), restored);
    println!("open http://{addr}");
    let p2 = pool.clone();
    let t2 = training.clone();
    axum::serve(listener, router.into_make_service_with_connect_info::<std::net::SocketAddr>()).with_graceful_shutdown(async move { let _ = tokio::signal::ctrl_c().await; p2.stop(); t2.mark(); t2.save(); println!("saved; bye"); }).await.unwrap();
}

// ---------------------------------------------------------------- API
fn summary(p: &Puzzle, meta: Option<&serde_json::Value>) -> serde_json::Value {
    let an = om_core::solvers::pipeline::analysis(p);
    let needs: Vec<&str> = om_core::chem::ALL_GLYPHS.iter().filter(|g| an.need(**g)).map(|g| g.label()).collect();
    serde_json::json!({ "id": p.id, "name": p.name, "category": p.category, "supported": an.supported, "reason": an.reason, "needs": needs, "outputs": 6 * p.output_scale.max(1), "lb": meta })
}
async fn api_info(State(app): State<Arc<App>>) -> Json<serde_json::Value> {
    let pool = &app.pool;
    let ps = pool.puzzles.read().unwrap();
    let sets = pool.sets.read().unwrap();
    let sets_json: serde_json::Map<String, serde_json::Value> = sets.iter().map(|(k, ids)| (k.clone(), serde_json::Value::Array(ids.iter().filter_map(|id| ps.get(id)).map(|p| summary(p, app.meta.get(&p.id))).collect()))).collect();
    Json(serde_json::json!({
        "cores": pool.cores, "maxThreads": pool.max_threads,
        "runners": RUNNERS.iter().map(|(id, d)| serde_json::json!({ "id": id, "desc": d, "family": family(id), "version": version(id) })).collect::<Vec<_>>(),
        "sets": sets_json,
    }))
}
#[derive(Deserialize)] struct IdQ { id: String }
async fn api_puzzle(State(app): State<Arc<App>>, Query(q): Query<IdQ>) -> Response {
    match app.pool.puzzles.read().unwrap().get(&q.id) { Some(p) => Json(p.as_ref().clone()).into_response(), None => StatusCode::NOT_FOUND.into_response() }
}
#[derive(Deserialize)] struct StateQ { pid: Option<String> }
async fn api_insights(State(app): State<Arc<App>>) -> Json<serde_json::Value> {
    let race = app.pool.techniques.lock().unwrap().clone();
    let race = race.insights();
    let st = app.training.state.lock().unwrap();
    let training = st.insights.as_ref().filter(|(id,_)| Some(id)==st.active.as_ref()).map(|(_,v)|v);
    Json(serde_json::json!({"race":race, "training":training, "run":st.active}))
}
async fn api_techniques(State(app): State<Arc<App>>) -> Json<serde_json::Value> {
    let snapshot = app.pool.techniques.lock().unwrap().clone();
    Json(snapshot.summary())
}

async fn api_state(State(app): State<Arc<App>>, Query(q): Query<StateQ>) -> Json<serde_json::Value> {
    let pool = &app.pool;
    let cfg = pool.config.read().unwrap().clone();
    let pid = q.pid.unwrap_or(cfg.focus.clone());
    let total = pool.evals_total.load(std::sync::atomic::Ordering::Relaxed);
    let rate = { let mut r = app.rate.lock().unwrap(); let dt = r.0.elapsed().as_secs_f64(); if dt > 1.0 { r.2 = (total - r.1) as f64 / dt; *r = (Instant::now(), total, r.2); } r.2 };
    let res = pool.results.lock().unwrap();
    let mut runners = serde_json::Map::new();
    for (rid, _) in RUNNERS {
        if let Some(r) = res.get(&(rid.to_string(), pid.clone())) {
            runners.insert(rid.to_string(), serde_json::json!({ "best": r.best, "history": r.history, "stats": r.stats(), "elapsed": r.elapsed(), "replicas": r.replicas.len() }));
        }
    }
    let mut list = serde_json::Map::new();
    for ((rid, p), r) in res.iter() { if let Some(b) = &r.best { list.entry(p.clone()).or_insert_with(|| serde_json::json!({})).as_object_mut().unwrap().insert(rid.clone(), b.score.sum.into()); } }
    let uptime = pool.started.elapsed().as_secs_f64();
    let busy = pool.busy_ns.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e9;
    let (revision, trials) = { let book = pool.techniques.lock().unwrap(); (book.revision(),book.trials) };
    Json(serde_json::json!({ "localTraining":pool.local_training(), "motionRevision": revision, "motionTrials": trials, "config": cfg, "pid": pid, "cores": pool.cores, "threadsInUse": pool.threads_in_use(), "evalsPerSec": rate, "evalsTotal": total, "uptime": uptime, "busySeconds": busy, "runners": runners, "list": list, "saved": res.values().filter(|r| r.best.is_some()).count() }))
}
#[derive(Deserialize)]
struct Control {
    running: Option<bool>, mode: Option<Mode>, focus: Option<String>, threads: Option<usize>, enabled: Option<HashMap<String, bool>>,
    /// a family name to compare its versions, `null` to go back to the full race, absent to leave as is
    #[serde(default = "absent")] compare: serde_json::Value,
    set: Option<String>, slice_ms: Option<f64>, forget: Option<bool>,
}
fn absent() -> serde_json::Value { serde_json::Value::Bool(false) }
async fn api_control(State(app): State<Arc<App>>, Json(c): Json<Control>) -> Json<serde_json::Value> {
    let pool = &app.pool;
    {
        let mut cfg = pool.config.write().unwrap();
        if let Some(v) = c.running { cfg.running = v; }
        if let Some(v) = c.mode { cfg.mode = v; }
        if let Some(v) = c.focus { cfg.focus = v; }
        if let Some(v) = c.threads { cfg.threads = v.min(pool.max_threads); }
        if let Some(v) = c.set { cfg.set = v; }
        if let Some(v) = c.slice_ms { cfg.slice_ms = v.clamp(5.0, 2000.0); }
        if let Some(e) = c.enabled { for (k, v) in e { cfg.enabled.insert(k, v); } }
        let cmp = match &c.compare { serde_json::Value::String(f) => Some(Some(f.clone())), serde_json::Value::Null => Some(None), _ => None };
        if let Some(cmp) = cmp {
            match cmp {
                Some(fam) => { // compare: newest and previous version on, the rest of the family off
                    let l = family_lineup(&fam);
                    for (i, r) in l.iter().enumerate() { cfg.enabled.insert(r.clone(), i < 2); }
                    cfg.lineup = l; cfg.compare = Some(fam);
                }
                None => { cfg.lineup = default_lineup(); cfg.compare = None; for r in cfg.lineup.clone() { cfg.enabled.insert(r, true); } }
            }
        }
    }
    pool.save_config();
    if c.forget == Some(true) { pool.forget(); } else { pool.reschedule(); }
    Json(serde_json::json!({ "ok": true }))
}
#[derive(Deserialize)] struct ImportQ { name: String, data: String }
async fn api_import(State(app): State<Arc<App>>, Json(q): Json<ImportQ>) -> Response {
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(q.data) else { return (StatusCode::BAD_REQUEST, "bad base64").into_response() };
    let file_id = q.name.trim_end_matches(".puzzle").to_string();
    match om_core::files::parse_puzzle(&bytes, &file_id) {
        Ok(mut p) => { if p.name.is_empty() { p.name = file_id.clone(); } let id = p.id.clone(); app.pool.add_puzzles("imported", vec![p]); Json(serde_json::json!({ "id": id })).into_response() }
        Err(e) => (StatusCode::BAD_REQUEST, e).into_response(),
    }
}
#[derive(Deserialize)] struct AddResultQ { rid: String, pid: String, solution: om_core::Solution, ms: f64, how: String }
async fn api_results_add(State(app): State<Arc<App>>, Json(q): Json<AddResultQ>) -> Response {
    match app.pool.add_result(&q.rid, &q.pid, q.solution, q.ms, &q.how) {
        Ok(kept) => Json(serde_json::json!({ "kept": kept })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e).into_response(),
    }
}
#[derive(Deserialize)] struct SolQ { rid: String, pid: String }
#[derive(Deserialize)] struct TestSolQ { run: String, test: String, pid: String }
async fn api_train_solution(State(app): State<Arc<App>>, Query(q): Query<TestSolQ>) -> Response {
    let Some((sol, sum)) = app.training.test_solution(&q.run, &q.test, &q.pid) else { return StatusCode::NOT_FOUND.into_response() };
    let Ok(sol) = serde_json::from_value::<om_core::Solution>(sol) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(p) = app.pool.puzzles.read().unwrap().get(&q.pid).cloned() else { return StatusCode::NOT_FOUND.into_response() };
    let score = om_core::evaluate(&p, &sol, om_core::EvalOpts::stored()).score;
    let bytes = om_core::files::write_solution(&p, &sol, &format!("Opus Lab neural {sum}"), score.as_ref());
    let fname = format!("{}-neural-{}.solution", p.file_id.clone().unwrap_or_else(|| "puzzle".into()), sum);
    ([(header::CONTENT_TYPE, "application/octet-stream".to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{fname}\""))], bytes).into_response()
}
async fn api_solution(State(app): State<Arc<App>>, Query(q): Query<SolQ>) -> Response {
    let pool = &app.pool;
    let best = pool.results.lock().unwrap().get(&(q.rid.clone(), q.pid.clone())).and_then(|r| r.best.clone());
    let p = pool.puzzles.read().unwrap().get(&q.pid).cloned();
    match (best, p) {
        (Some(b), Some(p)) => {
            let bytes = om_core::files::write_solution(&p, &b.sol, &format!("Opus Lab {}", b.score.sum), Some(&b.score));
            let fname = format!("{}-{}.solution", p.file_id.clone().unwrap_or_else(|| "puzzle".into()), b.score.sum);
            ([(header::CONTENT_TYPE, "application/octet-stream".to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{fname}\""))], bytes).into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

// ---------------------------------------------------------------- training
async fn api_train_state(State(app): State<Arc<App>>) -> Json<serde_json::Value> {
    let (gpus, sys) = app.hw.view();
    let mut v = app.training.view(gpus);
    v["system"] = sys;
    v["cores"] = app.pool.cores.into();
    Json(v)
}
#[derive(Deserialize)] struct SummaryQ { run: Option<String>, log: Option<usize> }
async fn api_train_summary(State(app): State<Arc<App>>, Query(q): Query<SummaryQ>) -> Response {
    let (gpus, _) = app.hw.view();
    match app.training.summary(q.run.as_deref(), q.log.unwrap_or(20), gpus) { Some(v) => Json(v).into_response(), None => (StatusCode::NOT_FOUND, "no such run").into_response() }
}
#[derive(Deserialize)] struct MetricsQ { run: Option<String>, keys: Option<String>, points: Option<usize> }
async fn api_train_metrics(State(app): State<Arc<App>>, Query(q): Query<MetricsQ>) -> Response {
    match app.training.series(q.run.as_deref(), q.keys.as_deref(), q.points.unwrap_or(40)) { Some(v) => Json(v).into_response(), None => (StatusCode::NOT_FOUND, "no such run").into_response() }
}
async fn api_train_control(State(app): State<Arc<App>>, Json(a): Json<serde_json::Value>) -> Response {
    match app.training.control(&a) { Ok(()) => Json(serde_json::json!({ "ok": true })).into_response(), Err(e) => (StatusCode::BAD_REQUEST, e).into_response() }
}
async fn api_train_report(State(app): State<Arc<App>>, axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>, Json(r): Json<serde_json::Value>) -> Json<serde_json::Value> {
    let mut reply = app.training.report(&r);
    if peer.ip().is_loopback() {
        app.pool.trainer_heartbeat(r["status"] == "running");
        let running = app.pool.config.read().unwrap().running;
        if reply.is_object() {
            reply["raceWorkers"] = serde_json::json!(if running {app.pool.threads_in_use()} else {0});
        }
    }
    Json(reply)
}

// ---------------------------------------------------------------- CLI benchmarks
fn bench(args: &[String]) {
    let solver = arg(args, "--solver").unwrap_or_else(|| "planner@3".into());
    let ms: f64 = arg(args, "--ms").and_then(|s| s.parse().ok()).unwrap_or(5000.0);
    let set = arg(args, "--set").unwrap_or_else(|| "gen".into());
    let seed: u32 = arg(args, "--seed").and_then(|s| s.parse().ok()).unwrap_or(7);
    let limit: usize = arg(args, "--limit").and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    let threads: usize = arg(args, "--threads").and_then(|s| s.parse().ok()).unwrap_or_else(detected_cores);
    let stats = args.iter().any(|a| a == "--stats");
    let export = arg(args, "--export");
    let demos = arg(args, "--demos").map(|f| Mutex::new(std::fs::File::create(f).unwrap()));
    let seeded = if set == "seed" { seeds::load(arg(args, "--seeds").unwrap_or_else(|| seeds::DEFAULT_PATH.into()).as_ref(), &leaderboard().0) } else { Default::default() };
    if set == "seed" && seeded.0.is_empty() { eprintln!("no seed file: run `opus-lab seeds` first"); std::process::exit(2); }
    let puzzles: Vec<Puzzle> = if set == "rich" { om_core::gen::generate_rich(seed, limit.min(100_000)) } else if set == "lb" { let ids = arg(args, "--ids"); leaderboard().0.into_iter().filter(|p| ids.as_ref().map_or(om_core::analyze_cached(p).supported, |x| x.split(',').any(|i| i == p.id))).take(limit).collect() } else if set == "seed" { let ids = arg(args, "--ids"); seeded.0.iter().filter(|p| ids.as_ref().map_or(true, |x| x.split(',').any(|i| i == p.id))).take(limit).cloned().collect() } else { om_core::gen::generate_puzzles(seed, 24).into_iter().take(limit).collect() };
    if make_solver(&solver, &puzzles[0], 1).is_none() { eprintln!("unknown solver {solver}"); std::process::exit(2); }
    println!("bench: {solver}, {} puzzles, {ms} ms each, {threads} threads ({} cores detected)", puzzles.len(), detected_cores());
    let t0 = Instant::now();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, String)>> = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= puzzles.len() { break; }
                let p = &puzzles[i];
                let mut sv = make_solver(&solver, p, 12345).unwrap();
                for m in seeded.1.get(&p.id).into_iter().flatten() { sv.seed(m); }
                let st = Instant::now();
                while (st.elapsed().as_secs_f64() * 1000.0) < ms { sv.iterate(50.0); }
                let mut line = match &sv.base().best {
                    Some(b) => format!("{:<28} sum {:>4} (g{} c{} a{} i{})  evals {}", p.name, b.score.sum, b.score.cost, b.score.cycles, b.score.area, b.score.instr, sv.base().evals),
                    None => format!("{:<28} unsolved  evals {}", p.name, sv.base().evals),
                };
                if stats { line += &format!("  {}", sv.progress()); }
                if let (Some(f), Some(b)) = (&demos, &sv.base().best) {
                    let row = serde_json::json!({ "pid": p.id, "rid": solver, "solution": b.sol, "sum": b.score.sum });
                    let mut f = f.lock().unwrap();
                    let _ = writeln!(f, "{row}");
                }
                if let (Some(dir), Some(b)) = (&export, &sv.base().best) {
                    let bytes = om_core::files::write_solution(p, &b.sol, "export", Some(&b.score));
                    let _ = std::fs::write(format!("{dir}/{}.solution", p.file_id.as_deref().unwrap_or(&p.id)), bytes);
                    if set == "rich" { let _ = std::fs::write(format!("{dir}/{}.puzzle", p.file_id.as_deref().unwrap_or(&p.id)), om_core::files::write_puzzle(p)); }
                }
                results.lock().unwrap().push((i, line));
            });
        }
    });
    let mut r = results.into_inner().unwrap(); r.sort();
    let solved = r.iter().filter(|x| x.1.contains(" sum ")).count();
    for (_, l) in &r { println!("{l}"); }
    println!("{solver} solved {solved} / {} in {:.1} s wall", r.len(), t0.elapsed().as_secs_f64());
}

/// Run every leaderboard record (om-leaderboard repo) through the simulator and compare with the
/// recorded cycles / cost / area. `--repo PATH [--limit N] [--json out.json]`
fn verify(args: &[String]) {
    let repo = std::path::PathBuf::from(arg(args, "--repo").unwrap_or_else(|| "om-leaderboard".into()));
    let limit: usize = arg(args, "--limit").and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    let (lb, _) = leaderboard();
    let by_file: HashMap<String, Puzzle> = lb.into_iter().filter_map(|p| p.file_id.clone().map(|f| (f, p))).collect();
    let mut files = vec![];
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) { if let Ok(rd) = std::fs::read_dir(d) { for e in rd.flatten() { let p = e.path(); if p.is_dir() { walk(&p, out); } else if p.extension().map_or(false, |x| x == "json") { out.push(p); } } } }
    walk(&repo, &mut files);
    if let Some(o) = arg(args, "--only") { files.retain(|f| f.to_string_lossy().contains(&o)); }
    let trace = args.iter().any(|a| a == "--trace");
    let max_examples = if args.iter().any(|a| a == "--all") { usize::MAX } else { 12 };
    files.sort(); files.truncate(limit);
    println!("verify: {} records under {}", files.len(), repo.display());
    #[derive(Default)] struct Tally { total: usize, skipped: BTreeMap<String, usize>, exact: usize, cyc_cost_ok_area_off: usize, mismatch: usize, failed: BTreeMap<String, usize>, area_diff: Vec<i64>, examples: Vec<String> }
    use std::collections::BTreeMap;
    let tally = Mutex::new(Tally::default());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..detected_cores() {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= files.len() { break; }
                let rec: serde_json::Value = match std::fs::read_to_string(&files[i]).ok().and_then(|s| serde_json::from_str(&s).ok()) { Some(v) => v, None => continue };
                let skip = |why: &str| { let mut t = tally.lock().unwrap(); t.total += 1; *t.skipped.entry(why.to_string()).or_default() += 1; };
                let sc = &rec["score"];
                if sc["overlap"].as_bool() == Some(true) { skip("overlap category"); continue; }
                let Some(cycles) = sc["cycles"].as_u64() else { skip("no cycles (production/polymer)"); continue };
                let Some(dp) = rec["dataPath"].as_str() else { skip("no solution"); continue };
                let Ok(bytes) = std::fs::read(repo.join(dp)) else { skip("solution file missing"); continue };
                let sf = match om_core::files::parse_solution(&bytes) { Ok(s) => s, Err(e) => { skip(&format!("parse: {e}")); continue } };
                let Some(p) = by_file.get(&sf.puzzle) else { skip("puzzle not in Sum set"); continue };
                let polymer = p.products.iter().any(|m| m.atoms.iter().any(|a| a.el == om_core::chem::REPEAT));
                if p.production || (p.unsupported_feature.is_some() && !polymer) { skip("puzzle not simulated"); continue; }
                let (sol, _instr) = match om_core::files::to_solution(p, &sf) { Ok(x) => x, Err(e) => { skip(&format!("convert: {e}")); continue } };
                if trace {
                    for part in &sf.parts { println!("part {} ({},{}) size {} rot {} instr {:?}", part.name, part.u, part.v, part.size, part.rot, part.instr.iter().map(|(i, c)| format!("{}{}", i, *c as char)).collect::<Vec<_>>()); }
                    for a in &sol.arms { println!("sol arm {:?} start {} tape {:?}", a.kind, a.start, a.tape); }
                    let rt = om_core::sim::compile(p, &sol, Default::default()).unwrap();
                    for a in &rt.arms { println!("arm {:?} at ({},{}) rot {} len {} start {} tape {}", a.kind, a.u, a.v, a.rot, a.len, a.start, String::from_utf8_lossy(&a.tape)); }
                    let mut st = om_core::sim::State::new(&rt, true, false);
                    while st.err.is_none() && !st.done && st.cycle < cycles as u32 + 5 {
                        let atoms: Vec<String> = st.alive_atoms().map(|(_, a)| format!("{}:({},{}):{}", a.el, a.u, a.v, a.b)).collect();
                        let arms: Vec<String> = st.arms.iter().map(|a| format!("({},{})r{}l{}{}{:?}", a.u, a.v, a.rot, a.len, if a.grabbing { "G" } else { "" }, a.held.iter().filter(|&&h| h != u32::MAX).collect::<Vec<_>>())).collect();
                        println!("c{} arms {} atoms {}", st.cycle, arms.join(" "), atoms.join(" "));
                        st.step(&rt, None);
                    }
                    println!("end: cycle {} err {:?} at {:?} outputs {:?}", st.cycle, st.err, st.err_at, st.out_count);
                }
                let r = om_core::evaluate(p, &sol, om_core::EvalOpts { max_cycles: cycles as u32 + 5, ..Default::default() });
                let mut t = tally.lock().unwrap();
                t.total += 1;
                match r.score {
                    Some(s) => {
                        let (c_ok, g_ok) = (s.cycles as u64 == cycles, s.cost as u64 == sc["cost"].as_u64().unwrap_or(0));
                        let a_rec = sc["area"].as_i64().unwrap_or(0);
                        if c_ok && g_ok && s.area as i64 == a_rec { t.exact += 1; }
                        else if c_ok && g_ok { t.cyc_cost_ok_area_off += 1; t.area_diff.push(s.area as i64 - a_rec); }
                        else {
                            t.mismatch += 1;
                            if t.examples.len() < max_examples { t.examples.push(format!("{} {}: ours {}c {}g {}a, record {}c {}g {}a", sf.puzzle, dp, s.cycles, s.cost, s.area, cycles, sc["cost"], a_rec)); }
                        }
                    }
                    None => {
                        let e = r.err.unwrap_or_default();
                        *t.failed.entry(e.clone()).or_default() += 1;
                        if t.examples.len() < max_examples { t.examples.push(format!("{} {}: FAILED at cycle {}: {}", sf.puzzle, dp, r.cycles, e)); }
                    }
                }
            });
        }
    });
    let t = tally.into_inner().unwrap();
    let simulated = t.exact + t.cyc_cost_ok_area_off + t.mismatch + t.failed.values().sum::<usize>();
    println!("records: {} · simulated: {} · skipped: {}", t.total, simulated, t.total - simulated);
    for (k, v) in &t.skipped { println!("  skipped {v:>6}  {k}"); }
    let pc = |x: usize| 100.0 * x as f64 / simulated.max(1) as f64;
    println!("exact (cycles, cost and area):        {:>6}  {:.1}%", t.exact, pc(t.exact));
    println!("cycles and cost exact, area differs:  {:>6}  {:.1}%", t.cyc_cost_ok_area_off, pc(t.cyc_cost_ok_area_off));
    println!("cycles or cost differ:                {:>6}  {:.1}%", t.mismatch, pc(t.mismatch));
    let nf: usize = t.failed.values().sum();
    println!("fails in our simulator:               {:>6}  {:.1}%", nf, pc(nf));
    let mut fails: Vec<_> = t.failed.iter().collect(); fails.sort_by_key(|x| std::cmp::Reverse(*x.1));
    for (k, v) in fails.iter().take(8) { println!("  {v:>6}  {k}"); }
    if !t.area_diff.is_empty() {
        let mut d = t.area_diff.clone(); d.sort();
        println!("area difference when off: median {:+}, min {:+}, max {:+}", d[d.len() / 2], d[0], d[d.len() - 1]);
    }
    for e in &t.examples { println!("  e.g. {e}"); }
}

/// Raw simulator throughput: full evaluations per second of planner-found solutions, 1 thread vs all.
fn simbench() {
    let puzzles = om_core::gen::generate_puzzles(7, 24);
    let mut sols = vec![];
    for p in puzzles.iter().take(14) {
        let mut sv = make_solver("planner@2", p, 1).unwrap();
        let st = Instant::now();
        while sv.base().best.is_none() && st.elapsed().as_secs_f64() < 3.0 { sv.iterate(50.0); }
        if let Some(b) = &sv.base().best { sols.push((p.clone(), b.sol.clone())); }
    }
    println!("simbench: {} solved puzzles as workload", sols.len());
    let run = |n: usize| { let mut c = 0u64; for _ in 0..n { for (p, s) in &sols { let r = om_core::evaluate(p, s, Default::default()); c += r.cycles as u64; } } c };
    let t = Instant::now(); let cycles = run(20); let dt = t.elapsed().as_secs_f64();
    let evals = 20 * sols.len();
    println!("1 thread : {:>9.0} evaluations/s, {:>10.0} simulated cycles/s", evals as f64 / dt, cycles as f64 / dt);
    let threads = detected_cores();
    let t = Instant::now();
    std::thread::scope(|s| { for _ in 0..threads { s.spawn(|| run(20)); } });
    let dt = t.elapsed().as_secs_f64();
    println!("{threads} threads: {:>9.0} evaluations/s, {:>10.0} simulated cycles/s", (evals * threads) as f64 / dt, (cycles as usize * threads) as f64 / dt);
}
