//! Cost of macro decisions under random play, by level: what one search expansion costs in macro self-play.
//! `cargo run --release -p om-core --example macroprof`
use om_core::rl::*;
fn main() {
    let held: Vec<_> = om_core::gen::generate_rich(1, 2448).into_iter().filter(|p| p.id.rsplit('-').next().and_then(|n| n.parse::<usize>().ok()).map_or(false, |n| n % 50 == 0)).take(12).collect();
    let mut by = [(0usize, 0f64, 0f64); 4]; // count, total s, max s per level (3 = clone)
    let mut rng = 12345u64;
    for p in &held {
        let Ok(task) = Task::macro_task(&p.id, p.clone(), 1, 30_000) else { continue };
        let mut env = Env::new(task.clone(), task.limit);
        for _ in 0..120 {
            if env.done { break; }
            let mk = env.legal_mask();
            let legal: Vec<usize> = (0..N_ACT).filter(|&a| mk[a]).collect();
            if legal.is_empty() { break; }
            rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
            let a = legal[(rng % legal.len() as u64) as usize];
            let lvl = env.macro_level();
            let t = std::time::Instant::now();
            let c = env.clone();
            let dc = t.elapsed().as_secs_f64();
            drop(c);
            by[3].0 += 1; by[3].1 += dc; by[3].2 = by[3].2.max(dc);
            let t = std::time::Instant::now();
            env.step(a);
            let d = t.elapsed().as_secs_f64();
            let e = &mut by[lvl.min(2)]; e.0 += 1; e.1 += d; e.2 = e.2.max(d);
        }
    }
    for (i, n) in ["atom pick (offers cells)", "cell pick (searches the turns)", "turn pick (runs the cycles, offers atoms)", "env clone"].iter().enumerate() {
        let (c, s, m) = by[i];
        println!("{n}: {c} steps, mean {:.1} ms, max {:.0} ms", s * 1e3 / c.max(1) as f64, m * 1e3);
    }
}
