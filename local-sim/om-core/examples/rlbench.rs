//! What one self-play decision costs: `cargo run --release -p om-core --example rlbench`
use om_core::rl::env::*;
use om_core::rl::feat::*;
use om_core::solvers::make_solver;
use std::time::Instant;

fn main() {
    let puzzles = om_core::gen::generate_puzzles(7, 24);
    let mut envs = vec![];
    for p in &puzzles {
        let mut s = make_solver("width@1", p, 1).unwrap();
        for _ in 0..4 { s.iterate(100.0); }
        if let Some(b) = &s.base().best { if let Ok(t) = Task::new(&p.id, p.clone(), b.sol.clone()) { envs.push(Env::new(t, 48)); } }
        if envs.len() == 8 { break; }
    }
    // walk each env some way in, so that boards hold atoms
    for e in &mut envs { for i in 0..18 { if e.done { break; } let m = e.legal_mask(); if let Some(a) = (0..N_ACT - 1).rev().find(|&a| m[a] && (i + a) % 3 != 1) { e.step(a); } else { e.step(0); } } }
    envs.retain(|e| !e.done);
    println!("{} envs alive, atoms {:?}, legal {:?}", envs.len(), envs.iter().map(|e| e.st.alive_atoms().count()).collect::<Vec<_>>(), envs.iter().map(|e| e.legal_mask().iter().filter(|x| **x).count()).collect::<Vec<_>>());
    let time = |name: &str, f: &mut dyn FnMut(&Env)| {
        let (t0, mut n) = (Instant::now(), 0u64);
        while t0.elapsed().as_secs_f64() < 0.4 { for e in &envs { f(e); n += 1; } }
        println!("{name:<14} {:>8.2} µs", t0.elapsed().as_secs_f64() * 1e6 / n as f64);
    };
    time("clone", &mut |e| { std::hint::black_box(e.clone()); });
    time("legal_mask", &mut |e| { std::hint::black_box(e.legal_mask()); });
    time("clone+step", &mut |e| { let mut c = e.clone(); c.step(0); std::hint::black_box(c); });
    let mut toks = vec![0u8; 160 * N_SLOTS]; let mut pos = vec![0i16; 320];
    println!("tokens {:?}", envs.iter().map(|e| e.observe(0, &mut toks, &mut pos, 160)).collect::<Vec<_>>());
    time("observe", &mut |e| { std::hint::black_box(e.observe(0, &mut toks, &mut pos, 160)); });
}
