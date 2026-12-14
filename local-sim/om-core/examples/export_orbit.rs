//! Export replay-checked winners from a timed leaderboard run.
//! cargo run --release -p om-core --example export_orbit -- /tmp/orbit 500
use base64::Engine;
use om_core::{analyze_cached, evaluate, files::*, solvers::make_solver, EvalOpts};
use std::{
    env, fs,
    path::PathBuf,
    time::{Duration, Instant},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let out = PathBuf::from(args.next().ok_or("supply a new output directory")?);
    let ms: u64 = args.next().unwrap_or("500".into()).parse()?;
    let solver = args.next().unwrap_or("orbit@12".into());
    let filter = args.collect::<Vec<_>>();
    fs::create_dir(&out)?;
    let puzzles = leaderboard_puzzles(include_str!("../../../src/leaderboard.json"));
    let mut rows = Vec::new();
    for (i, (p, entry)) in puzzles.into_iter().enumerate() {
        if !filter.is_empty() && !filter.contains(&p.name) {
            continue;
        }
        if !matches!(solver.as_str(), "orbit@5" | "orbit@6" | "orbit@7" | "orbit@8" | "orbit@9" | "orbit@10" | "orbit@11" | "orbit@12") && !analyze_cached(&p).supported {
            continue;
        }
        let mut sv = make_solver(&solver, &p, 12345).ok_or("unknown solver")?;
        if !sv.base().an.supported {
            continue;
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) {
            sv.iterate(50.0);
        }
        let Some(b) = &sv.base().best else { continue };
        let bytes = write_solution(&p, &b.sol, &solver, Some(&b.score));
        let (decoded, _) = to_solution(&p, &parse_solution(&bytes)?)?;
        let score = evaluate(&p, &decoded, EvalOpts::stored())
            .score
            .ok_or("export failed replay")?;
        assert_eq!(
            (score.cycles, score.cost, score.area),
            (b.score.cycles, b.score.cost, b.score.area),
            "{}",
            p.name
        );
        let slug: String = p
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let stem = format!("{i:03}-{slug}");
        fs::write(out.join(format!("{stem}.solution")), bytes)?;
        fs::write(
            out.join(format!("{stem}.puzzle")),
            base64::engine::general_purpose::STANDARD
                .decode(entry["file"].as_str().ok_or("missing puzzle")?)?,
        )?;
        println!(
            "{} {} arms={} sum={} {}",
            stem,
            b.how,
            b.sol.arms.len(),
            score.sum,
            sv.progress()
        );
        rows.push(serde_json::json!({"puzzle":p.name,"stem":stem,"solver":solver,"how":b.how,"solution":decoded,"score":score}));
    }
    fs::write(
        out.join("results.json"),
        serde_json::to_string_pretty(&rows)?,
    )?;
    Ok(())
}
