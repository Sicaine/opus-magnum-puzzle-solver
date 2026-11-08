//! Stage A of docs/P3.md: are Pipeline's moves among the offers, and what does checking an offer cost?
//! `cargo run --release -p om-core --example movesurvey`
fn main() {
    let ps = om_core::gen::generate_rich(1, 2448);
    let held: Vec<_> = ps.into_iter().filter(|p| p.id.rsplit('-').next().and_then(|n| n.parse::<usize>().ok()).map_or(false, |n| n % 50 == 0)).collect();
    println!("{} held-out rich puzzles", held.len());
    let rows: Vec<serde_json::Value> = std::thread::scope(|s| {
        let hs: Vec<_> = held.chunks(held.len().div_ceil(8)).map(|c| s.spawn(move || c.iter().map(|p| om_core::solvers::pipeline::survey_moves(p, 1, 40, 40)).collect::<Vec<_>>())).collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let (mut built, mut places, mut found, mut checked, mut passed, mut ms, mut offers) = (0, 0u64, 0u64, 0u64, 0u64, 0.0, 0.0);
    for r in &rows {
        println!("{r}");
        if r["built"] == false { continue; }
        built += 1;
        places += r["places"].as_u64().unwrap(); found += r["found"].as_u64().unwrap();
        checked += r["checked"].as_u64().unwrap(); passed += r["passed"].as_u64().unwrap();
        ms += r["ms_per_check"].as_f64().unwrap() * r["checked"].as_f64().unwrap(); offers += r["offers_mean"].as_f64().unwrap() * r["places"].as_f64().unwrap();
    }
    println!("built {built} of {}; Pipeline moves offered {found} of {places}; offers per move {:.0}; search passes {passed} of {checked} checked, {:.2} ms each", rows.len(), offers / places.max(1) as f64, ms / checked.max(1) as f64);
}
