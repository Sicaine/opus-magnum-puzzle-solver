//! The generated puzzle mix ("statistical mix"), identical to the JS generator for the same seed.

use crate::chem::*;
use crate::geom::*;

const CARDINALS: [u8; 4] = [AIR, EARTH, FIRE, WATER];

struct Shape { cells: Vec<(i32, i32)>, bonds: Vec<(usize, usize)> }
fn random_shape(rng: &mut Rng, n: usize, extra_p: f64) -> Shape {
    let mut cells = vec![(0, 0)];
    let mut bonds = vec![];
    let mut guard = 0;
    while cells.len() < n && guard < 200 {
        guard += 1;
        let pi = rng.int(cells.len()); let d = rng.int(6);
        let (u, v) = (cells[pi].0 + DIRS[d].0, cells[pi].1 + DIRS[d].1);
        if cells.contains(&(u, v)) { continue; }
        cells.push((u, v)); bonds.push((pi, cells.len() - 1));
    }
    for i in 0..cells.len() { for j in (i + 1)..cells.len() {
        if hex_dist(cells[i].0 - cells[j].0, cells[i].1 - cells[j].1) != 1 { continue; }
        if bonds.iter().any(|&(a, b)| (a == i && b == j) || (a == j && b == i)) { continue; }
        if rng.chance(extra_p) { bonds.push((i, j)); }
    }}
    Shape { cells, bonds }
}
fn make_mol(cells: &[(i32, i32)], els: &[u8], bonds: &[(usize, usize)]) -> Molecule {
    normalize_mol(&Molecule { atoms: cells.iter().zip(els).map(|(&(u, v), &el)| MolAtom { el, u, v }).collect(), bonds: bonds.iter().map(|&(i, j)| Bond { i, j, triplex: false, colors: 0 }).collect(), open: vec![] })
}
fn single(el: u8) -> Molecule { Molecule { atoms: vec![MolAtom { el, u: 0, v: 0 }], bonds: vec![], open: vec![] } }
fn line_shape(n: usize, bent: bool) -> Shape {
    if n == 2 { return Shape { cells: vec![(0, 0), (1, 0)], bonds: vec![(0, 1)] }; }
    if bent { Shape { cells: vec![(0, 0), (1, 0), (1, 1)], bonds: vec![(0, 1), (1, 2)] } } else { Shape { cells: vec![(0, 0), (1, 0), (2, 0)], bonds: vec![(0, 1), (1, 2)] } }
}
fn pick_el(rng: &mut Rng, v: &[u8]) -> u8 { *rng.pick(v) }
fn with_salt() -> Vec<u8> { let mut v = vec![SALT]; v.extend(CARDINALS); v }

