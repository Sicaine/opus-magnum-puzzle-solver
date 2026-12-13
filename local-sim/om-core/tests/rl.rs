//! RL environment checks: demonstrations replay to the same program and score, masks never allow
//! a failing cycle, observations are well-formed, hindsight produces valid puzzles, and a search
//! with a uniform "network" finishes episodes.

use om_core::chem::*;
use om_core::rl::*;
use om_core::sim::*;
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
struct Case { puzzle: Puzzle, sol: Solution }

fn valid_cases() -> Vec<(Puzzle, Solution, Score)> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sim-cases.json");
    let Ok(s) = std::fs::read_to_string(p) else { return vec![] };
    let cases: Vec<Case> = serde_json::from_str(&s).unwrap();
    cases.into_iter().filter_map(|c| {
        let r = evaluate(&c.puzzle, &c.sol, EvalOpts::default());
        r.score.map(|s| (c.puzzle, c.sol, s))
    }).collect()
}

#[test]
fn demos_replay_to_the_same_score() {
    let cases = valid_cases();
    let (mut exact, mut same, mut partial) = (0, 0, 0);
    for (p, sol, score) in &cases {
        let ep = match demo_from_solution("t", p, sol, 400, 0.0, SRC_SOLVER) { Ok(e) => e, Err(_) => continue };
        if *ep.exec.last().unwrap() != b'!' { partial += 1; continue; }
        exact += 1;
        let mut env = Env::new(ep.task.clone(), ep.max_len);
        for (j, &c) in ep.exec.iter().enumerate() {
            let tgt = ep.policy.entries(j)[0].0 as usize;
            if c != b'!' && action_index(c) != tgt {
                // relabelled no-op: execute the original instruction (it does nothing)
                env.exec(c);
            } else { env.step(tgt); }
        }
        let o = env.outcome.clone().expect("finished");
        assert!(o.ok, "{:?}", o.err);
        if o.sum == score.sum && o.cycles == score.cycles { same += 1; } else { eprintln!("sum {} vs {} (cycles {} vs {})", o.sum, score.sum, o.cycles, score.cycles); }
    }
    eprintln!("demos: {exact} exact ({same} same score), {partial} partial of {}", cases.len());
    assert!(exact > 0);
    assert_eq!(same, exact);
}

#[test]
fn masks_and_observations() {
    let cases = valid_cases();
    let mut toks = vec![0u8; 160 * N_SLOTS];
    let mut pos = vec![0i16; 160 * 2];
    let mut steps = 0;
    for (p, sol, _) in cases.iter().take(40) {
        let task = Task::new("t", p.clone(), sol.clone()).unwrap();
        let mut env = Env::new(task, 30);
        let mut rng = om_core::geom::Rng::new(7);
        while !env.done {
            let m = env.legal_mask();
            assert!(m.iter().any(|&x| x), "must offer at least one action");
            if env.k == 0 { assert!(m[0]); }
            let n = env.observe(rng.int(6) as i32, &mut toks, &mut pos, 160);
            assert!(n >= 2 && n <= 160);
            for t in 0..n { for (s, &v) in SLOT_VOCAB.iter().enumerate() { assert!((toks[t * N_SLOTS + s] as usize) < v, "slot {s}"); } }
            let legal: Vec<usize> = (0..N_ACT).filter(|&a| m[a]).collect();
            let a = legal[rng.int(legal.len())];
            env.step(a);
            if !env.done { assert!(env.st.err.is_none(), "a masked-legal action failed: {:?}", env.st.err); }
            steps += 1;
        }
    }
    assert!(steps > 100);
}

#[test]
fn hindsight_makes_valid_puzzles() {
    let base = om_core::gen::generate_puzzles(7, 24);
    let mut made = 0;
    for seed in 1..120u32 {
        let b = &base[seed as usize % base.len()];
        if let Some((p, sol, score)) = hindsight(b, seed, 60) {
            let r = evaluate(&p, &sol, EvalOpts::default());
            assert_eq!(r.score.map(|s| s.sum), Some(score.sum));
            made += 1;
        }
    }
    eprintln!("hindsight: {made}/119");
    assert!(made > 5);
}

