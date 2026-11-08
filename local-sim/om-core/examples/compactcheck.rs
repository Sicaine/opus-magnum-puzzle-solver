//! Compaction then retiming on every stored best machine built by Pipeline: Sum before, after cutting empty track
//! (as long as the simulator accepts a cut), after retiming. `cargo run --release -p om-core --example compactcheck`
use om_core::sim::*;
use om_core::solvers::foundry::{compact, retime};
fn main() {
    let lb = om_core::files::leaderboard_puzzles(&std::fs::read_to_string("../src/leaderboard.json").unwrap());
    let res: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string("opus-lab-results.json").unwrap()).unwrap();
    let mut best: std::collections::HashMap<String, (u32, String, Solution)> = Default::default();
    for r in &res {
        let (Some(pid), Some(sum), Some(rid)) = (r["pid"].as_str(), r["best"]["score"]["sum"].as_u64(), r["rid"].as_str()) else { continue };
        let Ok(sol) = serde_json::from_value::<Solution>(r["best"]["sol"].clone()) else { continue };
        if best.get(pid).map_or(true, |b| (sum as u32) < b.0) { best.insert(pid.to_string(), (sum as u32, rid.to_string(), sol)); }
    }
    let jobs: Vec<_> = lb.into_iter().filter_map(|(p, _)| best.get(&p.id).filter(|b| b.1.starts_with("pipeline") || b.1.starts_with("foundry")).map(|b| (p, b.clone()))).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let rows = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| for _ in 0..16 { s.spawn(|| loop {
        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some((p, (sum, _, sol))) = jobs.get(i) else { break };
        let t = std::time::Instant::now();
        let (mut cur, mut cur_sum, mut cuts) = (sol.clone(), *sum, 0);
        let mut area0 = 0;
        if let Some(sc) = evaluate(p, &cur, EvalOpts::stored()).score { area0 = sc.area; }
        let mut area = area0;
        'outer: for _ in 0..40 {
            for c in compact::compactions(p, &cur) {
                if let Some(sc) = evaluate(p, &c, EvalOpts::stored()).score { if sc.sum <= cur_sum { cur = c; cur_sum = sc.sum; area = sc.area; cuts += 1; continue 'outer; } }
            }
            break;
        }
        let compacted = cur_sum;
        let mut retimed = compacted;
        if let Ok(r) = retime::retime(p, &cur, 40_000, 30_000) { for (_, s) in r.sols { if let Some(sc) = evaluate(p, &s, EvalOpts::stored()).score { retimed = retimed.min(sc.sum); } } }
        rows.lock().unwrap().push(format!("{:<28} sum {:>6} -> compacted {:>6} ({cuts} cuts, area {area0} -> {area}) -> retimed {:>6} ({:.1}s)", p.name, sum, compacted, retimed, t.elapsed().as_secs_f64()));
    }); });
    let rows = rows.into_inner().unwrap();
    for r in &rows { println!("{r}"); }
}
