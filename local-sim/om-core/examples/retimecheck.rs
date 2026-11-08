//! Retime every stored best machine of the leaderboard puzzles once: time, size, period before and after, and whether
//! the simulator accepts the result. `cargo run --release -p om-core --example retimecheck`
use om_core::sim::*;
use om_core::solvers::foundry::retime;
fn main() {
    let lb = om_core::files::leaderboard_puzzles(&std::fs::read_to_string("../src/leaderboard.json").unwrap());
    let res: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string("opus-lab-results.json").unwrap()).unwrap();
    let mut best: std::collections::HashMap<String, (u32, Solution)> = Default::default();
    for r in &res {
        let (Some(pid), Some(sum)) = (r["pid"].as_str(), r["best"]["score"]["sum"].as_u64()) else { continue };
        let Ok(sol) = serde_json::from_value::<Solution>(r["best"]["sol"].clone()) else { continue };
        if best.get(pid).map_or(true, |b| (sum as u32) < b.0) { best.insert(pid.to_string(), (sum as u32, sol)); }
    }
    let jobs: Vec<_> = lb.into_iter().filter_map(|(p, _)| best.get(&p.id).map(|b| (p, b.clone()))).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let rows = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| for _ in 0..16 { s.spawn(|| loop {
        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some((p, (sum, sol))) = jobs.get(i) else { break };
        let t = std::time::Instant::now();
        let r = retime::retime(p, sol, 20_000, 30_000);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let line = match r {
            Err(e) => format!("{:<28} sum {:>5} skip {:?} ({ms:.0} ms)", p.name, sum, e),
            Ok(r) => {
                let mut out = vec![];
                for (pp, s) in r.sols.iter().take(1) { out.push(match evaluate(p, s, EvalOpts::stored()).score { Some(sc) => format!("P{pp}:{}", sc.sum), None => { let ev = evaluate(p, s, EvalOpts::stored()); format!("P{pp}:rejected[{} c{} out{}]", ev.err.unwrap_or_default(), ev.cycles, ev.outputs) } }); }
                format!("{:<28} sum {:>5} ops {:>5} P {:>5} -> {} ({ms:.0} ms)", p.name, sum, r.ops, r.period0, out.join(" "))
            }
        };
        rows.lock().unwrap().push(line);
    }); });
    let rows = rows.into_inner().unwrap();
    for r in &rows { println!("{r}"); }
}