struct Tmpl { category: &'static str, title: String, reagents: Vec<Molecule>, products: Vec<Molecule> }

fn template(name: &str, rng: &mut Rng) -> Tmpl {
    match name {
        "join" => {
            let n = rng.weighted(&[(2usize, 4.0), (3, 4.0), (4, 2.0)]);
            let shape = random_shape(rng, n, 0.3);
            let mut pal = with_salt(); rng.shuffle(&mut pal);
            let k = rng.weighted(&[(1usize, 2.0), (2, 3.0)]);
            let pal: Vec<u8> = pal[..k].to_vec();
            let els: Vec<u8> = shape.cells.iter().map(|_| pick_el(rng, &pal)).collect();
            let mut used: Vec<u8> = vec![]; for &e in &els { if !used.contains(&e) { used.push(e); } }
            Tmpl { category: "bond", title: format!("Bond {n}"), reagents: used.iter().map(|&e| single(e)).collect(), products: vec![make_mol(&shape.cells, &els, &shape.bonds)] }
        }
        "calcify" => {
            let card = pick_el(rng, &CARDINALS);
            if rng.chance(0.3) { return Tmpl { category: "calcify", title: "Calcify".into(), reagents: vec![single(card)], products: vec![single(SALT)] }; }
            let n = rng.weighted(&[(2usize, 3.0), (3, 2.0)]);
            let shape = random_shape(rng, n, 0.2);
            let mut els: Vec<u8> = (0..shape.cells.len()).map(|i| if i == 0 || rng.chance(0.4) { SALT } else { card }).collect();
            if !els.contains(&card) { let l = els.len() - 1; els[l] = card; }
            Tmpl { category: "calcify", title: format!("Calcify + bond {n}"), reagents: vec![single(card)], products: vec![make_mol(&shape.cells, &els, &shape.bonds)] }
        }
        "split" => {
            let a = pick_el(rng, &[AIR, EARTH, FIRE, WATER, SALT]); let b = pick_el(rng, &[AIR, EARTH, FIRE, WATER, SALT]);
            if a == b {
                let n = rng.weighted(&[(2usize, 3.0), (3, 1.0)]);
                let sh = line_shape(n, rng.chance(0.5));
                let els = vec![a; sh.cells.len()];
                return Tmpl { category: "unbond", title: format!("Split {n}"), reagents: vec![make_mol(&sh.cells, &els, &sh.bonds)], products: vec![single(a)] };
            }
            let sh = line_shape(2, false);
            Tmpl { category: "unbond", title: "Split pair".into(), reagents: vec![make_mol(&sh.cells, &[a, b], &sh.bonds)], products: vec![single(a), single(b)] }
        }
        "transmute" => {
            let from = pick_el(rng, &[LEAD, TIN, IRON, COPPER, SILVER]);
            let steps = if from != SILVER && rng.chance(0.25) { 2 } else { 1 };
            let to = from - steps;
            if rng.chance(0.3) {
                let sh = line_shape(2, false);
                return Tmpl { category: "project", title: "Project + bond".into(), reagents: vec![single(QS), single(from), single(SALT)], products: vec![make_mol(&sh.cells, &[to, SALT], &sh.bonds)] };
            }
            Tmpl { category: "project", title: if steps > 1 { "Project ×2".into() } else { "Project".into() }, reagents: vec![single(QS), single(from)], products: vec![single(to)] }
        }
        "reshape" => {
            let e1 = pick_el(rng, &CARDINALS);
            let e2 = if rng.chance(0.5) { e1 } else { pick_el(rng, &[AIR, EARTH, FIRE, WATER, SALT]) };
            let src = line_shape(3, false);
            let mut dst = line_shape(3, true);
            if rng.chance(0.4) { dst = Shape { cells: vec![(0, 0), (1, 0), (0, 1)], bonds: vec![(0, 1), (0, 2), (1, 2)] }; }
            Tmpl { category: "reshape", title: "Reshape".into(), reagents: vec![make_mol(&src.cells, &[e1, e2, e1], &src.bonds)], products: vec![make_mol(&dst.cells, &[e1, e2, e1], &dst.bonds)] }
        }
        "carry" => {
            let n = rng.weighted(&[(1usize, 1.0), (2, 3.0), (3, 2.0)]);
            let shape = random_shape(rng, n, 0.3);
            let pal = [SALT, AIR, EARTH, FIRE, WATER, QS];
            let els: Vec<u8> = shape.cells.iter().map(|_| pick_el(rng, &pal)).collect();
            let m = make_mol(&shape.cells, &els, &shape.bonds);
            Tmpl { category: "carry", title: format!("Carry {n}"), reagents: vec![m.clone()], products: vec![m] }
        }
        _ => { // mix
            let shape = random_shape(rng, 3, 0.25);
            let pal = with_salt();
            let els: Vec<u8> = shape.cells.iter().map(|_| pick_el(rng, &pal)).collect();
            let pair = make_mol(&[shape.cells[0], shape.cells[1]], &[els[0], els[1]], &[(0, 1)]);
            Tmpl { category: "mix", title: "Mix".into(), reagents: vec![pair, single(els[2])], products: vec![make_mol(&shape.cells, &els, &shape.bonds)] }
        }
    }
}

pub fn generate_puzzles(seed: u32, count: usize) -> Vec<Puzzle> {
    let mut rng = Rng::new(seed);
    let weights = [("join", 30.0), ("calcify", 15.0), ("split", 12.0), ("transmute", 12.0), ("reshape", 8.0), ("carry", 8.0), ("mix", 15.0)];
    let mut list: Vec<(Puzzle, String)> = vec![];
    let mut guard = 0;
    while list.len() < count && guard < count * 30 {
        guard += 1;
        let t = rng.weighted(&weights.iter().map(|(n, w)| (*n, *w)).collect::<Vec<_>>());
        let g = template(t, &mut rng);
        let mut p = Puzzle { reagents: g.reagents, products: g.products, output_scale: 1, category: Some(g.category.into()), title: Some(g.title.clone()), ..Default::default() };
        let an = analyze_puzzle(&p);
        if !an.supported { continue; }
        let sig = serde_json::to_string(&(&p.reagents, &p.products)).unwrap();
        if list.iter().any(|q| q.1 == sig) { continue; }
        let cap = 2.max((count + 7) / 8);
        if list.iter().filter(|q| q.0.title == p.title).count() >= cap { continue; }
        let needs: usize = an.needs.iter().filter(|&&x| x).count();
        p.difficulty = Some((p.products.iter().map(|m| m.atoms.len() + m.bonds.len()).sum::<usize>() + needs * 2 + p.reagents.len()) as f64);
        list.push((p, sig));
    }
    let mut v: Vec<Puzzle> = list.into_iter().map(|x| x.0).collect();
    v.sort_by(|a, b| a.difficulty.partial_cmp(&b.difficulty).unwrap()); // stable, like Array.prototype.sort
    for (i, p) in v.iter_mut().enumerate() {
        p.id = format!("g{seed}-{}", i + 1);
        p.file_id = Some(format!("OPUSLAB_{seed}_{}", i + 1));
        p.name = format!("{:02} · {}", i + 1, p.title.clone().unwrap_or_default());
    }
    v
}
