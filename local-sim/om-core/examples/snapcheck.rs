//! Snapshot replay must give the same states as replaying from the start:
//! `cargo run --release -p om-core --example snapcheck`
use om_core::rl::data::*;
use om_core::rl::env::*;
use om_core::rl::feat::*;
use om_core::solvers::make_solver;

fn main() {
    let (mut checked, mut bad, mut eps, mut nosol, mut nodemo, mut lens) = (0, 0, 0, 0, 0, vec![]);
    for seed in [7u32, 3, 11] {
        for p in om_core::gen::generate_puzzles(seed, 24) {
            let Some(mut s) = make_solver("width@1", &p, 1) else { continue };
            for _ in 0..4 { s.iterate(100.0); }
            let Some(b) = s.base().best.clone() else { nosol += 1; continue };
            let ep = match demo_from_solution(&p.id, &p, &b.sol, 4096, 1.0, SRC_SOLVER) { Ok(e) => e, Err(e) => { if nodemo < 3 { println!("demo: {e}"); } nodemo += 1; continue } };
            lens.push(ep.exec.len());
            // a long self-play-like episode on the same layout: random legal moves
            let mut env = Env::new(ep.task.clone(), 200);
            let mut rng = om_core::geom::Rng::new(seed + eps as u32 + 1);
            let mut exec = vec![];
            while !env.done && exec.len() < 600 {
                let m = env.legal_mask();
                let legal: Vec<usize> = (0..N_ACT).filter(|&a| m[a] && a != END).collect();
                if legal.is_empty() { break; }
                let a = legal[(rng.next_f64() * legal.len() as f64) as usize % legal.len()];
                exec.push(ACTIONS[a]);
                env.step(a);
            }
            let ep = Episode { exec, max_len: 200, marks: Default::default(), ..ep };
            if ep.exec.len() < 70 { continue; }
            eps += 1;
            let (mut ta, mut pa, mut tb, mut pb) = (vec![0u8; 160 * N_SLOTS], vec![0i16; 320], vec![0u8; 160 * N_SLOTS], vec![0i16; 320]);
            for j in 0..ep.exec.len() {
                let a = replay_to(&ep, j);
                let mut f = Env::new(ep.task.clone(), ep.max_len);
                for &c in &ep.exec[..j] { if c == b'!' || f.done { break; } f.exec(c); }
                let na = a.observe(0, &mut ta, &mut pa, 160);
                let nb = f.observe(0, &mut tb, &mut pb, 160);
                checked += 1;
                if na != nb || ta[..na * N_SLOTS] != tb[..nb * N_SLOTS] || pa[..na * 2] != pb[..nb * 2] || a.legal_mask() != f.legal_mask() {
                    if bad < 5 { println!("{} decision {j} of {}: tokens {na} vs {nb}", p.id, ep.exec.len()); }
                    bad += 1;
                }
            }
        }
    }
    println!("{eps} episodes, {checked} states, {bad} differ; unsolved {nosol}, no demo {nodemo}, lengths {lens:?}");
}