#[test]
fn search_with_uniform_net_finishes() {
    let cases = valid_cases();
    let tasks: Vec<_> = cases.iter().take(6).map(|(p, s, _)| Task::new(&p.id, p.clone(), s.clone()).unwrap()).collect();
    let cfg = SearchCfg { sims: 8, ..Default::default() };
    let mut sp = SelfPlay::new(tasks, 6, cfg, 12, 3, 2);
    let mut batch = Batch::new(64, 160);
    for _ in 0..4000 {
        let n = sp.advance();
        if sp.episodes.len() >= 6 { break; }
        if n == 0 { continue; }
        if batch.b < n { batch = Batch::new(n, 160); }
        sp.fill_pending(&mut batch);
        sp.feed(&vec![0.0; n * N_ACT], &vec![0.0; n]);
    }
    assert!(sp.episodes.len() >= 6, "episodes {}", sp.episodes.len());
    for ep in &sp.episodes {
        assert_eq!(ep.policy.len(), ep.exec.len());
        let s: f32 = ep.policy.row(0).iter().sum();
        assert!((s - 1.0).abs() < 1e-3);
    }
    // replaying self-play episodes reproduces their outcome
    let mut rep = Replay::new(100_000);
    for ep in sp.episodes.drain(..) { rep.push(ep); }
    let b = rep.sample(32, 160, 5, true, None, 2);
    assert_eq!(b.b, 32);
    for i in 0..32 { let m = &b.mask[i * N_ACT..(i + 1) * N_ACT]; assert!(m.iter().any(|&x| x)); }
}

#[test]
fn replay_keeps_demonstrations_when_full() {
    let cases = valid_cases();
    let (p, sol, _) = &cases[0];
    let demo = demo_from_solution("t", p, sol, 400, 0.0, SRC_LEADERBOARD).unwrap();
    let n = demo.exec.len();
    let mut rep = Replay::new(n * 20);
    for _ in 0..10 { rep.push(demo.clone()); }
    for _ in 0..200 { let mut e = demo.clone(); e.source = SRC_SELFPLAY; rep.push(e); }
    let c = rep.counts();
    assert!(rep.decisions <= n * 20);
    assert!(c[SRC_LEADERBOARD as usize] >= n * 5, "demonstrations evicted: {c:?}");
    assert!(c[SRC_SELFPLAY as usize] > 0);
    assert_eq!(c.iter().sum::<usize>(), rep.decisions);
}

#[test]
fn replay_keeps_leaderboard_demonstrations() {
    let cases = valid_cases();
    let (p, sol, _) = cases.iter().find(|c| demo_from_solution("t", &c.0, &c.1, 400, 0.0, SRC_LEADERBOARD).is_ok()).expect("a demonstration");
    let demo = |src| demo_from_solution("t", p, sol, 400, 0.0, src).unwrap();
    let n = demo(SRC_LEADERBOARD).exec.len();
    let mut r = Replay::new(10 * n);
    for _ in 0..5 { r.push(demo(SRC_LEADERBOARD)); }
    for i in 0..50 { r.push(demo(if i % 2 == 0 { SRC_HINDSIGHT } else { SRC_SELFPLAY })); }
    assert_eq!(r.counts()[SRC_LEADERBOARD as usize], 5 * n);
    assert!(r.decisions <= 10 * n);
}

