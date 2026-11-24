//! Leaderboard machines as seeds. `opus-lab seeds` reads the leaderboard repository once and keeps, per puzzle, the
//! lowest-Sum machines our simulator reproduces. The server and `bench --set seed` then offer every puzzle a second
//! time as `seed:<id>`, where each runner starts from those machines. The plain `lb:<id>` puzzles never see them.

use om_core::chem::Puzzle;
use om_core::{evaluate, EvalOpts, Solution};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub const DEFAULT_PATH: &str = "data/record-seeds.json";
/// Machines kept per puzzle.
const KEEP: usize = 6;

fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(d) { for e in rd.flatten() { let p = e.path(); if p.is_dir() { walk(&p, out); } else if p.extension().map_or(false, |x| x == "json") { out.push(p); } } }
}

/// Build the seed file. `lb` are the leaderboard puzzles with ids `lb:<id>`; the file is keyed by `<id>`.
pub fn build(repo: &std::path::Path, lb: &[Puzzle], out: &std::path::Path, threads: usize) {
    let by_file: HashMap<String, usize> = lb.iter().enumerate().filter_map(|(i, p)| p.file_id.clone().map(|f| (f, i))).collect();
    let mut files = vec![];
    walk(repo, &mut files);
    files.sort();
    let found: Vec<Mutex<Vec<(u32, (u32, u32, u32), Solution)>>> = lb.iter().map(|_| Mutex::new(vec![])).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| for _ in 0..threads.max(1) { s.spawn(|| loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some(f) = files.get(i) else { break };
        let Some(rec) = std::fs::read_to_string(f).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) else { continue };
        // overlap machines are not legal for Sum; records without cycles never finish in the simulator
        if rec["score"]["overlap"].as_bool() == Some(true) || rec["score"]["cycles"].as_u64().is_none() { continue; }
        let Some(bytes) = rec["dataPath"].as_str().and_then(|dp| std::fs::read(repo.join(dp)).ok()) else { continue };
        let Ok(sf) = om_core::files::parse_solution(&bytes) else { continue };
        let Some(&pi) = by_file.get(&sf.puzzle) else { continue };
        let Ok((sol, _)) = om_core::files::to_solution(&lb[pi], &sf) else { continue };
        let Some(sc) = evaluate(&lb[pi], &sol, EvalOpts::stored()).score else { continue };
        found[pi].lock().unwrap().push((sc.sum, (sc.cost, sc.cycles, sc.area), sol));
    }); });
    let mut map = serde_json::Map::new();
    let (mut puzzles, mut machines) = (0, 0);
    for (p, m) in lb.iter().zip(found) {
        let mut v = m.into_inner().unwrap();
        v.sort_by_key(|x| (x.0, x.1));
        v.dedup_by_key(|x| x.1);
        v.truncate(KEEP);
        if v.is_empty() { continue; }
        puzzles += 1; machines += v.len();
        map.insert(p.id.trim_start_matches("lb:").to_string(), v.into_iter().map(|(sum, _, sol)| serde_json::json!({ "sum": sum, "sol": sol })).collect());
    }
    if let Some(d) = out.parent() { let _ = std::fs::create_dir_all(d); }
    std::fs::write(out, serde_json::to_vec(&map).unwrap()).expect("write the seed file");
    println!("seeds: {machines} machines for {puzzles} of {} puzzles, from {} records, written to {}", lb.len(), files.len(), out.display());
}

/// The seeded copies of the leaderboard puzzles (`seed:<id>`) and their machines, lowest Sum first. Empty without a seed file.
pub fn load(path: &std::path::Path, lb: &[Puzzle]) -> (Vec<Puzzle>, HashMap<String, Vec<Solution>>) {
    let Some(map) = std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str::<HashMap<String, Vec<serde_json::Value>>>(&s).ok()) else { return (vec![], HashMap::new()) };
    let (mut puzzles, mut seeds) = (vec![], HashMap::new());
    for p in lb {
        let raw = p.id.trim_start_matches("lb:");
        let Some(list) = map.get(raw) else { continue };
        let sols: Vec<Solution> = list.iter().filter_map(|x| serde_json::from_value(x["sol"].clone()).ok()).collect();
        if sols.is_empty() { continue; }
        let mut q = p.clone();
        q.id = seed_id(&p.id);
        q.name = format!("{} · seeded", p.name);
        seeds.insert(q.id.clone(), sols);
        puzzles.push(q);
    }
    (puzzles, seeds)
}

pub fn seed_id(lb_id: &str) -> String { format!("seed:{}", lb_id.trim_start_matches("lb:")) }
