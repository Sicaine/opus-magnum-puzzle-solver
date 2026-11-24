//! Do leaderboard machines improve when our improvers start from them? For every leaderboard puzzle: the lowest-Sum
//! machine in the leaderboard repository that our simulator reproduces, then that machine retimed, then Foundry seeded
//! with it for a fixed time. `cargo run --release -p om-core --example recordseed -- <seconds> [threads] [name,name]`
use om_core::sim::*;
use om_core::solvers::{foundry, Solver};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(d) { for e in rd.flatten() { let p = e.path(); if p.is_dir() { walk(&p, out); } else if p.extension().map_or(false, |x| x == "json") { out.push(p); } } }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let secs: f64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20.0);
    let threads: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(24);
    let repo = std::path::PathBuf::from("data/om-leaderboard");
    let lb = om_core::files::leaderboard_puzzles(&std::fs::read_to_string("../src/leaderboard.json").unwrap());
    let by_file: std::collections::HashMap<String, usize> = lb.iter().enumerate().filter_map(|(i, (p, _))| p.file_id.clone().map(|f| (f, i))).collect();
    let mut files = vec![];
    walk(&repo, &mut files);
    files.sort();
    // per puzzle: machines reproduced, and the lowest-Sum one
    let seeds: Vec<Mutex<(usize, Option<(Score, Solution)>)>> = lb.iter().map(|_| Mutex::new((0, None))).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| for _ in 0..threads { s.spawn(|| loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some(f) = files.get(i) else { break };
        let Some(rec) = std::fs::read_to_string(f).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) else { continue };
        if rec["score"]["overlap"].as_bool() == Some(true) || rec["score"]["cycles"].as_u64().is_none() { continue; }
        let Some(bytes) = rec["dataPath"].as_str().and_then(|dp| std::fs::read(repo.join(dp)).ok()) else { continue };
        let Ok(sf) = om_core::files::parse_solution(&bytes) else { continue };
        let Some(&pi) = by_file.get(&sf.puzzle) else { continue };
        let p = &lb[pi].0;
        let Ok((sol, _)) = om_core::files::to_solution(p, &sf) else { continue };
        let Some(sc) = evaluate(p, &sol, EvalOpts::stored()).score else { continue };
        let mut g = seeds[pi].lock().unwrap();
        g.0 += 1;
        if g.1.as_ref().map_or(true, |b| sc.sum < b.0.sum) { g.1 = Some((sc, sol)); }
    }); });
    let jobs: Vec<(usize, usize, Score, Solution)> = seeds.into_iter().enumerate().filter_map(|(i, m)| { let (n, b) = m.into_inner().unwrap(); b.map(|(sc, sol)| (i, n, sc, sol)) }).collect();
    let only: Option<Vec<String>> = args.get(3).map(|s| s.split(',').map(str::to_string).collect());
    let jobs: Vec<_> = jobs.into_iter().filter(|j| only.as_ref().map_or(true, |o| o.contains(&lb[j.0].0.name))).collect();
    eprintln!("{} of {} puzzles have a reproduced leaderboard machine", jobs.len(), lb.len());
    let next = AtomicUsize::new(0);
    let rows = Mutex::new(vec![]);
    std::thread::scope(|s| for _ in 0..threads { s.spawn(|| loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some((pi, n, sc, sol)) = jobs.get(i) else { break };
        let (p, meta) = &lb[*pi];
        let retimed = foundry::retimed_full(p, sol).map(|r| r.1.sum);
        let mut f = foundry::Foundry::new(p, 1);
        f.seed(sol);
        let t0 = std::time::Instant::now();
        while t0.elapsed().as_secs_f64() < secs { f.iterate(250.0); }
        let b = f.base().best.as_ref();
        let line = serde_json::json!({
            "id": p.id, "name": p.name, "machines": n, "record": meta["record"]["sum"], "seed": sc.sum, "seedCost": sc.cost, "seedCycles": sc.cycles, "seedArea": sc.area,
            "arms": sol.arms.len(), "retimed": retimed, "after": b.map(|b| b.score.sum), "afterCost": b.map(|b| b.score.cost), "afterCycles": b.map(|b| b.score.cycles), "afterArea": b.map(|b| b.score.area), "how": b.map(|b| b.how.clone()),
            "solution": b.filter(|b| b.score.sum < sc.sum).map(|b| serde_json::to_value(&b.sol).unwrap()),
        });
        println!("{line}");
        rows.lock().unwrap().push(());
    }); });
}