#[test]
fn teacher_points_at_real_parts() {
    use std::sync::atomic::Ordering;
    let (mut seen, mut toks, mut pos) = ([0usize; 6], vec![0u8; 160 * N_SLOTS], vec![0i16; 320]);
    for (p, sol, _) in valid_cases().iter().take(100) {
        let Ok(ep) = demo_from_solution("t", p, sol, 200, 0.0, SRC_SOLVER) else { continue };
        let mut env = Env::new(ep.task.clone(), ep.max_len);
        for &c in &ep.exec {
            if c == b'!' || env.done { break; }
            if let Some((kind, u, v)) = env.direction(env.k) {
                seen[kind as usize] += 1;
                let rt = &env.task.rt;
                let hit = match kind {
                    DIR_INPUT => rt.inputs.iter().flatten().any(|x| (x.u, x.v) == (u, v)),
                    DIR_OUTPUT => rt.outputs.iter().flat_map(|o| &o.cells).any(|x| (x.u, x.v) == (u, v)),
                    _ => rt.glyphs.iter().any(|g| g.cells.contains(&(u, v))),
                };
                assert!(hit, "direction {kind} at {u},{v} is not on a part");
            }
            env.exec(c);
        }
    }
    assert!(seen[DIR_INPUT as usize] > 0 && seen[DIR_OUTPUT as usize] + seen[DIR_BOND as usize] + seen[DIR_TRANSMUTE as usize] > 0, "{seen:?}");
    let (p, sol, _) = valid_cases().into_iter().next().unwrap();
    let task = Task::new("t", p, sol).unwrap();
    let env = Env::new(task, 16);
    let without = env.observe(0, &mut toks, &mut pos, 160);
    TEACHER.store(true, Ordering::Relaxed);
    let with = env.observe(0, &mut toks, &mut pos, 160);
    TEACHER.store(false, Ordering::Relaxed);
    assert_eq!(with, without + 1);
}

#[test]
fn reach_sees_parts_out_of_range() {
    use om_core::solvers::layout::reachable_parts;
    let (p, mut sol, _) = valid_cases().into_iter().find(|c| !c.1.inputs.is_empty()).expect("a solution");
    assert!(reachable_parts(&p, &sol)[0], "a working machine reaches its inputs");
    for x in &mut sol.inputs { x.u += 100; }
    assert!(!reachable_parts(&p, &sol)[0]);
}

/// Episodes that place their own parts: valid layouts, the program phase starts, and actions replay exactly.
#[test]
fn designed_layouts_replay() {
    use om_core::rl::data::{replay_to, Episode};
    let puzzles = om_core::gen::generate_puzzles(7, 24);
    let (mut finished, mut failed) = (0, 0);
    for (i, p) in puzzles.iter().enumerate() {
        for seed in 1..=8u32 {
            let task = Task::designed(&p.id, p.clone(), seed * 31 + i as u32).unwrap();
            let mut env = Env::new(task.clone(), 48);
            if env.design.is_none() { continue; }
            let mut exec = vec![];
            while env.design.is_some() && !env.done {
                let m = env.legal_mask();
                let legal: Vec<usize> = (0..N_ACT).filter(|&a| m[a]).collect();
                assert!(!legal.is_empty(), "no offers");
                let a = legal[(seed as usize * 7 + exec.len()) % legal.len()];
                exec.push(ACTIONS[a]);
                env.step(a);
            }
            if env.done { failed += 1; continue; }
            finished += 1;
            assert!(env.task.layout.arms.len() >= 1 && env.task.layout.outputs.len() == p.products.len());
            assert_eq!(env.task.design, 0);
            let ep = Episode { task: task.clone(), policy: { let mut t = Targets::default(); for _ in 0..exec.len() { t.push(&[0.0; N_ACT]); } t }, exec: exec.clone(), value: 0.0, max_len: 48, source: 3, outcome: None, marks: Default::default(), mrec: None };
            let again = replay_to(&ep, exec.len());
            assert_eq!(again.task.layout, env.task.layout, "design does not replay");
            assert!(again.design.is_none());
        }
    }
    eprintln!("designed layouts: {finished} finished, {failed} ran out of places");
    assert!(finished > failed, "{finished} finished, {failed} failed");
}

#[test]
fn rich_puzzles_survive_the_file_format() {
    let list = om_core::gen::generate_rich(3, 24);
    assert_eq!(list.len(), 24);
    for p in &list {
        let q = om_core::files::parse_puzzle(&om_core::files::write_puzzle(p), "x").unwrap();
        assert_eq!(p.reagents, q.reagents, "{}", p.id);
        assert_eq!(p.products, q.products, "{}", p.id);
        assert!(om_core::solvers::pipeline::analysis(p).supported, "{}", p.id);
    }
}

