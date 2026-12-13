//! Independent factory trials for training the route and layout networks.
use om_core::{
    gen::*,
    solvers::{pipeline::Pipeline, *},
    Puzzle,
};
use serde_json::json;
use std::collections::HashSet;
fn key(p: &Puzzle) -> String {
    serde_json::to_string(&(&p.reagents, &p.products)).unwrap()
}
fn main() {
    let n = std::env::args()
        .nth(1)
        .unwrap_or("16".into())
        .parse::<u32>()
        .unwrap();
    let mut seen: HashSet<_> = [7, 37, 83, 71, 10007, 20007]
        .into_iter()
        .flat_map(|s| generate_puzzles(s, 24))
        .map(|p| key(&p))
        .collect();
    let jobs: Vec<_> = (301..301 + n)
        .flat_map(|s| generate_puzzles(s, 24))
        .chain(generate_rich(303, n as usize * 12))
        .filter(|p| seen.insert(key(p)))
        .collect();
    let threads = std::env::args()
        .nth(2)
        .unwrap_or("4".into())
        .parse::<usize>()
        .unwrap()
        .max(1);
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(p) = jobs.get(i) else { break };
                let an = pipeline::analysis(p);
                if !an.supported { continue }
                let x = guide::chemistry(p, &an);
                let mut compact = orbit::Orbit::multi(p, 1 + i as u32);
                compact.iterate(25.);
                let rows: Vec<_> = (0..12).filter_map(|j| {
                    let seed = 1 + i as u32 * 12 + j;
                    let zone = [0,8,12,16,24][(seed/4%5) as usize];
                    let (features,best) = Pipeline::label(p,&an,seed,zone,(j/3) as u8)?;
                    Some(json!([features,best.map(|b|b.score.sum)]))
                }).collect();
                println!("{}",json!({"pid":p.id,"x":x,"compact":compact.base().best.as_ref().map(|b|b.score.sum),"rows":rows}));
            });
        }
    });
}
