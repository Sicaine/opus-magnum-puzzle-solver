//! Differential test: the Rust engine must agree with the JS engine (fixtures exported by
//! `node tools/export-fixtures.js`). Checks the generated puzzle mix, recipe analysis on every
//! leaderboard puzzle, and simulation outcomes (ok / error / cycles / outputs / score).

use om_core::chem::*;
use om_core::sim::*;
use serde::Deserialize;
use std::collections::BTreeMap;

fn fixture(name: &str) -> Option<String> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    std::fs::read_to_string(p).ok()
}

#[test]
fn generated_mix_matches_js() {
    let Some(s) = fixture("generated.json") else { eprintln!("no fixtures; run tools/export-fixtures.js"); return };
    let gens: BTreeMap<String, Vec<Puzzle>> = serde_json::from_str(&s).unwrap();
    for (seed, js) in gens {
        let rs = om_core::gen::generate_puzzles(seed.parse().unwrap(), 24);
        assert_eq!(rs.len(), js.len(), "seed {seed}: count");
        for (a, b) in rs.iter().zip(&js) {
            assert_eq!(a.name, b.name, "seed {seed}");
            assert_eq!(a.reagents, b.reagents, "seed {seed} {}", a.name);
            assert_eq!(a.products, b.products, "seed {seed} {}", a.name);
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LbCase { id: String, puzzle: Puzzle, supported: bool, needs: Vec<String>, reagents_used: Vec<usize> }

#[test]
fn leaderboard_analysis_matches_js() {
    let Some(s) = fixture("leaderboard.json") else { return };
    let cases: Vec<LbCase> = serde_json::from_str(&s).unwrap();
    let mut bad = vec![];
    for c in &cases {
        let an = analyze_puzzle(&c.puzzle);
        let mut needs: Vec<String> = ALL_GLYPHS.iter().filter(|g| an.need(**g)).map(|g| g.name().to_string()).collect();
        needs.sort();
        if an.supported != c.supported || (an.supported && (needs != c.needs || an.reagents_used != c.reagents_used)) {
            bad.push(format!("{}: rust {} {:?} {:?} / js {} {:?} {:?}", c.id, an.supported, needs, an.reagents_used, c.supported, c.needs, c.reagents_used));
        }
    }
    let sup = cases.iter().filter(|c| c.supported).count();
    eprintln!("leaderboard: {} puzzles, {} supported, {} mismatches", cases.len(), sup, bad.len());
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expect { ok: bool, compile_error: bool, err: Option<String>, cycles: u32, outputs: u32, score: Option<Score>, #[serde(default)] max_cycles: Option<u32> }
#[derive(Deserialize)]
struct SimCase { pid: String, puzzle: Puzzle, sol: Solution, expect: Expect }

#[test]
fn simulation_matches_js() {
    let Some(s) = fixture("sim-cases.json") else { return };
    let cases: Vec<SimCase> = serde_json::from_str(&s).unwrap();
    let (mut ok, mut msg_diff) = (0, 0);
    let mut bad = vec![];
    for c in &cases {
        let r = evaluate(&c.puzzle, &c.sol, EvalOpts { max_cycles: c.expect.max_cycles.unwrap_or(3000), ..EvalOpts::default() });
        let same = r.ok == c.expect.ok && r.compile_error == c.expect.compile_error && r.cycles == c.expect.cycles && r.outputs == c.expect.outputs && r.score == c.expect.score;
        if !same {
            bad.push(format!("{}: rust ok={} cyc={} out={} err={:?} score={:?}\n        js ok={} cyc={} out={} err={:?} score={:?}\n        sol={}",
                c.pid, r.ok, r.cycles, r.outputs, r.err, r.score, c.expect.ok, c.expect.cycles, c.expect.outputs, c.expect.err, c.expect.score, serde_json::to_string(&c.sol).unwrap()));
        } else {
            ok += 1;
            if r.err != c.expect.err { msg_diff += 1; }
        }
    }
    eprintln!("simulation: {} cases, {} identical outcomes, {} with a different error wording, {} mismatches", cases.len(), ok, msg_diff, bad.len());
    assert!(bad.is_empty(), "{} mismatches, first:\n{}", bad.len(), bad.iter().take(5).cloned().collect::<Vec<_>>().join("\n"));
}
