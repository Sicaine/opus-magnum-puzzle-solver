//! om-core: Opus Magnum simulator (omsim rules), recipe analysis, file formats, puzzle generator and
//! solvers. Port of the browser engine in `../../src`; `tests/diff.rs` checks both agree.
pub mod geom;
pub mod chem;
pub mod sim;
pub mod files;
pub mod gen;
pub mod solvers;
pub mod rl;

pub use chem::{analyze_puzzle, Analysis, ArmType, GlyphType, Molecule, Puzzle};
pub use sim::{evaluate, EvalOpts, EvalResult, Score, Solution};

/// Recipe analysis, cached per puzzle (it can take up to ~1.5 s on hard puzzles).
pub fn analyze_cached(p: &Puzzle) -> Analysis {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<String, Analysis>>> = OnceLock::new();
    let key = serde_json::to_string(&(&p.reagents, &p.products, p.output_scale, p.parts_available, p.production, &p.unsupported_feature)).unwrap_or_default();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(a) = cache.lock().unwrap().get(&key) { return a.clone(); }
    let a = analyze_puzzle(p);
    cache.lock().unwrap().insert(key, a.clone());
    a
}

/// `chem::analyze_puzzle_with(p, true)`, cached: the analysis `foundry` uses (waste may pile, bonds may come from
/// reagents).
pub fn analyze_finite(p: &Puzzle) -> Analysis {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<String, Analysis>>> = OnceLock::new();
    let key = serde_json::to_string(&(&p.reagents, &p.products, p.output_scale, p.parts_available, p.production, &p.unsupported_feature)).unwrap_or_default();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(a) = cache.lock().unwrap().get(&key) { return a.clone(); }
    let a = crate::chem::analyze_puzzle_with(p, true);
    cache.lock().unwrap().insert(key, a.clone());
    a
}