/// Self-play episodes replay to the outcome they had, designed layouts included (they once kept the designed task
/// instead of the one that designs it, and replay ran the design choices as instructions).
#[test]
fn selfplay_episodes_replay_to_their_outcome() {
    let ps = om_core::gen::generate_puzzles(7, 12);
    let mut tasks: Vec<Arc<Task>> = vec![];
    for (i, p) in ps.iter().enumerate() {
        if let Ok(t) = Task::designed(&p.id, p.clone(), 5 + i as u32) { tasks.push(t); }
    }
    let n = tasks.len();
    assert!(n > 4);
    let mut sp = SelfPlay::one_pass(tasks, n, SearchCfg { sims: 4, ..Default::default() }, 40, 2);
    let mut batch = Batch::new(0, 160);
    loop {
        let k = sp.advance();
        if k > 0 {
            batch = Batch::new(k, 160);
            sp.fill_pending(&mut batch);
            sp.feed(&vec![0.0; k * N_ACT], &vec![0.0; k]);
        }
        if k == 0 && sp.active() == 0 { break; }
    }
    let _ = batch;
    let eps = std::mem::take(&mut sp.episodes);
    assert!(!eps.is_empty());
    let mut designed = 0;
    for ep in &eps {
        let o = ep.outcome.as_ref().unwrap();
        let env = replay_to(ep, ep.exec.len());
        designed += (ep.task.design != 0) as usize;
        assert!(env.done || o.err.as_deref() == Some("resigned"), "{} does not finish on replay", ep.task.key);
        let r = env.outcome.clone().unwrap_or_default();
        assert_eq!((r.ok, r.sum, r.period), (o.ok, o.sum, o.period), "{} replays to another outcome", ep.task.key);
    }
    assert!(designed > 0);
}

#[test]
fn mixed_replay_fills_rare_sources_and_indexes_new_solutions() {
    let cases = valid_cases();
    let (p, sol, _) = &cases[0];
    let mut demo = demo_from_solution("t", p, sol, 400, 0.0, SRC_LEADERBOARD).unwrap();
    let mut r = Replay::new(usize::MAX);
    for _ in 0..1000 { r.push(demo.clone()); }
    let own = Some([0., 0., 0., 1., 0.]);
    assert!(r.pick(32, 1, false, own).is_empty());
    demo.source = SRC_SELFPLAY;
    r.push(demo.clone());
    let picks = r.pick(512, 1, false, own);
    assert_eq!(picks.len(), 512);
    assert!(picks.iter().all(|(e, j, _)| e.source == SRC_SELFPLAY && *j < e.exec.len()));
    demo.outcome = Some(Outcome { ok: true, ..Default::default() });
    r.push(demo.clone());
    let picks = r.pick_mixed(128, 2, true, own, 1.);
    assert_eq!(picks.len(), 128);
    assert!(picks.iter().all(|(e, _, _)| e.outcome.as_ref().unwrap().ok));
    assert_eq!(r.sampled, 640);
    assert_eq!(r.produced, 2 * demo.exec.len() as u64);
    assert!(r.pick(1, 3, true, Some([0.; 5])).is_empty());
}

#[test]
fn first_wave_respects_zero_weight_layouts() {
    let cases = valid_cases();
    let tasks: Vec<_> = cases.iter().take(3).map(|(p, s, _)| Task::new(&p.id, p.clone(), s.clone()).unwrap()).collect();
    let key = tasks[1].key.clone();
    let mut sp = SelfPlay::new(tasks, 8, SearchCfg { sims: 4, ..Default::default() }, 3, 5, 2);
    sp.set_sampling_weights(vec![0., 1., 0.]);
    for _ in 0..1000 {
        let n = sp.advance();
        if n > 0 { sp.feed(&vec![0.; n * N_ACT], &vec![0.; n]); }
        if sp.finished.len() >= 16 { break; }
    }
    assert!(sp.finished.len() >= 16);
    assert!(sp.finished.iter().all(|f| f.task == key));
}

