//! Which leaderboard puzzles each analysis supports, and why not. `cargo run --release -p om-core --example coverage`
fn main() {
    let lb = om_core::files::leaderboard_puzzles(&std::fs::read_to_string("../src/leaderboard.json").unwrap());
    let (mut a, mut b) = (0, 0);
    for (p, _) in &lb {
        let (x, y) = (om_core::solvers::pipeline::analysis(p), om_core::solvers::pipeline::analysis_finite(p));
        a += x.supported as u32; b += y.supported as u32;
        if x.supported != y.supported || !y.supported { println!("{:<28} pipeline: {:<5} {:<40} finite: {:<5} {}", p.name, x.supported, x.reason, y.supported, y.reason); }
    }
    println!("supported: pipeline {a}, finite {b} of {}", lb.len());
}
