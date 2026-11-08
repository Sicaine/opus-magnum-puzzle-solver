//! Stage C of docs/P3.md: Pipeline's moves run through macro episodes on the rich held-out puzzles, and replaying
//! an episode from its record gives the same observations and masks as the live run.
//! `cargo run --release -p om-core --example macrocheck`
use om_core::rl::*;
fn main() {
    let held: Vec<_> = om_core::gen::generate_rich(1, 2448).into_iter().filter(|p| p.id.rsplit('-').next().and_then(|n| n.parse::<usize>().ok()).map_or(false, |n| n % 50 == 0)).collect();
    let rows: Vec<String> = std::thread::scope(|s| {
        let hs: Vec<_> = held.chunks(held.len().div_ceil(8)).map(|c| s.spawn(move || c.iter().map(|p| {
            let t0 = std::time::Instant::now();
            let mut why = String::new();
            for seed in 1..=6u32 {
                let task = match Task::macro_task(&p.id, p.clone(), seed, 30_000) { Ok(t) => t, Err(e) => { why = e; continue } };
                match macros::macro_demo(&task, seed, 1.0, SRC_SOLVER) {
                    Ok(ep) => {
                        // replay check: every decision's observation and mask from the record against the live run
                        let mut live = Env::new(task.clone(), task.limit);
                        let (mut bad, mut ta, mut pa, mut tb, mut pb) = (0, vec![0u8; 160 * N_SLOTS], vec![0i16; 320], vec![0u8; 160 * N_SLOTS], vec![0i16; 320]);
                        for j in 0..ep.exec.len() {
                            let r = replay_to(&ep, j);
                            let (na, nb) = (live.observe(0, &mut ta, &mut pa, 160), r.observe(0, &mut tb, &mut pb, 160));
                            if na != nb || ta[..na * N_SLOTS] != tb[..nb * N_SLOTS] || live.legal_mask() != r.legal_mask() { bad += 1; }
                            live.step(ep.exec[j] as usize);
                        }
                        let o = ep.outcome.as_ref().unwrap();
                        return format!("{} ok seed {seed}: {} decisions, sum {} (cost {} cycles {} area {}), replay mismatches {bad}, {:.1}s", p.id, ep.exec.len(), o.sum, o.cost, o.cycles, o.area, t0.elapsed().as_secs_f64());
                    }
                    Err(e) => why = e,
                }
            }
            format!("{} FAILED: {why} ({:.1}s)", p.id, t0.elapsed().as_secs_f64())
        }).collect::<Vec<_>>())).collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    for r in &rows { println!("{r}"); }
    println!("macro demos: {} of {} built", rows.iter().filter(|r| r.contains(" ok ")).count(), rows.len());
}