#[test]
fn refresh_does_not_relabel_in_flight_attempts() {
    let cases = valid_cases();
    let (p, s, _) = &cases[0];
    let original = Task::new(&p.id, p.clone(), s.clone()).unwrap();
    let replacement = Task::new(&p.id, p.clone(), s.clone()).unwrap();
    let mut sp = SelfPlay::new(vec![original.clone()], 1, SearchCfg { sims: 4, ..Default::default() }, 3, 5, 1);
    sp.tasks[0] = replacement.clone();
    for _ in 0..1000 {
        let n = sp.advance();
        if n > 0 { sp.feed(&vec![0.; n * N_ACT], &vec![0.; n]); }
        if sp.finished.len() >= 2 { break; }
    }
    let mut attempts = sp.episodes.iter().filter(|e| e.source == SRC_SELFPLAY);
    assert!(Arc::ptr_eq(&attempts.next().unwrap().task, &original));
    assert!(Arc::ptr_eq(&attempts.next().unwrap().task, &replacement));
}

#[test]
fn weighted_fifo_matches_fresh_index_across_eviction_and_reload() {
    let (p, sol, _) = &valid_cases()[0];
    let base = demo_from_solution("fixture", p, sol, 400, 0., SRC_SOLVER).unwrap();
    let mut buffer = Replay::new(220);
    let mut expected = Vec::<Episode>::new();
    for i in 0..250 {
        let mut ep = base.clone();
        ep.value = i as f32;
        ep.source = if i < 5 { SRC_SOLVER } else if i % 4 == 2 { SRC_HINDSIGHT } else { SRC_SELFPLAY };
        if i % 5 == 0 { ep.mrec = Some(Arc::new(om_core::rl::macros::MacroRec::default())); }
        ep.exec.resize(1 + i % 15, b'O');
        ep.outcome = Some(Outcome { ok: i % 3 == 0, ..Default::default() });
        expected.push(ep.clone());
        buffer.push(ep);
        while expected.iter().map(|e| e.exec.len()).sum::<usize>() > buffer.capacity {
            let count: usize = expected.iter().filter(|e| kind(e) == 3).map(|e| e.exec.len()).sum();
            let src = if count as f64 > buffer.capacity as f64 * buffer.selfplay_share { 3 } else { 2 };
            let index = expected.iter().position(|e| e.source == src)
                .or_else(|| expected.iter().position(|e| e.source >= 2)).unwrap();
            expected.remove(index);
        }
        if i == 150 {
            buffer.drop_source(SRC_SELFPLAY);
            expected.retain(|e| e.source != SRC_SELFPLAY);
        }
        let mut fresh = Replay::new(usize::MAX);
        for ep in &expected { fresh.push(ep.clone()); }
        assert_eq!(buffer.counts(), fresh.counts());
        for weights in [None, Some([1., 2., 3., 4., 5.]), Some([0., 0., 0., 1., 0.])] {
            let draw = |r: &mut Replay| r.pick_mixed(64, 71, true, weights, 0.5).into_iter()
                .map(|(e, j, rot)| (e.value as usize, j, rot)).collect::<Vec<_>>();
            assert_eq!(draw(&mut buffer), draw(&mut fresh));
        }
    }
}

#[test]
fn balanced_snapshots_replay_each_prefix_including_final_boundary() {
    let (p, sol, _) = &valid_cases()[0];
    for len in [63usize, 64, 65, 96, 127, 128, 129, 256] {
        let mut ep = demo_from_solution("fixture", p, sol, 400, 0., SRC_SOLVER).unwrap();
        ep.exec = vec![b'O'; len];
        let mut sequential = Env::new(ep.task.clone(), ep.max_len);
        for j in 0..=len {
            let got = replay_to(&ep, j);
            assert_eq!((got.t, got.k, &got.grid, &got.pending), (sequential.t, sequential.k, &sequential.grid, &sequential.pending));
            if j < len && !sequential.done { sequential.exec(ep.exec[j]); }
        }
        assert!(ep.marks.get().map_or(0, Vec::len) <= len.div_ceil(64));
    }
}
